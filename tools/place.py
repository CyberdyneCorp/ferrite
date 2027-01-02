#!/usr/bin/env python3
"""Places and routes designs on an iCE40 HX8K or UP5K with nextpnr, as synthesized by Ferrite and by Yosys.

The result of nextpnr depends on a random start, so the median of several starts counts.
"""

import argparse
import concurrent.futures
import json
import pathlib
import statistics
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
# For each FPGA, what Ferrite, Yosys and nextpnr call it.
DEVICES = {
    "hx8k": ("ice40", "", ["--hx8k", "--package", "ct256"]),
    "up5k": ("ice40up", "-device u -dsp", ["--up5k", "--package", "sg48"]),
}


def run(command):
    done = subprocess.run(command, capture_output=True, text=True)
    if done.returncode:
        raise SystemExit(f"failed: {' '.join(map(str, command))}\n{done.stderr[-2000:]}")


def place(netlist, device, seed):
    """Logic cells, block RAMs and multipliers in use, and the highest clock frequency in MHz."""
    report = netlist.with_suffix(f".{seed}.report")
    run(["nextpnr-ice40", *DEVICES[device][2], "--pcf-allow-unconstrained", "--json", netlist, "--seed", str(seed), "--freq", "100",
         "--timing-allow-fail", "--report", report, "--asc", netlist.with_suffix(f".{seed}.asc")])
    found = json.loads(report.read_text())
    clocks = [clock["achieved"] for clock in found["fmax"].values()]
    used = found["utilization"]
    cells = [used.get(kind, {"used": 0})["used"] for kind in ("ICESTORM_LC", "ICESTORM_RAM", "ICESTORM_DSP")]
    return *cells, min(clocks, default=0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("designs", nargs="+", type=pathlib.Path)
    parser.add_argument("--top", required=True)
    parser.add_argument("--device", choices=DEVICES, default="hx8k")
    parser.add_argument("--define", default=[], action="append", help="a macro to define")
    parser.add_argument("--seeds", type=int, default=5)
    parser.add_argument("--jobs", type=int, default=4)
    options = parser.parse_args()
    sources = " ".join(str(path) for path in options.designs)
    fpga, flags, _ = DEVICES[options.device]
    defines = [f"-D{name}" for name in options.define]
    yosys = f"read_verilog {' '.join(defines)} {sources}; synth_ice40 -flatten {flags} -top {options.top}"
    with tempfile.TemporaryDirectory() as folder, \
            concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        folder = pathlib.Path(folder)
        netlists = {name: folder / f"{name}.json" for name in ("ferrite", "yosys", "without_carry")}
        run([ROOT / "target/release/ferrite", "synth", "-q", *options.designs, "--top", options.top,
             *defines, "--fpga", fpga, "-o", netlists["ferrite"]])
        run(["yosys", "-q", "-p", f"{yosys} -json {netlists['yosys']}"])
        run(["yosys", "-q", "-p", f"{yosys} -nocarry -json {netlists['without_carry']}"])
        jobs = {name: [pool.submit(place, netlist, options.device, seed + 1) for seed in range(options.seeds)]
                for name, netlist in netlists.items()}
        print("| Netlist | Logic cells | Block RAMs | Multipliers | Clock, median | Slowest | Fastest |\n"
              "| --- | --- | --- | --- | --- | --- | --- |")
        for name, results in jobs.items():
            cells, rams, multipliers, clocks = zip(*(job.result() for job in results))
            print(f"| {name.replace('_', ' ')} | {statistics.median(cells):.0f} | {rams[0]} | {multipliers[0]} "
                  f"| {statistics.median(clocks):.1f} MHz | {min(clocks):.1f} | {max(clocks):.1f} |")


if __name__ == "__main__":
    main()
