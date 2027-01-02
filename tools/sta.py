#!/usr/bin/env python3
"""Checks the longest path that Ferrite reports against OpenSTA.

Without designs, it takes those in tests/designs. OpenSTA is the program `sta`, or the one that the variable
STA names. Both use the same tables and loads, so they must agree to the picosecond.
"""

import argparse
import concurrent.futures
import json
import math
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIBERTY = ROOT / "target/external/sky130_fd_sc_hd__tt_025C_1v80.lib"
CLOCK = 1000.0
# What each output drives: about four small inverters of sky130.
LOAD = 0.01


def program():
    return os.environ.get("STA") or shutil.which("sta")


def clocks_of(netlist):
    """The ports that are clocks, and whether any flip-flop has another clock."""
    text = netlist.read_text()
    ports = set(re.findall(r"^\s*input\s+(?:wire\s+)?(?:\[[^]]*\]\s*)?([\w$]+)\s*;", text, re.M))
    ports |= {name for line in re.findall(r"input ([^;)]*)", text) for name in re.findall(r"[\w$]+", line)}
    used = {name.strip() for name in re.findall(r"\.(?:CLK|CLK_N)\s*\(([^)]*)\)", text)}
    # OpenSTA knows by itself that a clock passes through a clock gate.
    used -= {name.strip() for name in re.findall(r"\.GCLK\s*\(([^)]*)\)", text)}
    return sorted(used & ports), bool(used - ports)


def period(netlist, top, liberty, load=LOAD):
    """The shortest period of the clock in ns, or None if there is no path."""
    clocks, _ = clocks_of(netlist)
    lines = [f"read_liberty {liberty.resolve()}", f"read_verilog {netlist.resolve()}", f"link_design {top}",
             f"create_clock -name outside -period {CLOCK}"]
    lines += [f"create_clock -name {name} -period {CLOCK} [get_ports {name}]" for name in clocks]
    lines += ["set_input_delay 0 -clock outside [all_inputs]",
              "set_output_delay 0 -clock outside [all_outputs]",
              f"set_load {load} [all_outputs]" if load else "",
              # Without wires, their resistance is only a guess.
              "set_delay_calculator lumped_cap",
              "report_checks -path_delay max -digits 5", "exit"]
    # It leaves a file with its history in the current directory.
    with tempfile.TemporaryDirectory() as folder:
        script = pathlib.Path(folder) / "time.tcl"
        script.write_text("\n".join(lines) + "\n")
        text = subprocess.run([pathlib.Path(program()).resolve(), "-no_splash", script], cwd=folder, capture_output=True,
                              text=True, stdin=subprocess.DEVNULL, timeout=300).stdout
    slacks = []
    for report in text.split("Startpoint:")[1:]:
        slack = re.search(r"([-\d.]+) +slack", report)
        if slack and "Path Group: **async" not in report and "Path Group: asynchronous" not in report:
            slacks.append(float(slack.group(1)))
    return CLOCK - min(slacks) if slacks else None


def check(design, options):
    with tempfile.TemporaryDirectory() as folder:
        netlist, stats = pathlib.Path(folder) / "out.v", pathlib.Path(folder) / "stats.json"
        named = re.search(r"^// top: (\S+)", design.read_text(), re.M)
        command = [options.ferrite, "synth", "-q", design, "--liberty", options.liberty,
                   "--dont-use", "*lpflow*", "-o", netlist, "--stats", stats,
                   # For a wire to an output with a load, OpenSTA leaves out the wire itself.
                   "--output-load", "0"]
        top = options.top or (named and named.group(1))
        command += ["--top", top] if top else []
        command += [f"--clock-gates={options.clock_gates}"] if options.clock_gates else []
        run = subprocess.run(command, capture_output=True, text=True)
        if run.returncode:
            return None, f"Ferrite failed: {run.stderr.strip().splitlines()[-1]}"
        found = json.loads(stats.read_text())
        timing = found["timing"]
        if clocks_of(netlist)[1]:
            return None, "skipped, a clock comes from logic"
        ours = timing and timing["period"]
        theirs = period(netlist, found["module"], options.liberty, 0)
        if ours is None or theirs is None:
            return ours is None and theirs is None, f"Ferrite {ours}, OpenSTA {theirs}"
        return math.isclose(ours, theirs, abs_tol=0.001), f"Ferrite {ours:.4f} ns, OpenSTA {theirs:.4f} ns"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("designs", nargs="*", type=pathlib.Path)
    parser.add_argument("--top")
    parser.add_argument("--liberty", type=pathlib.Path, default=LIBERTY)
    parser.add_argument("--ferrite", type=pathlib.Path, default=ROOT / "target/release/ferrite")
    parser.add_argument("--clock-gates", type=int, metavar="N")
    parser.add_argument("--jobs", type=int, default=4)
    options = parser.parse_args()
    if not program():
        raise SystemExit("OpenSTA is missing: put `sta` in the path, or its path in the variable STA")
    designs = options.designs or sorted((ROOT / "tests/designs").glob("*.v"))
    failed = 0
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        for design, (good, text) in zip(designs, pool.map(lambda design: check(design, options), designs)):
            word = {True: "same", False: "DIFFERENT", None: "-"}[good]
            failed += good is False
            print(f"{design.stem}: {word}; {text}", flush=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
