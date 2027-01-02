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

No method here can prove large multipliers that are built differently. With --skip, or a comment
`// only simulated:` in the design, points with matching names are left out of the proof. They are only compared for random values, and the result says so.

A register whose name ends in `$inverse` stores the inverse of the one in the source.

Memories in block RAM or LUT memory keep their content in other places, and writes to block RAM may wait for a cycle. So each bit
of the source's state is given as a function of the netlist's state there. The proof shows that the function
still holds after every clock, and for the values at power-on. What a block RAM gives for an address
that is written at the same moment counts as unknown, unless the source allows it with `no_rw_check`.

A read whose address comes from a register is different: the output of the block RAM, or what was written last, must
always equal the element with that address. The proof starts from states in which this holds, and shows that it
holds again after a clock.

GHDL reads designs in VHDL, as a plugin of Yosys. Without it, these proofs are skipped, which the last line says. They
count neither as proven nor as failed.

A clock gate passes the clock if its enable was 1 before the edge. So a flip-flop behind it is taken as one with the clock
of the gate that stores its own value while the enable is 0. Nothing else may read the output of a gate.
"""

import argparse
import concurrent.futures
import dataclasses
import copy
import functools
import itertools
import json
import os
import pathlib
import random
import re
import subprocess
import sys
import tempfile
import threading
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
# A register is given by what it stores, its clock, and its asynchronous reset with the value.
# A flip-flop that takes its value from a pin while a signal is active, as an asynchronous reset does.
LATCHES = ("$_DLATCH_N_",)
LOADED = re.compile(r"\$_ALDFF_([NP])([NP])_$")
FLOP = re.compile(r"\$_DFF_([NP])(?:([NP])([01]))?_$")

INVERSE = "$inverse"
# FPGAs whose cells Yosys can describe.
FPGAS = {name: "read_verilog -defer +/ice40/cells_sim.v" for name in ("ice40", "ice40up")}
FPGAS["ecp5"] = f"read_verilog -defer +/ecp5/cells_sim.v {ROOT}/tools/ecp5_multiplier.v " \
                f"{ROOT}/tools/ecp5_block_ram.v"

# An element of an array, and one of its bits.
ELEMENT = re.compile(r"(.*?)\[(-?\d+)\](?:\[(\d+)\])?")
# State of the netlist that the source does not have: of block RAMs, and of writes that wait.
EXTRA = re.compile(r"\$(ram\d+\[\d+\]\.(memory\[|RDATA_I|q(\[|$))|ram$|(ram\d+\$)?forward(\[\d+\])?$|data$|"
                   r"written\[\d+\]$|write_\w+\[\d+\]$)")
ANY_ON_COLLISION = re.compile(r"\bno_rw_check\b")

# GHDL splits an array that is written in parts into one memory for each, with a number.
LANE = re.compile(r"(.*):(\d+)\[(\d+)\]")

PROMISE = re.compile(r"\bparallel_case\b")
FULL_CASE = "promised_full_case"


# What ABC says after a proof, and the seconds after which a second way to prove joins the first.
EQUAL = "Networks are equivalent"
HEAD_START = 60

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
        if a == 0 or b == 0 or a == b ^ 1:
            return 0
        if b == 1 or a == b:
            return a
        if a == 1:
            return b
        a, b = max(a, b), min(a, b)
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

    def __init__(self, module, aig, clock_gates=None):
        self.module, self.aig = module, aig
        self.bits = {"0": (0, 0), "1": (1, 0), "x": (0, 1), "z": (0, 1)}
        self.drivers = {}
        self.flops, gates, latches = [], {}, {}
        for cell in module["cells"].values():
            pins = {name: bits[0] for name, bits in cell["connections"].items() if bits}
            kind, loaded = FLOP.match(cell["type"]), LOADED.match(cell["type"])
            if kind:
                self.flops.append((kind.groups(), pins))
            elif loaded and pins["AD"] in ("0", "1"):
                self.flops.append(((*loaded.groups(), pins["AD"]), {**pins, "R": pins["L"]}))
            elif cell["type"] in LATCHES:
                latches[pins["Q"]] = pins
            elif cell["type"] in (clock_gates or {}):
                clock, enable, output = (pins[pin] for pin in clock_gates[cell["type"]])
                gates[output] = clock, enable
            elif "Y" not in pins:
                raise Mismatch(f"unexpected cell {cell['type']}")
            else:
                self.drivers[pins["Y"]] = (cell["type"], pins)
        for output, (kind, pins) in self.drivers.items():
            # A clock AND a latch that follows its data while the clock is 0. No other latch can be proven.
            for clock, latch in ((pins["A"], pins.get("B")), (pins.get("B"), pins["A"])):
                if kind == "$_AND_" and latch in latches and latches[latch]["E"] == clock:
                    gates[output] = clock, latches[latch]["D"]
        self.add_enables(gates)
        self.states = {pins["Q"]: pins for _, pins in self.flops}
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

    def add_enables(self, gates):
        """Connects flip-flops behind clock gates to the clock itself. They keep their values without the enable."""
        for (edge, *_), pins in self.flops:
            passed = 0
            while pins["C"] in gates:
                if edge != "P":
                    raise Mismatch("a flip-flop behind a clock gate stores with the falling edge")
                passed += 1
                if passed > len(gates):
                    raise Mismatch("clock gates form a loop")
                pins["C"], enable = gates[pins["C"]]
                data = "enabled", pins["Q"], passed
                self.drivers[data] = "$_MUX_", {"A": pins["Q"], "B": pins["D"], "S": enable, "Y": data}
                pins["D"] = data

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
            elif known is not None and not set(names) & known and \
                    known & set(self.names.get(inverse.get(state), [])):
                names, flip = self.names.get(inverse[state], []), 1
            for name in names:
                found[name] = (kind, pins, flip)
            if not names:
                raise Mismatch(f"a register has no name: {pins}")
            # All names of one register share the input of the first.
            self.bits[state] = (None, names, flip)
        return found

    def support(self, bit):
        """The registers that a bit depends on."""
        seen, stack = set(), [bit]
        while stack:
            top = stack.pop()
            if top not in seen:
                seen.add(top)
                if top in self.drivers:
                    stack.extend(pin for name, pin in self.drivers[top][1].items() if name != "Y")
        return {bit for bit in seen if bit in self.states}

    def after_clock(self, unknown):
        """The same design with the state after a clock. Ports are unknown then. `unknown` tells for some
        registers when they store an unknown value."""
        later = copy.copy(self)
        later.bits = {"0": (0, 0), "1": (1, 0), "x": (0, 1), "z": (0, 1)}
        for _, pins in self.flops:
            value, flag = self.value(pins["D"])
            later.bits[pins["Q"]] = value, self.aig.either(flag, unknown.get(pins["Q"], 0))
        return later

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


@dataclasses.dataclass
class Ice40Ram:
    """An SB_RAM40_4K, as Yosys describes it: registers for a whole row, of which the output takes some."""
    name: str
    memory: str
    low: int
    width: int
    # Names of the registers with the address, if the read shows an element at any time.
    address: str | None
    mode: int

    ADDRESS_WIDTH = 11

    def places(self):
        """Element, bit and state for each bit of the cell that belongs to the array."""
        shared = 1 << self.mode
        for row, pin in ((row, pin) for row in range(256) for pin in range(16)):
            bit = pin // shared
            if bit < self.width:
                yield row + 256 * (pin % shared), self.low + bit, f"{self.name}.memory[{row}][{pin}]"

    def outputs(self, bit):
        """The registers whose OR is a bit of the output."""
        shared = 1 << self.mode
        return [f"{self.name}.RDATA_I[{(bit - self.low) * shared + at}]" for at in range(shared)]

    def read_address(self, at):
        return f"{self.name}.RADDR[{at}]"

    def collision(self, pin, equal, aig):
        """Output registers that may read what is written, each with the condition for it."""
        if pin("RCLK") != pin("WCLK"):
            return
        hit = 1
        for enable in ("RE", "RCLKE", "WE", "WCLKE"):
            hit = aig.both(hit, pin(enable))
        for at in range(8):
            hit = aig.both(hit, equal(pin(f"RADDR[{at}]"), pin(f"WADDR[{at}]")))
        for at in range(16):
            masked = aig.either(pin(f"WMASK_I[{at}]"), pin(f"RMASK_I[{at}]"))
            yield f"{self.name}.RDATA_I[{at}]", aig.both(hit, masked ^ 1)


@dataclasses.dataclass
class Ecp5Ram:
    """A DP16KD, as tools/ecp5_block_ram.v describes it."""
    name: str
    memory: str
    low: int
    width: int
    address: str | None
    # Width of a word, and its pin for each bit.
    word: int
    pins: list

    # What the model takes for granted.
    PARAMETERS = {"CLKAMUX": "CLKA", "CLKBMUX": "CLKB", "REGMODE_A": "NOREG", "REGMODE_B": "NOREG",
                  "RESETMODE": "SYNC", "GSR": "DISABLED"}
    PINS = {"WEB": "0", "RSTA": "0", "RSTB": "0", "OCEA": "1", "OCEB": "1",
            **{f"CS{port}{at}": "0" for port in "AB" for at in range(3)}}

    @property
    def shift(self):
        """The lowest bit of the address that belongs to the number of the word."""
        return {1: 0, 2: 1, 4: 2, 9: 3, 18: 4, 36: 5}[self.word]

    @property
    def ADDRESS_WIDTH(self):
        return 14 - self.shift

    def places(self):
        for element in range(1 << self.ADDRESS_WIDTH):
            for bit, pin in enumerate(self.pins):
                yield element, self.low + bit, f"{self.name}.memory[{element}]{self.place(pin)}"

    def place(self, pin):
        return f"[{pin}]" if self.word > 1 else ""

    def outputs(self, bit):
        return [f"{self.name}.q{self.place(self.pins[bit - self.low])}"]

    def read_address(self, at):
        return f"{self.name}.ADB{self.shift + at}"

    def collision(self, pin, equal, aig):
        if pin("CLKB") != pin("CLKA"):
            return
        hit = 1
        for enable in ("CEA", "WEA", "CEB"):
            hit = aig.both(hit, pin(enable))
        for at in range(self.shift, 14):
            hit = aig.both(hit, equal(pin(f"ADA{at}"), pin(f"ADB{at}")))
        for at in self.pins:
            enable = pin(f"ADA{at // 9}") if self.word >= 18 else 1
            yield f"{self.name}.q{self.place(at)}", aig.both(hit, enable)

    def check(self, cell):
        """Refuses what the model does not cover, and returns how many words the addresses can reach."""
        parameters, pins = cell["parameters"], {pin: net[0] for pin, net in cell["connections"].items()}
        for found, all_wanted in ((parameters, self.PARAMETERS), (pins, self.PINS)):
            for key, wanted in all_wanted.items():
                if found.get(key) != wanted:
                    raise Mismatch(f"{self.name} has {key} {found.get(key)}, not {wanted}")
        if parameters["DATA_WIDTH_A"] != parameters["DATA_WIDTH_B"]:
            raise Mismatch(f"{self.name} writes and reads words of different widths")
        high = 13
        while high > self.shift and pins[f"ADA{high}"] == pins[f"ADB{high}"] == "0":
            high -= 1
        return 2 << high - self.shift


class Memories:
    """The state of arrays in memory cells, as a function of the state of the netlist."""

    def __init__(self, gold, gate, rams, lut_rams, aig, may_collide):
        self.gold, self.gate, self.aig = gold, gate, aig
        self.nets = {name: bit for bit, names in gate.names.items() for name in names}
        # Constant bits have no name of their own.
        for name, net in gate.module["netnames"].items():
            for at, bit in enumerate(net["bits"]):
                self.nets.setdefault(f"{name}[{at}]" if len(net["bits"]) > 1 else name, bit)
        self.states = gate.states
        self.rams = rams
        self.any = bool(rams or lut_rams)
        self.may_collide = may_collide
        # Every place of a bit, as there may be a copy for each read port.
        self.places = {}
        for ram in rams:
            for element, bit, name in ram.places():
                state = self.nets.get(name)
                if state in self.states:
                    self.places.setdefault((ram.memory, element, bit), []).append(state)

        for name, memory, first, low, width in lut_rams:
            for row, bit in ((row, bit) for row in range(16) for bit in range(width)):
                state = self.nets.get(f"{name}.mem[{row}][{bit}]")
                if state in self.states:
                    self.places.setdefault((memory, first + row, low + bit), []).append(state)

        # The bits of the source's arrays, by register. Their first element may have any number.
        memories = {ram.memory for ram in rams} | {memory for _, memory, *_ in lut_rams}
        elements = {}
        for _, pins in gold.flops if self.any else []:
            for name in gold.names.get(pins["Q"], []):
                element = ELEMENT.fullmatch(name)
                if element and element[1] in memories:
                    elements[pins["Q"]] = element[1], int(element[2]), int(element[3] or 0)
        first = {}
        for memory, number, _ in elements.values():
            first[memory] = min(number, first.get(memory, number))
        self.elements = {state: (memory, number - first[memory], bit)
                         for state, (memory, number, bit) in elements.items()}
        self.fixed = {}

    def bind(self, shared):
        """Makes the state that the source lacks inputs of the logic, the same one for all copies."""
        written = {(memory, bit) for memory, _, bit in self.elements.values()}
        for (memory, element, bit), states in self.places.items():
            for state in states:
                start = self.gate.initial(state)
                if (memory, bit) in written or start is None:
                    self.gate.bits[state] = (self.aig.input(f"memory {memory}[{element}][{bit}]"), 0)
                else:
                    # Nothing writes this bit of any element. The proof shows that it never changes.
                    self.gate.bits[state] = (start, 0)
                    self.fixed[state] = start
        for state, entry in list(self.gate.bits.items()):
            if len(entry) == 3 and not shared & set(entry[1]) and \
                    any(EXTRA.search(name) for name in entry[1]):
                self.gate.bits[state] = (self.aig.input(f"state {entry[1][0]}") ^ entry[2], 0)

    def collisions(self):
        """When the output registers of block RAMs store a bit that is written at the same moment."""
        found, aig = {}, self.aig

        def equal(a, b):
            return self.gate.differ(a, b) ^ 1

        for ram in self.rams:
            # A promise about reads into registers says nothing about other reads.
            if not self.may_collide and not ram.address:
                continue

            def pin(what):
                return self.gate.value(self.nets[f"{ram.name}.{what}"])[0]

            found.update((self.nets[net], hit) for net, hit in ram.collision(pin, equal, aig))
        return found

    def nearest(self, name, what):
        """The net of a flag that serves this bit and those after it, up to the next flag."""
        base, bit = re.fullmatch(r"(.*?)(?:\[(\d+)\])?", name).groups()
        if bit is None:
            return self.nets.get(name + what)
        names = (f"{base}[{at}]{what}" for at in range(int(bit), -1, -1))
        return next((self.nets[name] for name in names if name in self.nets), None)

    def either_of(self, design, flag, new, old):
        """`new` where the flag is set, else `old`, which may be unknown where nothing takes it."""
        return design.gate("$_MUX_", design.value(old), design.value(new), flag)

    def parts(self, state):
        """How the netlist holds a register of the source: the nets for the data that waits, for what is stored,
        and for everything that must be 1 (or equal) for data to wait. None if it does not."""
        key = self.elements.get(state)
        if key in self.places:
            memory, number, bit = key
            flag = self.nearest(f"{memory}$write_enable[{bit}]", "")
            data = self.nets.get(f"{memory}$write_data[{bit}]")
            # Nothing waits for a bit that is never written.
            if flag is None or data is None:
                return None, self.places[key][0], None, []
            address = []
            while f"{memory}$write_address[{len(address)}]" in self.nets:
                at = len(address)
                address.append((self.nets[f"{memory}$write_address[{at}]"], number >> at & 1))
            if number >> len(address):
                raise Mismatch(f"the address of {memory} is too short")
            return data, self.places[key][0], flag, address
        for name in self.gold.names.get(state, []):
            if name + "$ram" in self.nets:
                data, stored = self.nets.get(name + "$data"), self.nets[name + "$ram"]
                return data, stored, data and self.nearest(name, "$forward"), []
            if name in self.nets and self.nets[name] not in self.states:
                return None, self.nets[name], None, []
        return None

    def value(self, parts, design):
        """The value of a register of the source, with the netlist's state in `design`."""
        waiting, stored, flag, address = parts
        if flag is None:
            return design.value(stored)
        waits = design.value(flag)
        for bit, wanted in address:
            value, unknown = design.value(bit)
            waits = design.conjunction(waits, (value ^ 1 ^ wanted, unknown))
        return self.either_of(design, waits, waiting, stored)

    def pairs(self, held, collisions):
        """What must be equal so that the functions in `held`, by register, still hold after a clock."""
        if not self.any:
            return
        gold, later, clocks = self.gold, self.gate.after_clock(collisions), {}
        yield from self.followers.pairs(later)
        for state, value in self.fixed.items():
            yield f"fixed {self.gate.names[state][0]}", (value, 0), later.value(state)
        gold_pins = {pins["Q"]: (kind, pins) for kind, pins in gold.flops}
        gate_kinds = {pins["Q"]: kind for kind, pins in self.gate.flops}
        copies = {states[0]: states for states in self.places.values()}
        for state, parts in held.items():
            (kind, pins), name = gold_pins[state], gold.names[state][0]
            if kind[1]:
                raise Mismatch(f"the asynchronous reset of {name} differs")
            yield name + " data", gold.value(pins["D"]), self.value(parts, later)
            waiting, stored, flag, address = parts
            clock = flip_lit(gold.value(pins["C"]), kind[0] == "N")
            nets = [stored, waiting, flag, *(bit for bit, _ in address)]
            places = copies.get(stored, [])
            # Parts of a write serve many bits, so each pair of clocks is compared once.
            for used in {reg for net in nets if net for reg in self.gate.support(net)} | {*places}:
                other = flip_lit(self.gate.value(self.states[used]["C"]), gate_kinds[used][0] == "N")
                clocks[clock, other] = name
            for place in places[1:]:
                yield name + " copy", later.value(stored), later.value(place)
            self.check_start(gold.initial(state), name, flag, places)
        for (clock, other), name in clocks.items():
            yield name + " clock", clock, other

    def check_start(self, start, name, flag, places):
        """Nothing may wait at power-on, and a memory must hold the values of the source."""
        if places and flag is not None and self.gate.initial(flag) != 0:
            raise Mismatch(f"a write to {name} may wait at power-on")
        if start is not None and (not places or any(self.gate.initial(at) != start for at in places)):
            raise Mismatch(f"the value of {name} at power-on differs")


class Followers:
    """Reads from block RAM whose address comes from a register. They show an element at any time."""

    def __init__(self, memories):
        self.memories, self.gold, self.gate = memories, memories.gold, memories.gate
        self.aig = memories.aig
        self.gold_nets = {name: bit for bit, names in self.gold.names.items() for name in names}
        self.elements = {key: state for state, key in memories.elements.items()}
        # The cells of each port, ports of one memory together.
        self.ports = {}
        for ram in memories.rams:
            if ram.address:
                port = re.match(r"(.*\$ram\d+)\[\d+\]$", ram.name)[1]
                self.ports.setdefault(ram.memory, {}).setdefault(port, (ram.address.split(), []))[1].append(ram)

    def address(self, names):
        """The bits of an address in the source now."""
        return [(int(name), 0) if name in "01" else self.gold.value(self.gold_nets[name])
                for name in names]

    def read(self, memory, bit, address, later):
        """A bit of the element with an address, as in the source, before or after a clock."""
        values = []
        for element in range(1 << len(address)):
            key = memory, element, bit
            if key in self.elements:
                state = self.elements[key]
                values.append(self.gold.value(self.gold.states[state]["D"] if later else state))
            else:
                # Nothing writes this bit, or there is no such element.
                places = self.memories.places.get(key, [None])
                fixed = self.memories.fixed.get(places[0])
                values.append((0, 1) if fixed is None else (fixed, 0))
        for choice in address:
            values = [self.gold.gate("$_MUX_", low, high, choice)
                      for low, high in zip(values[::2], values[1::2])]
        return values[0]

    def flags(self, memory, port):
        """The flags of a port, by the lowest bit that they serve."""
        names = {bit: f"{port}$forward[{bit}]" for bit in range(1 + max(key[2] for key in self.memories.places
                                                                       if key[0] == memory))}
        nets = {bit: self.memories.nets.get(name) for bit, name in names.items()}
        return {bit: net for bit, net in nets.items() if net in self.gate.states}

    def flag(self, port, bit):
        """The flag that tells whether a port takes a bit from what was written last. None if it never does."""
        if f"{port.rpartition('$')[0]}$written[{bit}]" not in self.memories.nets:
            return None
        return self.memories.nearest(f"{port}$forward[{bit}]", "")

    def pins(self, cell, bit):
        """The registers in a block RAM whose OR is a bit of its output."""
        nets = [self.memories.nets[name] for name in cell.outputs(bit)]
        return [net for net in nets if net in self.gate.states]

    def differ(self, a, b):
        """Whether two addresses differ."""
        result = 0
        for (left, _), (right, _) in zip(a, b):
            result = self.aig.either(result, self.gate.differ(left, right))
        return result

    def bind(self):
        """Gives the output registers of block RAMs and what was written last only values that can occur."""
        aig, bits = self.aig, self.gate.bits
        for memory, ports in self.ports.items():
            bound, written = [], {}
            for port, (names, cells) in ports.items():
                address = self.address(names)
                flags = self.flags(memory, port)
                for lane, flag in flags.items():
                    # Two ports that both take what was written last read the same address.
                    for others, where in bound:
                        if lane in others:
                            clash = aig.both(bits[others[lane]][0], self.differ(address, where))
                            bits[flag] = aig.both(bits[flag][0], clash ^ 1), 0
                bound.append((flags, address))
                for cell in cells:
                    for bit in range(cell.low, cell.low + cell.width):
                        element, unknown = self.read(memory, bit, address, False)
                        flag = self.flag(port, bit)
                        takes = bits[flag][0] if flag else 0
                        state = self.memories.nets.get(f"{memory}$written[{bit}]")
                        if state in self.gate.states:
                            written.setdefault(state, []).append((aig.both(takes, unknown ^ 1), element))
                        self.bind_output(self.pins(cell, bit), aig.both(takes ^ 1, unknown ^ 1), element)
            for state, choices in written.items():
                value = bits[state][0]
                for takes, element in reversed(choices):
                    value = aig.either(aig.both(takes, element), aig.both(takes ^ 1, value))
                bits[state] = value, 0

    def bind_output(self, pins, holds, element):
        """Makes the OR of some registers equal to a bit where `holds`, and leaves them free otherwise."""
        aig, bits = self.aig, self.gate.bits
        others = 0
        for pin in pins[1:]:
            others = aig.either(others, bits[pin][0])
        for at, pin in enumerate(pins):
            free = bits[pin][0]
            value = aig.both(element, free if at else aig.either(free, others ^ 1))
            bits[pin] = aig.either(aig.both(holds, value), aig.both(holds ^ 1, free)), 0

    def pairs(self, later):
        """What must be equal so that every port still shows its element after a clock."""
        for memory, ports in self.ports.items():
            before = []
            for port, (names, cells) in ports.items():
                # Where the source has an unknown address, that of the netlist counts.
                address = [self.gate.value(self.memories.nets[cells[0].read_address(at)])
                           for at in range(len(names))]
                yield from self.addresses(port, names, cells, address)
                flags = self.flags(memory, port)
                for cell in cells:
                    for bit in range(cell.low, cell.low + cell.width):
                        shown = (0, 0)
                        for pin in self.pins(cell, bit):
                            shown = later.gate("$_OR_", shown, later.value(pin))
                        flag = self.flag(port, bit)
                        if flag:
                            written = later.value(self.memories.nets[f"{memory}$written[{bit}]"])
                            shown = later.gate("$_MUX_", shown, written, later.value(flag))
                        yield f"{port} shows {bit}", self.read(memory, bit, address, True), shown
                for other, where in before:
                    for lane in flags.keys() & other.keys():
                        clash = self.aig.both(later.value(flags[lane])[0], later.value(other[lane])[0])
                        yield f"{port} same address", (0, 0), \
                            (self.aig.both(clash, self.differ(address, where)), 0)
                before.append((flags, address))

    def addresses(self, port, names, cells, address):
        """The block RAM must read what the registers with the address get."""
        starts = []
        for at, name in enumerate(names):
            if name in "01":
                wanted = int(name), 0
            else:
                state = self.gold_nets[name]
                pins = self.gold.states.get(state)
                if pins is None:
                    wanted = self.gold.value(state)
                else:
                    wanted = self.gold.value(pins["D"])
                    starts.append(self.gold.initial(state))
                    yield from self.clocks(port, state, cells)
                # A register for it in the netlist must get just the same, also if that is unknown.
                kept = self.memories.nets.get(name)
                if kept in self.gate.states:
                    flip = self.gate.bits[kept][0] ^ self.gold.bits[state][0]
                    stored, unknown = self.gate.value(self.gate.states[kept]["D"])
                    yield f"{port} address {at} kept", address[at], (stored ^ flip, unknown)
            yield f"{port} address {at}", wanted, address[at]
            for cell in cells[1:]:
                yield f"{port} address {at} copy", address[at], \
                    self.gate.value(self.memories.nets[cell.read_address(at)])
        for cell in cells:
            for at in range(len(names), cell.ADDRESS_WIDTH):
                yield f"{port} address {at}", (0, 0), self.gate.value(self.memories.nets[cell.read_address(at)])
        memory = re.match(r"(.*)\$ram\d+$", port)[1]
        known = any(key[0] == memory and self.gold.initial(state) is not None
                    for key, state in self.elements.items()) or \
            any(key[0] == memory and places[0] in self.memories.fixed
                for key, places in self.memories.places.items())
        if known and None not in starts:
            raise Mismatch(f"{port} does not show its element at power-on")

    def clocks(self, port, state, cells):
        """All registers of a port must have the clock of the address."""
        kind = {pins["Q"]: kind for kind, pins in self.gold.flops}[state]
        if kind[1]:
            raise Mismatch(f"the address of {port} has an asynchronous reset")
        clock = flip_lit(self.gold.value(self.gold.states[state]["C"]), kind[0] == "N")
        memory = re.match(r"(.*)\$ram\d+$", port)[1]
        used = set()
        for cell in cells:
            for bit in range(cell.low, cell.low + cell.width):
                used |= {*self.pins(cell, bit), self.flag(port, bit),
                         self.memories.nets.get(f"{memory}$written[{bit}]")}
        kinds = {pins["Q"]: kind for kind, pins in self.gate.flops}
        others = {flip_lit(self.gate.value(self.gate.states[reg]["C"]), kinds[reg][0] == "N")
                  for reg in used if reg in self.gate.states}
        for other in others:
            yield f"{port} clock", clock, other


def pair_up(gold, gate, aig, free, keeps_start, memories):
    """Everything that must be equal, as name, bit of the source and bit of the netlist.

    Registers in `free` are known not to be constant. `keeps_start` tells whether the cells of the netlist
    have a value at power-on.
    """
    gold_flops = gold.find_registers(None)
    gate_flops = gate.find_registers(set(gold_flops))
    shared = {name for name in gate_flops if name in gold_flops}
    memories.bind(shared)
    for state, entry in list(gate.bits.items()):
        if len(entry) == 3:
            names = sorted(name for name in entry[1] if name in shared)
            if not names:
                raise Mismatch(f"the source has no register {entry[1]}")
            gate.bits[state] = (aig.input("register " + names[0]) ^ entry[2], 0)
    # One register of the netlist may hold several of the source, if the proof shows that they stay equal.
    for state, entry in list(gold.bits.items()):
        if len(entry) == 3 and (names := sorted(name for name in entry[1] if name in shared)):
            _, pins, flip = gate_flops[names[0]]
            gold.bits[state] = flip_lit(gate.bits[pins["Q"]], flip)
    held = {}
    if memories.any:
        for _, pins in gold.flops:
            if len(gold.bits[pins["Q"]]) == 3 and (parts := memories.parts(pins["Q"])):
                held[pins["Q"]] = parts
    # Registers that the netlist lacks must be constant or not matter. If none leaves its value while
    # all have theirs, then none ever does. The others are free inputs, so the proof fails if they
    # matter.
    removed = {pins["Q"]: (kind, pins) for kind, pins in gold.flops
               if len(gold.bits[pins["Q"]]) == 3 and pins["Q"] not in held}
    constants = constants_of(gold.module, removed, free) if removed else {}
    for state in removed:
        name = "removed " + gold.names[state][0]
        gold.bits[state] = (constants[state] if state in constants else aig.input(name), 0)
    for design in (gold, gate):
        for name, bit in design.port_bits("input"):
            design.bits[bit] = (aig.input("port " + name), 0)
    for state, parts in held.items():
        gold.bits[state] = memories.value(parts, gate)
    memories.followers = Followers(memories)
    memories.followers.bind()
    collisions = memories.collisions()
    pairs = list(memories.pairs(held, collisions))
    gate_outputs = dict(gate.port_bits("output"))
    for name, bit in gold.port_bits("output"):
        pairs.append((name, gold.value(bit), gate.value(gate_outputs.pop(name))))
    if gate_outputs:
        raise Mismatch(f"extra outputs {sorted(gate_outputs)}")
    for name in sorted(shared):
        (kind_a, a, flip_a), (kind_b, b, flip_b) = gold_flops[name], gate_flops[name]
        stored, unknown = flip_lit(gate.value(b["D"]), flip_b)
        pairs.append((name + " data", flip_lit(gold.value(a["D"]), flip_a),
                      (stored, aig.either(unknown, collisions.get(b["Q"], 0)))))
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
    return pairs, len(shared) + len(held)


@functools.cache
def clock_gates_of(liberty):
    """The names of the clock, the enable and the output of each clock gate in a library."""
    found = {}
    for cell in re.split(r"^\s*cell\s*\(", liberty.read_text(), flags=re.M)[1:]:
        if not re.search(r'clock_gating_integrated_cell\s*:\s*"latch_posedge"', cell):
            continue
        pins = {}
        for pin in re.split(r"\bpin\s*\(", cell)[1:]:
            role = re.search(r'clock_gate_(clock|enable|out)_pin\s*:\s*"?true', pin)
            if role:
                pins[role[1]] = re.match(r'\s*"?(\w+)', pin)[1]
        found[re.match(r'\s*"?(\w+)', cell)[1]] = pins["clock"], pins["enable"], pins["out"]
    return found


def sabotage(path, clock_gates=None):
    """Changes one cell that matters: a clock is never stopped, a block RAM reads elsewhere, or an output is
    inverted."""
    netlist = json.loads(path.read_text())
    (module,) = netlist["modules"].values()
    for cell in module["cells"].values():
        if cell["type"] in (clock_gates or {}):
            cell["connections"][clock_gates[cell["type"]][1]] = ["1"]
            path.write_text(json.dumps(netlist))
            return
    for cell in module["cells"].values():
        pins = cell["connections"]
        if cell["type"] == "DP16KD":
            pins["ADB5"], pins["ADB6"] = pins["ADB6"], pins["ADB5"]
            path.write_text(json.dumps(netlist))
            return
        pin = {"SB_RAM40_4K": "RADDR", "TRELLIS_DPR16X4": "RAD"}.get(cell["type"])
        if pin:
            address = pins[pin]
            address[:2] = address[1], address[0]
            path.write_text(json.dumps(netlist))
            return
    outputs = {b for p in module["ports"].values() if p["direction"] == "output" for b in p["bits"]}
    for cell in module["cells"].values():
        if cell["type"] == "$lut" and cell["connections"]["Y"][0] in outputs:
            table = cell["parameters"]["LUT"]
            cell["parameters"]["LUT"] = "".join("10"[int(bit)] for bit in table)
            break
    else:
        name = next(n for n, p in module["ports"].items() if p["direction"] == "output")
        connections = [cell["connections"] for cell in module["cells"].values()]
        for bits in (module["ports"][name]["bits"], module["netnames"][name]["bits"]):
            # An output may also get its 0 from a cell without inputs.
            zeros = ["0", *(pins["LO"][0] for pins in connections if list(pins) == ["LO"])]
            bits[0] = "1" if bits[0] in zeros else "0"
    path.write_text(json.dumps(netlist))


def run(command, timeout):
    done = subprocess.run(command, capture_output=True, text=True, timeout=timeout)
    if done.returncode:
        raise Mismatch((done.stderr.strip() or done.stdout.strip())[-800:])
    return done.stdout


def first_proof(commands, timeout, head_start=HEAD_START):
    """The output of the first command that proves the designs equal, or that of the last one.

    Each command starts when those before it have ended, or have run for some time.
    """
    def start(at):
        if at:
            ended[at - 1].wait(head_start)
        if proven.is_set():
            return None
        process = subprocess.Popen(commands[at], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        processes.append(process)
        if proven.is_set():
            process.kill()
        try:
            output = process.communicate(timeout=timeout)[0]
        except subprocess.TimeoutExpired:
            process.kill()
            process.communicate()
            return None
        finally:
            ended[at].set()
        if process.returncode:
            return f"failed: {output.replace(EQUAL, '')}"
        if EQUAL in output:
            proven.set()
            for other in processes:
                if other.poll() is None:
                    other.kill()
        return output

    proven, ended, processes = threading.Event(), [threading.Event() for _ in commands], []
    with concurrent.futures.ThreadPoolExecutor(len(commands)) as pool:
        outputs = list(pool.map(start, range(len(commands))))
    proofs = [output for output in outputs if output and EQUAL in output]
    if proofs:
        return proofs[0]
    if outputs[-1] is None:
        raise subprocess.TimeoutExpired(commands[-1], timeout)
    return outputs[-1]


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


def is_vhdl(design):
    return design.suffix.lower() in (".vhd", ".vhdl")


def files_of(design):
    """A design with the files that a comment in it names."""
    return [design, *(design.parent / name for name in (note_of(design, "with") or "").split())]


def without_parameters(text, module):
    """A source in Verilog in which the instances of a module have no parameters."""
    for found in reversed(list(re.finditer(rf"\b{module}\s*(?=#\s*\()", text))):
        end, depth = text.index("(", found.end()), 1
        while depth:
            end += 1
            depth += {"(": 1, ")": -1}.get(text[end], 0)
        text = text[:found.end()] + text[end + 1:]
    return text


def read_mixed(files, top, folder):
    """Commands for Yosys that read a design in Verilog and VHDL.

    GHDL elaborates entities before Verilog is read. If the top module is in Verilog, a comment tells the generics that
    it gives to an entity, as in `// generics of counter: width=7`, and the instance itself loses them.
    """
    vhdl = " ".join(str(path) for path in files if is_vhdl(path))
    texts = [path.read_text(errors="replace") for path in files if not is_vhdl(path)]
    commands = [f"ghdl --std=08 {vhdl} -e {top}"] if is_vhdl(files[0]) else []
    for entity, generics in re.findall(r"^// generics of (\w+):(.*)$", texts[0], re.M) if not commands else []:
        given = " ".join(f"-g{generic}" for generic in generics.split())
        commands.append(f"ghdl --std=08 {given} {vhdl} -e {entity}")
        texts = [without_parameters(text, entity) for text in texts]
    verilog = folder / "mixed.v"
    verilog.write_text("".join(re.sub(r"\bfull_case\b", FULL_CASE, text) for text in texts))
    return "; ".join([*commands, f"read_verilog {verilog}"])


@functools.cache
def has_ghdl():
    """Whether Yosys can read VHDL."""
    return subprocess.run(["yosys", "-m", "ghdl", "-p", "help ghdl"], capture_output=True).returncode == 0


def counts_up(text, name):
    """Whether the indices of an array in VHDL are `0 to 3` and not `3 downto 0`."""
    bounds = r"[^;]*?\b(to|downto)\b"
    leaf = re.escape(name.rpartition(".")[2])
    found = re.search(rf"\b(?:signal|variable)\b[^:;]*\b{leaf}\b[^:;]*:\s*([\w.]+)\s*(?:\({bounds})?", text, re.I)
    if not found:
        return False
    word = found[2]
    if not word:
        kind = re.escape(found[1].rpartition(".")[2])
        of = re.search(rf"\btype\s+{kind}\s+is\s+array\s*\({bounds}", text, re.I)
        word = of and of[1]
    return bool(word) and word.lower() == "to"


def add_vhdl_names(source, mapped, memories, text):
    """Names the bits of arrays in what GHDL made of a design as Ferrite does, with the number of the element first.

    GHDL has one long word for an array that it does not take for a memory, with the leftmost element in the highest
    bits. Wrong names can only make a proof fail, as all bits are still compared.
    """
    nets, used = source["netnames"], {}
    names = [f"{name}[{at}]" if len(net["bits"]) > 1 else name
             for name, net in mapped["netnames"].items() for at in range(len(net["bits"]))]
    names = [name.removesuffix(INVERSE) for name in names] + memories
    for element in filter(None, map(ELEMENT.fullmatch, names)):
        if element[3]:
            used.setdefault(element[1], set()).add((int(element[2]), int(element[3])))
    added = {}
    for name, places in used.items():
        if name in nets:
            bits = nets[name]["bits"]
            least, count = max(bit for _, bit in places) + 1, max(number for number, _ in places) + 1
            width = next((width for width in range(least, len(bits) // count + 1) if len(bits) % width == 0), None)
            if width is None:
                continue
            last = len(bits) // width - 1
            up = counts_up(text, name)
            for at, bit in enumerate(bits):
                number = at // width
                added[f"{name}[{last - number if up else number}][{at % width}]"] = bit
    lanes = {}
    for name in nets:
        if lane := LANE.fullmatch(name):
            lanes.setdefault((lane[1], int(lane[3])), []).append((int(lane[2]), name))
    for (name, number), parts in lanes.items():
        low = 0
        for _, part in sorted(parts):
            for bit in nets[part]["bits"]:
                added[f"{name}[{number}][{low}]"] = bit
                low += 1
    for name, bit in added.items():
        nets.setdefault(name, {"bits": [bit]})


def to_gates(read, top, out, timeout, verify="", memory=""):
    steps = f"{read}; hierarchy -check -top {top}; proc; flatten -noscopeinfo; {memory}memory_collect; memory_map; " \
            f"{verify}techmap -map {ROOT}/tools/pmux.v; simplemap; techmap; simplemap; dffunmap; opt_clean; write_json {out}"
    run(["yosys", "-q", "-p", steps], timeout)
    try:
        return json.loads(out.read_text())["modules"][top]
    except json.JSONDecodeError as error:
        # Yosys does not report it when it cannot write everything.
        raise Mismatch(f"{out} is incomplete, perhaps as its disk is full") from error


def arrays_of(tree, path=()):
    """Yields the name and the type of each array in the syntax tree of slang, as `logic[3:0]$[0:1]`."""
    for member in tree.get("members", []):
        kind, name = member["kind"], member.get("name", "")
        if kind == "Instance":
            yield from arrays_of(member["body"], (*path, name))
        elif kind == "GenerateBlock":
            yield from arrays_of(member, (*path, name) if name else path)
        elif kind == "GenerateBlockArray":
            for block in member.get("members", []):
                if block["kind"] == "GenerateBlock":
                    index = int(block["constructIndex"]) if "constructIndex" in block else 0
                    value = next((one["value"] for one in block.get("members", [])
                                  if one["kind"] == "Parameter" and one.get("isLocal")), index)
                    yield from arrays_of(block, (*path, f"{name}[{value}]"))
        elif kind in ("Variable", "Net") and "$[" in str(member.get("type")):
            yield ".".join((*path, name)), member["type"]


def name_elements(module, design, includes, top, folder):
    """Names the elements of arrays that the judge has as one word. The first one is its highest part."""
    tree = folder / "tree.json"
    run(["slang", "-q", "--single-unit", "--disable-instance-caching", "-I", includes, "--top", top, "--ast-json", tree, design], 600)
    (body,) = [one["body"] for one in json.loads(tree.read_text())["design"]["members"]
               if one["kind"] == "Instance"]
    for name, shape in arrays_of(body):
        net = module["netnames"].get(name)
        if net is None:
            continue
        element, dimensions = shape.rsplit("$", 1)
        bounds = [tuple(map(int, pair)) for pair in re.findall(r"\[(-?\d+):(-?\d+)\]", dimensions)]
        indices = list(itertools.product(*(range(a, b + 1) if a <= b else range(a, b - 1, -1)
                                           for a, b in bounds)))
        width = len(net["bits"]) // len(indices)
        plain = re.fullmatch(r"(?:logic|reg|bit)(?: signed)?\[(-?\d+):(-?\d+)\]", element)
        left, right = map(int, plain.groups()) if plain else (width - 1, 0)
        for place, index in enumerate(reversed(indices)):
            module["netnames"][name + "".join(f"[{at}]" for at in index)] = {
                "bits": net["bits"][place * width:(place + 1) * width],
                "offset": min(left, right), "upto": int(left < right)}


def promises_hold(gold, aig):
    """Whether at most one arm of each parallel case matches."""
    holds = 1
    for name, net in gold.module["netnames"].items():
        if name.endswith(".broken_promise"):
            value, unknown = gold.value(net["bits"][0])
            holds = aig.both(holds, aig.both(value, unknown ^ 1) ^ 1)
    return holds


def block_rams(netlist):
    """The block RAMs in a netlist. Tells the model of a DP16KD how many of its words matter."""
    if netlist.suffix != ".json":
        return []
    design = json.loads(netlist.read_text())
    (module,) = design["modules"].values()
    found = []
    for name, cell in module["cells"].items():
        if cell["type"] not in ("SB_RAM40_4K", "DP16KD"):
            continue
        notes, parameters = cell["attributes"], cell["parameters"]
        common = name, notes["memory"], int(notes["memory_bit"]), int(notes["memory_width"]), \
            notes.get("read_address")
        if cell["type"] == "SB_RAM40_4K":
            found.append(Ice40Ram(*common, int(parameters["READ_MODE"], 2)))
        else:
            pins = [int(pin) for pin in notes["memory_pins"].split()]
            found.append(Ecp5Ram(*common, int(parameters["DATA_WIDTH_B"], 2), pins))
            parameters["WORDS"] = f"{found[-1].check(cell):032b}"
    if any(isinstance(ram, Ecp5Ram) for ram in found):
        netlist.write_text(json.dumps(design))
    return found


def lut_rams(netlist):
    """Name, memory, first element, lowest bit and width of each LUT memory in a netlist."""
    if netlist.suffix != ".json":
        return []
    (module,) = json.loads(netlist.read_text())["modules"].values()
    return [(name, notes["memory"], *(int(notes[f"memory_{what}"]) for what in ("first", "bit", "width")))
            for name, cell in module["cells"].items() if cell["type"] == "TRELLIS_DPR16X4"
            for notes in [cell["attributes"]]]


def prove(design, includes, top, netlist, target, folder, promised, options):
    timeout = options.timeout
    liberty = target if isinstance(target, pathlib.Path) else None
    library = f"read_liberty -ignore_miss_func {liberty}; " if liberty else ""
    clock_gates, declared = clock_gates_of(liberty) if liberty else {}, folder / "clock_gates.v"
    if clock_gates:
        # Yosys leaves them out, as it does not know what they do. They stay as cells, and `Design` takes care of them.
        declared.write_text("".join(f"module {name}(input {clock}, {enable}, output {output}); endmodule\n"
                                    for name, (clock, enable, output) in clock_gates.items()))
        library += f"read_verilog -lib {declared}; "
    if target in FPGAS:
        library = FPGAS[target] + "; "
    reader = "read_verilog" if netlist.suffix == ".v" else "read_json"
    if netlist.suffix == ".v":
        # Icarus Verilog must accept the netlist too, with the cells as Yosys understands them.
        models = folder / "models.v"
        run(["yosys", "-q", "-p", f"{library}write_verilog {models}"], timeout)
        run(["iverilog", "-g2005", "-t", "null", "-s", top, netlist, models,
             *([declared] if clock_gates else [])], timeout)
    rams = block_rams(netlist), lut_rams(netlist)
    processes, renamed = folder / "source.il", folder / "source.v"
    files = files_of(design)
    vhdl, text = any(map(is_vhdl, files)), "".join(path.read_text(errors="replace") for path in files)
    renamed.write_text(re.sub(r"\bfull_case\b", FULL_CASE, text))
    if vhdl and not all(map(is_vhdl, files)):
        source = read_mixed(files, top, folder)
    elif vhdl:
        source = f"ghdl --std=08 {design} -e {top}"
    elif design.suffix == ".sv":
        source = f"read_slang --single-unit --ignore-assertions -I {includes} --top {top} {design}"
    else:
        source = f"read_verilog -I {includes} {renamed}"
    run(["yosys", *(["-m", "ghdl"] if vhdl else []), "-q", "-p", f"{source}; hierarchy -check -top {top}; "
         f"write_rtlil {readable_names()} {processes}"], timeout)
    if not vhdl:
        processes.write_text(unknown_without_match(processes.read_text()))
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        source = pool.submit(to_gates, f"read_rtlil {processes}", top, folder / "gold.json",
                             timeout)
        mapped = pool.submit(to_gates, f"{library}{reader} {netlist}", top,
                             folder / "gate.json", timeout, "check -assert; ",
                             # Joins the write ports that the model of a block RAM has for each bit.
                             "memory_share; ")
        source, mapped = source.result(), mapped.result()
    if vhdl:
        memories = [f"{ram.memory}[0][{ram.low + ram.width - 1}]" for ram in rams[0]]
        memories += [f"{memory}[0][{low + width - 1}]" for _, memory, _, low, width in rams[1]]
        add_vhdl_names(source, mapped, memories, text)
    if design.suffix == ".sv":
        name_elements(source, design, includes, top, folder)
    free = set()
    may_collide = not ANY_ON_COLLISION.search(text)
    while True:
        equal, wrong, detail = compare(source, mapped, folder, promised, free, not liberty,
                                       (*rams, may_collide), clock_gates, options)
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


def compare(source, mapped, folder, promised, free, keeps_start, rams, clock_gates, options):
    """Returns whether the designs are equal, what differs, and a text about it."""
    aig = Aig()
    gold, gate = Design(source, aig), Design(mapped, aig, clock_gates)
    pairs, registers = pair_up(gold, gate, aig, free, keeps_start,
                               Memories(gold, gate, rams[0], rams[1], aig, rams[2]))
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
    # The newer `&cec` is much faster for large memories. Only `cec` tells which outputs differ.
    # It is also faster for some large cores, so it joins if the other one takes long.
    commands = [["yosys-abc", "-c", f"{command} -T {options.timeout} {aig_files[0]} {aig_files[1]}"]
                for command in ("&cec", "cec")]
    answer = first_proof(commands, options.timeout + 10)
    detail = f"{len(pairs)} points, {registers} register bits"
    if skipped:
        detail += f"; {len(skipped)} more NOT proven, only equal for {PATTERNS} random values"
    if EQUAL in answer:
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
    first = re.search(r"^(?://|--) top: (\w+)", path.read_text(errors="replace"), re.M)
    return first.group(1) if first else path.stem


def note_of(design, name):
    """What a comment in a design says about its test, or None."""
    found = re.search(rf"^(?://|--) {name}: (.*)$", design.read_text(errors="replace"), re.M)
    return found and found[1]


def targets_of(design, options):
    """What to map a design to. Designs with a comment about FPGAs test only these."""
    if only := note_of(design, "targets"):
        return [fpga for fpga in only.split() if options.fpga]
    missing = (note_of(design, "not for") or "").split()
    fpgas = [fpga for fpga in options.fpga if fpga not in missing]
    return [*options.lut, *fpgas, *(path.resolve() for path in options.liberty)]


def check(job):
    design, target, promised, options = job
    if skip := note_of(design, "only simulated"):
        options = argparse.Namespace(**{**vars(options), "skip": skip})
    liberty = target if isinstance(target, pathlib.Path) else None
    fpga = target in FPGAS
    label = f"{design.name if is_vhdl(design) else design.stem} {liberty.stem if liberty else target if fpga else f'lut{target}'}"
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
        if liberty and options.for_layout:
            wanted.append("--for-layout")
        if liberty and options.clock_gates:
            wanted.append(f"--clock-gates={options.clock_gates}")
        try:
            run([options.ferrite, "synth", "-q", "-I", includes, *files_of(design), "--top", top, "-o", netlist, *wanted],
                options.timeout)
            if options.sabotage:
                sabotage(netlist, clock_gates_of(liberty) if liberty else {})
            equal, detail = prove(design, includes, top, netlist, target, folder, promised,
                                  options)
        except Mismatch as problem:
            # A check that cannot run has not found the change either.
            equal, detail = None, str(problem)
        except subprocess.TimeoutExpired:
            equal, detail = None, f"no answer after {options.timeout} s"
    return label, equal is (not options.sabotage), detail, time.time() - start


DESIGNS = "designs/*.v", "designs_sv/*.sv", "designs_vhdl/*.vhd", "designs_mixed/mixed_top_*"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("designs", nargs="*", type=pathlib.Path)
    parser.add_argument("--ferrite", default=ROOT / "target/release/ferrite")
    parser.add_argument("--lut", type=int, nargs="*", default=[3, 4, 5, 6])
    parser.add_argument("--fpga", nargs="*", default=["ice40", "ecp5"], choices=list(FPGAS))
    parser.add_argument("--liberty", type=pathlib.Path, nargs="*",
                        default=[ROOT / "tests/liberty/tiny.lib"])
    parser.add_argument("--dont-use", nargs="*", default=[])
    parser.add_argument("--for-layout", action="store_true", help="netlists for placement and routing")
    parser.add_argument("--clock-gates", type=int, metavar="N", help="a gate for each N flip-flops with one enable")
    parser.add_argument("--skip", metavar="REGEX", help="points that are too hard to prove")
    parser.add_argument("--sabotage", action="store_true")
    parser.add_argument("--timeout", type=int, default=50)
    parser.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    options = parser.parse_args()
    designs = options.designs or [design for pattern in DESIGNS for design in sorted((ROOT / "tests").glob(pattern))]
    jobs = [(design.resolve(), target, promised, options) for design in designs
            for target in targets_of(design, options) for promised in (False, True)
            if not promised or PROMISE.search(design.read_text(errors="replace"))]
    skipped = [] if has_ghdl() else [job for job in jobs if any(map(is_vhdl, files_of(job[0])))]
    for design, target, *_ in skipped:
        print(f"{'SKIPPED':8} {design.name} {getattr(target, 'stem', target)}: Yosys has no GHDL plugin to read it")
    jobs = [job for job in jobs if job not in skipped]
    failures = 0
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        for label, good, detail, seconds in pool.map(check, jobs):
            failures += not good
            print(f"{'ok' if good else 'FAILED':8} {label:32} {seconds:5.1f} s  {detail}", flush=True)
    wanted = "changes found" if options.sabotage else "proven equal"
    print(f"{len(jobs) - failures} of {len(jobs)} {wanted}" +
          (f", {len(skipped)} in VHDL SKIPPED and not proven" if skipped else ""))
    return failures > 0 or not jobs


if __name__ == "__main__":
    sys.exit(main())
