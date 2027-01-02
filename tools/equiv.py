#!/usr/bin/env python3
"""Proves that Ferrite's netlists equal the source, with Yosys and ABC as judges.

Yosys reads the source and the netlist, and turns both into simple gates. Registers keep their names
in Ferrite, so both designs are cut there: the outputs of registers become inputs, and what registers
store becomes an output to compare. ABC then proves the logic in between equal. Where the source
gives an unknown value (x), any value is accepted.

A `parallel_case` attribute promises that only one arm of a case statement matches. If two do, tools
may differ. Designs with this attribute are therefore proven twice: exactly, with the attribute
removed from the source, and as they are, for all states in which the promises hold.

With --sabotage, one cell of each netlist is changed first, and the proof must then fail. This shows
that the check finds errors at all.

No method here can prove large multipliers that are built differently. With --skip, points with matching
names are left out of the proof. They are only compared for random values, and the result says so.

A register whose name ends in `$inverse` stores the inverse of the one in the source.
"""

import argparse
import concurrent.futures
import functools
import json
import os
import pathlib
import random
import re
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
# A register is given by what it stores, its clock, and its asynchronous reset with the value.
FLOP = re.compile(r"\$_DFF_([NP])(?:([NP])([01]))?_$")

INVERSE = "$inverse"
# FPGAs whose cells Yosys can describe.
FPGAS = {"ice40": "read_verilog -defer +/ice40/cells_sim.v"}

PROMISE = re.compile(r"\bparallel_case\b")
FULL_CASE = "promised_full_case"


# Random values for points that are not proven.
PATTERNS = 65536


class Mismatch(Exception):
    """The designs differ in more than logic, or cannot be compared."""


class Aig:
    """And-inverter graph. A literal is twice the node, plus one if inverted."""

    def __init__(self):
        self.inputs = {}
        self.ands = []
        self.index = {}

    def input(self, name):
        return self.inputs.setdefault(name, 2 * (len(self.inputs) + 1))

    def both(self, a, b):
        a, b = max(a, b), min(a, b)
        if b == 0 or a == b ^ 1:
            return 0
        if b == 1 or a == b:
            return a
        if (a, b) not in self.index:
            # Gates are numbered behind the inputs when the file is written.
            self.ands.append((a, b))
            self.index[a, b] = -2 * len(self.ands)
        return self.index[a, b]

    def either(self, a, b):
        return self.both(a ^ 1, b ^ 1) ^ 1

    def simulate(self, words, everything):
        """Returns a function for the values of literals, each a number with one bit for a pattern."""
        inputs = [0] + [words[name] for name in self.inputs]
        gates = [0]

        def value(lit):
            word = inputs[lit >> 1] if lit >= 0 else gates[-(lit & ~1) // 2]
            return word ^ everything if lit & 1 else word

        for a, b in self.ands:
            gates.append(value(a) & value(b))
        return value

    def write(self, path, outputs):
        count = len(self.inputs)

        def number(lit):
            if lit >= 0:
                return lit
            node = -(lit & ~1) // 2
            return 2 * (count + node) + (lit & 1)

        def delta(value):
            out = bytearray()
            while value >= 128:
                out.append(value & 127 | 128)
                value >>= 7
            out.append(value)
            return bytes(out)

        with open(path, "wb") as file:
            total = count + len(self.ands)
            file.write(f"aig {total} {count} 0 {len(outputs)} {len(self.ands)}\n".encode())
            for lit in outputs:
                file.write(f"{number(lit)}\n".encode())
            for at, (a, b) in enumerate(self.ands):
                left = 2 * (count + at + 1)
                a, b = sorted((number(a), number(b)), reverse=True)
                file.write(delta(left - a) + delta(a - b))


class Constant(int):
    """Names the claim that a removed register, given by its bit, stays constant."""


class Design:
    """A design of simple gates, each bit with its value and whether it is unknown."""

    def __init__(self, module, aig):
        self.module, self.aig = module, aig
        self.bits = {"0": (0, 0), "1": (1, 0), "x": (0, 1), "z": (0, 1)}
        self.drivers = {}
        self.flops = []
        for cell in module["cells"].values():
            pins = {name: bits[0] for name, bits in cell["connections"].items() if bits}
            kind = FLOP.match(cell["type"])
            if kind:
                self.flops.append((kind.groups(), pins))
            elif "Y" not in pins:
                raise Mismatch(f"unexpected cell {cell['type']}")
            else:
                self.drivers[pins["Y"]] = (cell["type"], pins)
        self.names = {}
        for name, net in module["netnames"].items():
            for place, bit in enumerate(net["bits"]):
                width = len(net["bits"])
                offset = net.get("offset", 0)
                index = offset + (width - 1 - place if net.get("upto") else place)
                self.names.setdefault(bit, []).append(f"{name}[{index}]" if width > 1 else name)
        self.add_short_names()
        self.start = {}
        for net in module["netnames"].values():
            values = net.get("attributes", {}).get("init", "")
            self.start.update({bit: int(value) for bit, value in zip(net["bits"], values[::-1])
                               if value in "01"})

    def add_short_names(self):
        """Yosys puts the blocks of `else if` into one more block, `genblk1`, which the standard does
        not have. Names without it count too, unless they could mean something else."""
        taken, short = {name for names in self.names.values() for name in names}, {}
        for bit, names in self.names.items():
            for name in names:
                if "genblk" in name:
                    short.setdefault(re.sub(r"\bgenblk\d+\.", "", name), set()).add(bit)
        for name, bits in short.items():
            if len(bits) == 1 and name not in taken:
                self.names[bits.pop()].append(name)

    def port_bits(self, direction):
        for name, port in self.module["ports"].items():
            if port["direction"] == direction:
                for place, bit in enumerate(port["bits"]):
                    yield f"{name}[{place}]", bit

    def find_registers(self, known):
        """Names the registers, and makes their outputs inputs of the logic."""
        inverse = {p["A"]: y for y, (kind, p) in self.drivers.items() if kind == "$_NOT_"}
        found = {}
        for kind, pins in self.flops:
            state, flip = pins["Q"], 0
            names = self.names.get(state, [])
            stored = [name.removesuffix(INVERSE) for name in names if name.endswith(INVERSE)]
            if known is not None and stored:
                names, flip = stored, 1
            elif known is not None and not set(names) & known and state in inverse:
                names, flip = self.names.get(inverse[state], []), 1
            for name in names:
                found[name] = (kind, pins, flip)
            if not names:
                raise Mismatch(f"a register has no name: {pins}")
            # All names of one register share the input of the first.
            self.bits[state] = (None, names, flip)
        return found

    def initial(self, bit):
        """The value of a register at power-on, or None."""
        return self.start.get(bit)

    def value(self, bit):
        """Value and unknown flag of a bit."""
        stack = [bit]
        while stack:
            top = stack[-1]
            if top in self.bits:
                stack.pop()
                continue
            if top not in self.drivers:
                self.bits[top] = (0, 1)
                continue
            kind, pins = self.drivers[top]
            needed = [pins[p] for p in "ABS" if p in pins and pins[p] not in self.bits]
            if needed:
                if len(stack) > 10 * len(self.drivers) + 10:
                    raise Mismatch("combinational loop")
                stack.extend(needed)
                continue
            self.bits[top] = self.gate(kind, *(self.bits[pins[p]] for p in "ABS" if p in pins))
            stack.pop()
        return self.bits[bit]

    def gate(self, kind, a, b=None, s=None):
        aig = self.aig
        if kind in ("$_NOT_", "$_BUF_"):
            return a[0] ^ (kind == "$_NOT_"), a[1]
        if kind == "$_MUX_":
            # An unknown choice does not matter between equal values.
            value = aig.either(aig.both(s[0], b[0]), aig.both(s[0] ^ 1, a[0]))
            chosen = aig.either(aig.both(s[0], b[1]), aig.both(s[0] ^ 1, a[1]))
            differ = aig.either(self.differ(a[0], b[0]), aig.either(a[1], b[1]))
            return value, aig.either(aig.both(s[1] ^ 1, chosen), aig.both(s[1], differ))
        flip = kind in ("$_NAND_", "$_NOR_", "$_XNOR_", "$_ANDNOT_", "$_ORNOT_")
        if kind in ("$_ANDNOT_", "$_ORNOT_"):
            b, flip = (b[0] ^ 1, b[1]), False
        if kind in ("$_XOR_", "$_XNOR_"):
            return self.differ(a[0], b[0]) ^ flip, aig.either(a[1], b[1])
        if kind in ("$_OR_", "$_NOR_", "$_ORNOT_"):
            value, unknown = self.conjunction((a[0] ^ 1, a[1]), (b[0] ^ 1, b[1]))
            return value ^ 1 ^ flip, unknown
        if kind in ("$_AND_", "$_NAND_", "$_ANDNOT_"):
            value, unknown = self.conjunction(a, b)
            return value ^ flip, unknown
        raise Mismatch(f"unexpected gate {kind}")

    def differ(self, a, b):
        return self.aig.either(self.aig.both(a, b ^ 1), self.aig.both(a ^ 1, b))

    def conjunction(self, a, b):
        aig = self.aig
        zero = aig.either(aig.both(a[0] ^ 1, a[1] ^ 1), aig.both(b[0] ^ 1, b[1] ^ 1))
        return aig.both(a[0], b[0]), aig.both(aig.either(a[1], b[1]), zero ^ 1)


def flip_lit(pair, flip):
    return pair[0] ^ flip, pair[1]


def constants_of(module, removed, free):
    """The removed registers that seem to have one value always, and that value.

    Simulation finds them, so the caller still has to prove that none ever leaves its value.
    """
    aig = Aig()
    gold = Design(module, aig)
    for _, pins in gold.flops:
        gold.bits[pins["Q"]] = (aig.input(pins["Q"]), 0)
    for _, bit in gold.port_bits("input"):
        gold.bits[bit] = (aig.input(bit), 0)
    data = {state: gold.value(pins["D"]) for state, (_, pins) in removed.items()}
    guess, tried = {}, set()
    for state, (kind, _) in removed.items():
        if state in free:
            continue
        known = {gold.initial(state), int(kind[2]) if kind[1] else None} - {None}
        if len(known) < 2:
            guess[state] = min(known, default=0)
            tried |= {state} if known else set()
    numbers = random.Random(1)
    everything = (1 << 4096) - 1
    while True:
        words = {name: numbers.getrandbits(4096) for name in aig.inputs}
        words.update({state: everything * value for state, value in guess.items()})
        value = aig.simulate(words, everything)
        wrong = [state for state, constant in guess.items()
                 if (value(data[state][0]) ^ everything * constant) & ~value(data[state][1])]
        if not wrong:
            return guess
        for state in wrong:
            if state in tried:
                del guess[state]
            else:
                tried.add(state)
                guess[state] = 1


def pair_up(gold, gate, aig, free, keeps_start):
    """Everything that must be equal, as name, bit of the source and bit of the netlist.

    Registers in `free` are known not to be constant. `keeps_start` tells whether the cells of the netlist
    have a value at power-on.
    """
    gold_flops = gold.find_registers(None)
    gate_flops = gate.find_registers(set(gold_flops))
    shared = {name for name in gate_flops if name in gold_flops}
    for design in (gold, gate):
        for state, entry in list(design.bits.items()):
            if len(entry) == 3:
                names = sorted(name for name in entry[1] if name in shared)
                if not names and design is gate:
                    raise Mismatch(f"the source has no register {entry[1]}")
                if names:
                    design.bits[state] = (aig.input("register " + names[0]) ^ entry[2], 0)
    # Registers that the netlist lacks must be constant or not matter. If none leaves its value while
    # all have theirs, then none ever does. The others are free inputs, so the proof fails if they
    # matter.
    removed = {pins["Q"]: (kind, pins) for kind, pins in gold.flops if len(gold.bits[pins["Q"]]) == 3}
    constants = constants_of(gold.module, removed, free) if removed else {}
    for state in removed:
        name = "removed " + gold.names[state][0]
        gold.bits[state] = (constants[state] if state in constants else aig.input(name), 0)
    for design in (gold, gate):
        for name, bit in design.port_bits("input"):
            design.bits[bit] = (aig.input("port " + name), 0)
    pairs = []
    gate_outputs = dict(gate.port_bits("output"))
    for name, bit in gold.port_bits("output"):
        pairs.append((name, gold.value(bit), gate.value(gate_outputs.pop(name))))
    if gate_outputs:
        raise Mismatch(f"extra outputs {sorted(gate_outputs)}")
    for name in sorted(shared):
        (kind_a, a, flip_a), (kind_b, b, flip_b) = gold_flops[name], gate_flops[name]
        pairs.append((name + " data", flip_lit(gold.value(a["D"]), flip_a),
                      flip_lit(gate.value(b["D"]), flip_b)))
        pairs.append((name + " clock", flip_lit(gold.value(a["C"]), kind_a[0] == "N"),
                      flip_lit(gate.value(b["C"]), kind_b[0] == "N")))
        start_a, start_b = gold.initial(a["Q"]), gate.initial(b["Q"])
        if keeps_start and start_a is not None and \
                (start_b is None or start_a ^ flip_a != start_b ^ flip_b):
            raise Mismatch(f"the value of {name} at power-on differs")
        if (kind_a[1] is None) != (kind_b[1] is None):
            raise Mismatch(f"the asynchronous reset of {name} differs")
        if kind_a[1]:
            pairs.append((name + " reset", flip_lit(gold.value(a["R"]), kind_a[1] == "N"),
                          flip_lit(gate.value(b["R"]), kind_b[1] == "N")))
            if int(kind_a[2]) ^ flip_a != int(kind_b[2]) ^ flip_b:
                raise Mismatch(f"the reset value of {name} differs")
    for state, value in constants.items():
        # The name is the bit here, so that the register can be found again.
        pairs.append((Constant(state), gold.value(removed[state][1]["D"]), (value, 0)))
    return pairs, len(shared)


def sabotage(path):
    """Changes one cell that matters: a flip-flop stores a constant, or an output is inverted."""
    netlist = json.loads(path.read_text())
    (module,) = netlist["modules"].values()
    outputs = {b for p in module["ports"].values() if p["direction"] == "output" for b in p["bits"]}
    for cell in module["cells"].values():
        if cell["type"] == "$lut" and cell["connections"]["Y"][0] in outputs:
            table = cell["parameters"]["LUT"]
            cell["parameters"]["LUT"] = "".join("10"[int(bit)] for bit in table)
            break
    else:
        name = next(n for n, p in module["ports"].items() if p["direction"] == "output")
        for bits in (module["ports"][name]["bits"], module["netnames"][name]["bits"]):
            bits[0] = "1" if bits[0] == "0" else "0"
    path.write_text(json.dumps(netlist))


def run(command, timeout):
    done = subprocess.run(command, capture_output=True, text=True, timeout=timeout)
    if done.returncode:
        raise Mismatch((done.stderr.strip() or done.stdout.strip())[-800:])
    return done.stdout


def width_of(signal, wires):
    """Number of bits of a signal in RTLIL: a wire, part of one, or several in braces."""
    width = 0
    for name, high, low in re.findall(r"([\\$]\S+)(?: \[(\d+)(?::(\d+))?\])?", signal):
        width += int(high) - int(low or high) + 1 if high else wires[name]
    return width


def unknown_without_match(text):
    """Makes full cases in RTLIL assign unknown values when no arm matches.

    Yosys itself takes the last arm then, which is only one of the right answers. So the attribute
    has another name here, and Yosys adds a default arm that keeps all values. It has no
    attributes, unlike default arms of the source, which have a source line, and is replaced.
    """
    wires = {}
    for line in re.findall(r"^  wire (.*)$", text, re.M):
        *options, name = line.split(" ")
        wires[name] = int(options[options.index("width") + 1]) if "width" in options else 1
    out, switches, full, before = [], [], False, ""
    for line in text.splitlines():
        depth, word = len(line) - len(line.lstrip()), line.strip()
        inner = switches[-1] if switches else None
        if word == f"attribute \\{FULL_CASE} 1":
            full = True
        elif word.startswith("switch "):
            switches.append({"depth": depth, "full": full, "targets": {}, "replaced": False})
            full = False
        elif inner and word == "end" and depth == inner["depth"]:
            switches.pop()
            if switches:
                switches[-1]["targets"].update(inner["targets"])
        elif inner and inner["replaced"]:
            continue
        elif inner and inner["full"] and depth == inner["depth"] + 2 and word == "case" \
                and not before.startswith("attribute "):
            inner["replaced"] = True
            out.append(line)
            out += [f"{' ' * (depth + 2)}assign {target} {width}'{'x' * width}"
                    for target, width in inner["targets"].items()]
            continue
        elif inner and word.startswith("assign ") and depth == inner["depth"] + 4:
            target = re.match(r"assign (\{.*?\}|\S+(?: \[[\d:]+\])?) ", word).group(1)
            if target != "{ }":
                inner["targets"][target] = width_of(target, wires)
        out.append(line)
        before = word
    return "\n".join(out) + "\n"


@functools.cache
def readable_names():
    """The option for full names in RTLIL. Older versions of Yosys lack it and always write them."""
    return "-readable" if "-readable" in run(["yosys", "-p", "help write_rtlil"], 60) else ""


def to_gates(read, top, out, timeout, verify=""):
    steps = f"{read}; hierarchy -check -top {top}; proc; flatten -noscopeinfo; memory_collect; memory_map; " \
            f"{verify}techmap -map {ROOT}/tools/pmux.v; simplemap; techmap; simplemap; dffunmap; opt_clean; write_json {out}"
    run(["yosys", "-q", "-p", steps], timeout)
    return json.loads(out.read_text())["modules"][top]


def promises_hold(gold, aig):
    """Whether at most one arm of each parallel case matches."""
    holds = 1
    for name, net in gold.module["netnames"].items():
        if name.endswith(".broken_promise"):
            value, unknown = gold.value(net["bits"][0])
            holds = aig.both(holds, aig.both(value, unknown ^ 1) ^ 1)
    return holds


def prove(design, includes, top, netlist, target, folder, promised, options):
    timeout = options.timeout
    liberty = target if isinstance(target, pathlib.Path) else None
    library = f"read_liberty -ignore_miss_func {liberty}; " if liberty else ""
    if target in FPGAS:
        library = FPGAS[target] + "; "
    reader = "read_verilog" if netlist.suffix == ".v" else "read_json"
    if netlist.suffix == ".v":
        # Icarus Verilog must accept the netlist too, with the cells as Yosys understands them.
        models = folder / "models.v"
        run(["yosys", "-q", "-p", f"{library}write_verilog {models}"], timeout)
        run(["iverilog", "-g2005", "-t", "null", "-s", top, netlist, models], timeout)
    processes, renamed = folder / "source.il", folder / "source.v"
    renamed.write_text(re.sub(r"\bfull_case\b", FULL_CASE, design.read_text(errors="replace")))
    run(["yosys", "-q", "-p", f"read_verilog -I {includes} {renamed}; hierarchy -check -top {top}; "
         f"write_rtlil {readable_names()} {processes}"], timeout)
    processes.write_text(unknown_without_match(processes.read_text()))
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        source = pool.submit(to_gates, f"read_rtlil {processes}", top, folder / "gold.json",
                             timeout)
        mapped = pool.submit(to_gates, f"{library}{reader} {netlist}", top,
                             folder / "gate.json", timeout, "check -assert; ")
        source, mapped = source.result(), mapped.result()
    free = set()
    while True:
        equal, wrong, detail = compare(source, mapped, folder, promised, free, not liberty,
                                       options)
        # A register that leaves its value is no constant, but may still not matter.
        changing = {name for name in wrong if isinstance(name, Constant)}
        if equal is not False or not changing:
            return equal, detail
        free |= changing


def differ_at_random(aig, pairs, holds):
    """The names of the pairs that differ for some of many random values."""
    if not pairs:
        return []
    numbers, everything = random.Random(2), (1 << PATTERNS) - 1
    value = aig.simulate({name: numbers.getrandbits(PATTERNS) for name in aig.inputs}, everything)
    return [name for name, a, b in pairs
            if ((value(a[0]) ^ value(b[0])) | value(b[1])) & ~value(a[1]) & value(holds)]


def compare(source, mapped, folder, promised, free, keeps_start, options):
    """Returns whether the designs are equal, what differs, and a text about it."""
    aig = Aig()
    gold, gate = Design(source, aig), Design(mapped, aig)
    pairs, registers = pair_up(gold, gate, aig, free, keeps_start)
    holds = promises_hold(gold, aig) if promised else 1
    hard = [options.skip is not None and not isinstance(name, Constant)
            and re.search(options.skip, name) is not None for name, _, _ in pairs]
    skipped = [pair for pair, skip in zip(pairs, hard) if skip]
    pairs = [pair for pair, skip in zip(pairs, hard) if not skip]
    wrong = differ_at_random(aig, skipped, holds)
    if wrong:
        return False, wrong, f"different: {', '.join(wrong[:8])}"
    known = [(a[0], b[0], aig.both(a[1] ^ 1, holds)) for _, a, b in pairs]
    aig_files = folder / "gold.aig", folder / "gate.aig"
    masks = [(aig.both(a, k), aig.both(b, k)) for a, b, k in known]
    # The netlist itself must be known wherever the source is.
    masks += [(0, aig.both(b[1], k)) for (_, _, b), (_, _, k) in zip(pairs, known)]
    aig.write(aig_files[0], [a for a, _ in masks])
    aig.write(aig_files[1], [b for _, b in masks])
    command = f"cec -T {options.timeout} {aig_files[0]} {aig_files[1]}"
    answer = run(["yosys-abc", "-c", command], options.timeout + 10)
    detail = f"{len(pairs)} points, {registers} register bits"
    if skipped:
        detail += f"; {len(skipped)} more NOT proven, only equal for {PATTERNS} random values"
    if "Networks are equivalent" in answer:
        return True, [], detail
    # Newer versions of ABC also list the values of all inputs and outputs.
    differing = re.findall(r"^Output po0*(\d+): Value", answer, re.M)
    wrong = [pairs[int(at) % len(pairs)][0] for at in differing]
    wrong = list(dict.fromkeys(wrong))
    if "NOT EQUIVALENT" in answer:
        shown = ", ".join(map(str, wrong[:8])) or answer.strip()[-500:]
        return False, wrong, f"different: {shown} ({detail})"
    return None, [], "undecided: " + answer.strip()[-200:]


def top_of(path):
    first = re.search(r"^// top: (\w+)", path.read_text(errors="replace"), re.M)
    return first.group(1) if first else path.stem


def check(job):
    design, target, promised, options = job
    liberty = target if isinstance(target, pathlib.Path) else None
    fpga = target in FPGAS
    label = f"{design.stem} {liberty.stem if liberty else target if fpga else f'lut{target}'}"
    label += " promised" if promised else ""
    start = time.time()
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        # Cells are written as Verilog, which the other proofs do not cover.
        suffix = "v" if liberty and not options.sabotage else "json"
        netlist, top = folder / f"netlist.{suffix}", top_of(design)
        includes = design.parent
        if not promised and PROMISE.search(design.read_text(errors="replace")):
            exact = folder / design.name
            exact.write_text(PROMISE.sub("keep_priority", design.read_text(errors="replace")))
            design = exact
        wanted = ["--liberty", liberty] if liberty else ["--fpga" if fpga else "--lut", str(target)]
        for pattern in options.dont_use if liberty else []:
            wanted += ["--dont-use", pattern]
        try:
            run([options.ferrite, "synth", "-q", "-I", includes, design, "--top", top, "-o", netlist, *wanted],
                options.timeout)
            if options.sabotage:
                sabotage(netlist)
            equal, detail = prove(design, includes, top, netlist, target, folder, promised,
                                  options)
        except Mismatch as problem:
            # A check that cannot run has not found the change either.
            equal, detail = None, str(problem)
        except subprocess.TimeoutExpired:
            equal, detail = None, f"no answer after {options.timeout} s"
    return label, equal is (not options.sabotage), detail, time.time() - start


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("designs", nargs="*", type=pathlib.Path)
    parser.add_argument("--ferrite", default=ROOT / "target/release/ferrite")
    parser.add_argument("--lut", type=int, nargs="*", default=[3, 4, 5, 6])
    parser.add_argument("--fpga", nargs="*", default=list(FPGAS), choices=list(FPGAS))
    parser.add_argument("--liberty", type=pathlib.Path, nargs="*",
                        default=[ROOT / "tests/liberty/tiny.lib"])
    parser.add_argument("--dont-use", nargs="*", default=[])
    parser.add_argument("--skip", metavar="REGEX", help="points that are too hard to prove")
    parser.add_argument("--sabotage", action="store_true")
    parser.add_argument("--timeout", type=int, default=50)
    parser.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    options = parser.parse_args()
    designs = options.designs or sorted((ROOT / "tests/designs").glob("*.v"))
    targets = [*options.lut, *options.fpga, *(path.resolve() for path in options.liberty)]
    jobs = [(design.resolve(), target, promised, options) for design in designs
            for target in targets for promised in (False, True)
            if not promised or PROMISE.search(design.read_text(errors="replace"))]
    failures = 0
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        for label, good, detail, seconds in pool.map(check, jobs):
            failures += not good
            print(f"{'ok' if good else 'FAILED':8} {label:32} {seconds:5.1f} s  {detail}", flush=True)
    wanted = "changes found" if options.sabotage else "proven equal"
    print(f"{len(jobs) - failures} of {len(jobs)} {wanted}")
    return failures > 0


if __name__ == "__main__":
    sys.exit(main())
