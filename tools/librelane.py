#!/usr/bin/env python3
"""Takes a netlist of Ferrite through LibreLane to a finished sky130 layout, and compares it with that from Yosys.

LibreLane runs in its container, which Docker fetches first. It optimizes for the typical corner and
only until the period is met, so a short one shows more about the netlists. With the design kit this takes about 10 GB in
Docker and below target/. Each layout of PicoRV32 takes about ten minutes, so neither `just ci` nor CI runs this.
"""

import argparse
import json
import os
import pathlib
import shutil
import subprocess
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
IMAGE = "ghcr.io/librelane/librelane:3.1.1"
LIBERTY = ROOT / "target/external/sky130_fd_sc_hd__tt_025C_1v80.lib"
# LibreLane's own synthesis, and the checks that read its report.
SYNTHESIS = ("Yosys.Synthesis", "Checker.YosysUnmappedCells", "Checker.YosysSynthChecks")
# What counts, with the names that LibreLane gives it.
METRICS = {
    "Cell area, um2": "design__instance__area__stdcell",
    "Wires, um": "route__wirelength",
    "Setup slack in the typical corner, ns": "timing__setup__ws__corner:nom_tt_025C_1v80",
    "The same between registers, ns": "timing__setup_r2r__ws__corner:nom_tt_025C_1v80",
    "Setup slack in the slowest corner, ns": "timing__setup__ws",
    "Hold slack, ns": "timing__hold__ws",
    "Power, mW": "power__total",
    "Routing errors": "route__drc_errors",
    "Design rule errors, Magic": "magic__drc_error__count",
    "Design rule errors, KLayout": "klayout__drc_error__count",
    "Layout against netlist": "design__lvs_error__count",
}


def run(folder, kit, tag, options, extra):
    """The metrics of a finished layout, and the minutes that it took."""
    user = f"{os.getuid()}:{os.getgid()}"
    command = ["docker", "run", "--rm", "--user", user, "-e", "HOME=/tmp", "-v", f"{folder}:/work",
               "-v", f"{kit}:/pdk", "-w", "/work", IMAGE, "librelane", "--pdk-root", "/pdk",
               "--run-tag", tag, "--overwrite", "-j", str(options.jobs), "--condensed", *extra, "config.json"]
    start = time.monotonic()
    with open(folder / f"{tag}.log", "w") as log:
        status = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT).returncode
    found = folder / "runs" / tag / "final/metrics.json"
    if not found.exists():
        raise SystemExit(f"{tag}: LibreLane failed, see {folder}/{tag}.log")
    if status:
        # It finishes the layout first, for example if that misses the clock in the slowest corner.
        print(f"{tag}: finished with errors, see {folder}/{tag}.log")
    return json.loads(found.read_text()), (time.monotonic() - start) / 60


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("design", type=pathlib.Path)
    parser.add_argument("--top", required=True)
    parser.add_argument("--clock", default="clk")
    parser.add_argument("--period", type=float, default=20, help="in ns")
    parser.add_argument("--utilization", type=int, default=45, help="part of the core area with cells, in percent")
    parser.add_argument("--clock-gates", type=int, metavar="N", help="for Ferrite: a gate for each N flip-flops with one "
                        "enable; LibreLane's own synthesis has none")
    parser.add_argument("--jobs", type=int, default=8)
    parser.add_argument("--ferrite", type=pathlib.Path, default=ROOT / "target/release/ferrite")
    parser.add_argument("--only", choices=["ferrite", "yosys"])
    options = parser.parse_args()
    folder, kit = ROOT / "target/librelane" / options.top, ROOT / "target/pdk"
    for path in (folder, kit):
        path.mkdir(parents=True, exist_ok=True)
    shutil.copy(options.design, folder / "source.v")
    config = {"DESIGN_NAME": options.top, "VERILOG_FILES": "dir::source.v", "CLOCK_PORT": options.clock,
              "CLOCK_PERIOD": options.period, "FP_CORE_UTIL": options.utilization}
    (folder / "config.json").write_text(json.dumps(config, indent=2))
    extra = {"ferrite": ["-e", "nl=/work/ferrite.v"], "yosys": []}
    for step in SYNTHESIS:
        extra["ferrite"] += ["-S", step]
    results = {}
    for tag in [options.only] if options.only else extra:
        if tag == "ferrite":
            subprocess.run([options.ferrite, "synth", "-q", folder / "source.v", "--top", options.top,
                            "--liberty", LIBERTY, "--dont-use", "*lpflow*", "--for-layout", "-o",
                            folder / "ferrite.v",
                            *([f"--clock-gates={options.clock_gates}"] if options.clock_gates else [])], check=True)
        results[tag] = run(folder, kit, tag, options, extra[tag])
    print("| " + " | ".join(["", *results]) + " |\n" + "|---" * (len(results) + 1) + "|")
    for name, key in METRICS.items():
        scale = 1000 if key.startswith("power") else 1
        values = [metrics.get(key) for metrics, _ in results.values()]
        shown = ["-" if value is None else f"{value * scale:.2f}".rstrip("0").rstrip(".") for value in values]
        print("| " + " | ".join([name, *shown]) + " |")
    print("| " + " | ".join(["Minutes", *(f"{minutes:.0f}" for _, minutes in results.values())]) + " |")


if __name__ == "__main__":
    main()
