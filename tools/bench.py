#!/usr/bin/env python3
"""Compares Ferrite with Yosys and ABC: time, memory, cells, area and depth.

The tools run in turns on one processor core, and the fastest run of each counts, so that other load
on the machine favors neither. Both use one core at a time anyway, and processors with fast and slow
cores would give random results. Yosys reads the results of both tools
and measures them in the same way, so neither tool is trusted with its own numbers. OpenSTA measures the
longest path through the cells of a library, if sta.py finds it.
"""

import argparse
import os
import pathlib
import platform
import re
import subprocess
import tempfile
import time

import sta

ROOT = pathlib.Path(__file__).resolve().parent.parent


def measure(command):
    """Time in seconds, and the most memory in MB. That of ABC, which Yosys starts, is not in it."""
    start = time.perf_counter()
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, status, usage = os.wait4(process.pid, 0)
    seconds = time.perf_counter() - start
    process.returncode = os.waitstatus_to_exitcode(status)
    if process.returncode:
        raise SystemExit(f"failed: {' '.join(map(str, command))}")
    return seconds, usage.ru_maxrss / 1024


def quality(netlist, liberty, top):
    library = f"read_liberty -lib {liberty}; " if liberty else ""
    reader = "read_verilog" if netlist.suffix == ".v" else "read_json"
    area = f"-liberty {liberty}" if liberty else ""
    command = f"{library}{reader} {netlist}; hierarchy -auto-top; stat {area}; "
    # Yosys only knows the paths through its own cells.
    command += "" if liberty else "ltp -noff"
    text = subprocess.run(["yosys", "-p", command], capture_output=True, text=True, check=True).stdout
    # Versions of Yosys of 2025 and later write the numbers first.
    cells = re.search(r"Number of cells: +(\d+)|^ +(\d+)(?: +[\d.E+]+)? cells$", text, re.M)
    found = {"cells": int(cells.group(1) or cells.group(2))}
    luts = re.search(r"\$lut +(\d+)|(\d+) +\$lut", text)
    found["luts"] = int(luts.group(1) or luts.group(2)) if luts else None
    area = re.search(r"Chip area for .*: +([\d.]+)", text)
    found["area"] = float(area.group(1)) if area else None
    depth = re.search(r"Longest topological path in .* \(length=(\d+)\)", text)
    found["depth"] = int(depth.group(1)) if depth else None
    found["period"] = None
    if liberty and sta.program():
        period = sta.period(netlist, top, liberty)
        found["period"] = period and f"{period:.2f} ns"
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("design", type=pathlib.Path)
    parser.add_argument("--top", required=True)
    parser.add_argument("--lut", type=int, default=4)
    parser.add_argument("--liberty", type=pathlib.Path)
    parser.add_argument("--dont-use", nargs="*", default=[])
    parser.add_argument("--driver", default="sky130_fd_sc_hd__inv_2", help="cell that drives the inputs in ABC")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--core", type=int, default=0)
    options = parser.parse_args()
    os.sched_setaffinity(0, {options.core})
    design, liberty = options.design.resolve(), options.liberty and options.liberty.resolve()
    with tempfile.TemporaryDirectory() as folder:
        suffix = "v" if liberty else "json"
        ours, theirs = (pathlib.Path(folder) / f"{name}.{suffix}" for name in ("ours", "theirs"))
        target = ["--liberty", liberty] if liberty else ["--lut", str(options.lut)]
        for pattern in options.dont_use:
            target += ["--dont-use", pattern]
        ferrite = [ROOT / "target/release/ferrite", "synth", "-q", design, "--top", options.top,
                   "-o", ours, "-I", design.parent, *target]
        reader = f"read_slang --top {options.top} -I {design.parent}" if design.suffix == ".sv" else "read_verilog"
        if liberty:
            unused = " ".join(f"-dont_use {pattern}" for pattern in options.dont_use)
            # With a driving cell and a load, ABC also adds buffers and chooses strengths.
            constraints = pathlib.Path(folder) / "abc.constr"
            constraints.write_text(f"set_driving_cell {options.driver}\nset_load {sta.LOAD * 1000}\n")
            script = (f"{reader} {design}; synth -flatten -top {options.top}; "
                      f"dfflibmap -liberty {liberty} {unused}; abc -liberty {liberty} {unused} -constr {constraints}; "
                      f"opt_clean; write_verilog -noattr {theirs}")
        else:
            script = (f"{reader} {design}; synth -flatten -top {options.top} "
                      f"-lut {options.lut}; write_json {theirs}")
        commands = {"Ferrite": ferrite, "Yosys": ["yosys", "-q", "-p", script]}
        runs = [{name: measure(command) for name, command in commands.items()}
                for _ in range(options.runs)]
        netlists = {"Ferrite": ours, "Yosys": theirs}
        rows = {name: (min(run[name] for run in runs), quality(netlists[name], liberty, options.top))
                for name in commands}
    version = subprocess.run(["yosys", "-V"], capture_output=True, text=True).stdout.split("(")[0]
    model = re.search(r"model name\s*: (.*)", pathlib.Path("/proc/cpuinfo").read_text())
    print(f"{design.name}, {liberty.stem if liberty else f'LUT{options.lut}'}; {version.strip()}; "
          f"{model.group(1) if model else platform.machine()}")
    print("| Tool | Time | Memory | Cells | LUTs | Area | Depth | Longest path |\n|---|---|---|---|---|---|---|---|")
    for name, ((seconds, memory), found) in rows.items():
        cells = [found["cells"], found["luts"], found["area"], found["depth"],
                 found["period"]]
        text = " | ".join("" if value is None else str(value) for value in cells)
        print(f"| {name} | {seconds:.3f} s | {memory:.0f} MB | {text} |")
    print(f"Ferrite is {rows['Yosys'][0][0] / rows['Ferrite'][0][0]:.0f} times as fast.")


if __name__ == "__main__":
    main()
