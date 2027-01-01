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


def main():
    folder = pathlib.Path(__file__).resolve().parent.parent / "target/external"
    folder.mkdir(parents=True, exist_ok=True)
    for name, (url, wanted) in FILES.items():
        path = folder / name
        if path.exists() and hashlib.sha256(path.read_bytes()).hexdigest() == wanted:
            continue
        with urllib.request.urlopen(url, timeout=60) as answer:
            data = answer.read()
        found = hashlib.sha256(data).hexdigest()
        if found != wanted:
            return f"{name}: the checksum is {found}, not {wanted}"
        path.write_bytes(data)
        print(f"fetched {name}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
