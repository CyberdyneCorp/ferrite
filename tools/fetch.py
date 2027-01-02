#!/usr/bin/env python3
"""Downloads the designs and libraries that tests use but the repository does not store."""

import concurrent.futures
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

# The core of biRISC-V without its caches. It is large, so only its own recipe
# asks for it.
BIRISCV = ("https://raw.githubusercontent.com/ultraembedded/biriscv/"
           "6af9c4be5a0807d368eaad5e49af52322e31d073/src/core/")
BIRISCV_FILES = """biriscv_defs biriscv_alu biriscv_csr biriscv_csr_regfile biriscv_decode
    biriscv_decoder biriscv_divider biriscv_exec biriscv_fetch biriscv_frontend biriscv_issue
    biriscv_lsu biriscv_mmu biriscv_multiplier biriscv_npc biriscv_pipe_ctrl biriscv_regfile
    biriscv_xilinx_2r1w riscv_core""".split()
BIRISCV_SUM = "c7f05edb1718d83fbc5e18d33e38a5abd328676b82815c83585a940240ffab2e"

# Ibex, in SystemVerilog. Headers and packages come first. Only its own recipe asks for it.
IBEX = "https://raw.githubusercontent.com/lowRISC/ibex/8dab66b514ab57f9705cfbaaf70d272fa27c58cc/"
IBEX_FOLDERS = {
    "vendor/lowrisc_ip/dv/sv/dv_utils/": "dv_fcov_macros.svh",
    "vendor/lowrisc_ip/ip/prim/rtl/": """prim_assert.sv prim_assert_dummy_macros.svh
        prim_assert_sec_cm.svh prim_flop_macros.sv prim_mubi_pkg.sv prim_secded_pkg.sv
        prim_cipher_pkg.sv prim_count_pkg.sv prim_util_pkg.sv prim_lfsr.sv
        prim_secded_inv_28_22_dec.sv prim_secded_inv_28_22_enc.sv prim_secded_inv_39_32_dec.sv
        prim_secded_inv_39_32_enc.sv prim_secded_inv_64_57_dec.sv prim_secded_inv_64_57_enc.sv""",
    "vendor/lowrisc_ip/ip/prim_generic/rtl/": """prim_ram_1p_pkg.sv prim_buf.sv prim_flop.sv
        prim_clock_gating.sv""",
    "rtl/": """ibex_pkg.sv ibex_cheriot_pkg.sv ibex_alu.sv ibex_branch_predict.sv ibex_cheriot_ex.sv
        ibex_compressed_decoder.sv ibex_controller.sv ibex_core.sv ibex_counter.sv
        ibex_cs_registers.sv ibex_csr.sv ibex_decoder.sv ibex_dummy_instr.sv ibex_ex_block.sv
        ibex_fetch_fifo.sv ibex_icache.sv ibex_id_stage.sv ibex_if_stage.sv ibex_load_store_unit.sv
        ibex_multdiv_fast.sv ibex_multdiv_slow.sv ibex_pmp.sv ibex_prefetch_buffer.sv
        ibex_wb_stage.sv ibex_register_file_ff.sv ibex_top.sv""",
}
# What the complete processor has in addition to its core.
IBEX_AROUND = "prim_clock_gating.sv", "ibex_register_file_ff.sv", "ibex_top.sv"
IBEX_SUM = "5a0f4186a6ab3b60ab7679af2407fefcfdadff3dd0f3266af81571316eef2bf3"


def download(urls, wanted):
    """The contents of files, one after the other, if their checksum is right."""
    data = b"".join(map(read, urls))
    check(data, wanted, urls[0])
    return data


def read(url):
    with urllib.request.urlopen(url, timeout=60) as answer:
        return answer.read()


def check(data, wanted, name):
    found = hashlib.sha256(data).hexdigest()
    if found != wanted:
        sys.exit(f"{name}: the checksum is {found}, not {wanted}")


def fetch_biriscv(folder):
    """Writes the core as one file. Its definitions come first, so nothing includes them."""
    path = folder / "riscv_core.v"
    if not path.exists():
        data = download([f"{BIRISCV}{name}.v" for name in BIRISCV_FILES], BIRISCV_SUM)
        lines = data.splitlines(keepends=True)
        path.write_bytes(b"".join(line for line in lines if not line.lstrip().startswith(b"`include")))
        print("fetched riscv_core.v")


def fetch_ibex(folder):
    """Writes the files as they are, and some that include them: `ibex.sv` for the core and `ibex_complete.sv`
    for the processor with its registers and clock gate. In those that end in `_slow_multiplier.sv`, the
    multiplier is small enough for a complete proof."""
    folder /= "ibex"
    if (folder / "ibex_complete_slow_multiplier.sv").exists():
        return
    files = {name: f"{IBEX}{place}{name}" for place, names in IBEX_FOLDERS.items()
             for name in names.split()}
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        texts = dict(zip(files, pool.map(read, files.values())))
    check(b"".join(texts.values()), IBEX_SUM, IBEX)
    folder.mkdir(exist_ok=True)
    for name, text in texts.items():
        (folder / name).write_bytes(text)
    sources = [name for name in files if not name.endswith(("macros.sv", "assert.sv", ".svh"))]
    sources.sort(key=lambda name: not name.endswith("_pkg.sv"))
    includes = {name: f'`include "{name}"\n' for name in sources}
    core = {name: text for name, text in includes.items() if name not in IBEX_AROUND}
    # `read_slang` refuses the initial value of this signal, which nothing reads.
    unused = "logic unused_scramble_inputs"
    around = texts["ibex_top.sv"].decode().replace(f"{unused} =", f"{unused}; assign {unused[6:]} =", 1)
    write_ibex(folder / "ibex", "ibex_core", core, texts["ibex_core.sv"].decode())
    write_ibex(folder / "ibex_complete", "ibex_top", {**includes, "ibex_top.sv": around}, around)
    print("fetched ibex")


def write_ibex(path, top, parts, text):
    """Writes the parts of a design to one file, and to another with the slow multiplier in the top module."""
    start = f"// top: {top}\n`define SYNTHESIS\n"
    slow = {**parts, f"{top}.sv": text.replace("= RV32MFast", "= RV32MSlow", 1)}
    path.with_name(f"{path.name}.sv").write_text(start + "".join(parts.values()))
    path.with_name(f"{path.name}_slow_multiplier.sv").write_text(start + "".join(slow.values()))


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
    if "ibex" in sys.argv[1:]:
        fetch_ibex(folder)


if __name__ == "__main__":
    main()
