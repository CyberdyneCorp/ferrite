#!/usr/bin/env python3
"""Downloads the designs and libraries that tests use but the repository does not store."""

import hashlib
import pathlib
import sys
import urllib.request

FILES = {
    "picorv32.v": (
        "https://raw.githubusercontent.com/YosysHQ/picorv32/"
        "ef203c2b0a3fb793280f5114941416c425c5b461/picorv32.v",
        "0836050971b3c6cdd28ac3b1e5719a67fb645161912bef1e472e63995ceb0622",
    ),
    "sky130_fd_sc_hd__tt_025C_1v80.lib": (
        "https://raw.githubusercontent.com/The-OpenROAD-Project/OpenROAD-flow-scripts/"
        "81d3e8f335dfeac866a6e60726a3b3be13dd0e12/flow/platforms/sky130hd/lib/"
        "sky130_fd_sc_hd__tt_025C_1v80.lib",
        "ec0e1067a35c8bf20b11e58d1e8ac53326067e4dac84a125cc1b917a3518d0d9",
    ),
}

# The core of biRISC-V without its caches, which need block RAM. It is large, so only its own recipe
# asks for it.
BIRISCV = ("https://raw.githubusercontent.com/ultraembedded/biriscv/"
           "6af9c4be5a0807d368eaad5e49af52322e31d073/src/core/")
BIRISCV_FILES = """biriscv_defs biriscv_alu biriscv_csr biriscv_csr_regfile biriscv_decode
    biriscv_decoder biriscv_divider biriscv_exec biriscv_fetch biriscv_frontend biriscv_issue
    biriscv_lsu biriscv_mmu biriscv_multiplier biriscv_npc biriscv_pipe_ctrl biriscv_regfile
    biriscv_xilinx_2r1w riscv_core""".split()
BIRISCV_SUM = "c7f05edb1718d83fbc5e18d33e38a5abd328676b82815c83585a940240ffab2e"


def download(urls, wanted):
    """The contents of files, one after the other, if their checksum is right."""
    data = b""
    for url in urls:
        with urllib.request.urlopen(url, timeout=60) as answer:
            data += answer.read()
    found = hashlib.sha256(data).hexdigest()
    if found != wanted:
        sys.exit(f"{urls[0]}: the checksum is {found}, not {wanted}")
    return data


def fetch_biriscv(folder):
    """Writes the core as one file. Its definitions come first, so nothing includes them."""
    path = folder / "riscv_core.v"
    if not path.exists():
        data = download([f"{BIRISCV}{name}.v" for name in BIRISCV_FILES], BIRISCV_SUM)
        lines = data.splitlines(keepends=True)
        path.write_bytes(b"".join(line for line in lines if not line.lstrip().startswith(b"`include")))
        print("fetched riscv_core.v")


def main():
    folder = pathlib.Path(__file__).resolve().parent.parent / "target/external"
    folder.mkdir(parents=True, exist_ok=True)
    for name, (url, wanted) in FILES.items():
        path = folder / name
        if path.exists() and hashlib.sha256(path.read_bytes()).hexdigest() == wanted:
            continue
        path.write_bytes(download([url], wanted))
        print(f"fetched {name}")
    if "biriscv" in sys.argv[1:]:
        fetch_biriscv(folder)


if __name__ == "__main__":
    main()
