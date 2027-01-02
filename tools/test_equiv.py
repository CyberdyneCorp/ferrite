"""Tests of the parts of equiv.py that do not need Yosys."""

import json
import pathlib
import subprocess
import tempfile
import time
import unittest

from equiv import EQUAL, Aig, Design, Mismatch, clock_gates_of, first_proof, sabotage


def shell(script):
    return ["sh", "-c", script]


class FirstProof(unittest.TestCase):
    def test_a_command_without_answer_does_not_end_the_proof(self):
        proof = first_proof([shell("exec sleep 9"), shell(f"echo {EQUAL}")], 1, head_start=9)
        self.assertIn(EQUAL, proof)

    def test_the_second_command_joins_a_slow_one(self):
        start = time.monotonic()
        proof = first_proof([shell("exec sleep 9"), shell(f"echo {EQUAL}")], 9, head_start=0.1)
        self.assertIn(EQUAL, proof)
        self.assertLess(time.monotonic() - start, 5)

    def test_the_last_command_tells_what_differs(self):
        commands = [shell("echo undecided"), shell("echo Networks are NOT EQUIVALENT")]
        self.assertIn("NOT EQUIVALENT", first_proof(commands, 5))

    def test_a_failed_command_proves_nothing(self):
        commands = [shell(f"echo {EQUAL}; exit 1"), shell("exec sleep 9")]
        with self.assertRaises(subprocess.TimeoutExpired):
            first_proof(commands, 1)


class Sabotage(unittest.TestCase):
    def test_an_output_with_a_constant_from_a_cell_changes(self):
        for pin, changed in (("LO", "1"), ("HI", "0")):
            module = {"ports": {"y": {"direction": "output", "bits": [2]}},
                      "netnames": {"y": {"bits": [2]}},
                      "cells": {"t": {"type": "tie", "connections": {pin: [2]}}}}
            with tempfile.TemporaryDirectory() as folder:
                path = pathlib.Path(folder) / "netlist.json"
                path.write_text(json.dumps({"modules": {"top": module}}))
                sabotage(path)
                after = json.loads(path.read_text())["modules"]["top"]
            self.assertEqual(after["ports"]["y"]["bits"], [changed])


class ClockGates(unittest.TestCase):
    GATES = {"icg": ("CP", "E", "G")}

    def design(self, flop, extra=()):
        """A flip-flop behind a gate."""
        cells = {"g": {"type": "icg", "connections": {"CP": [2], "E": [3], "G": [4]}},
                 "f": {"type": flop, "connections": {"C": [4], "D": [5], "Q": [6]}}, **dict(extra)}
        ports = {name: {"direction": "input", "bits": [bit]} for name, bit in (("clk", 2), ("en", 3), ("d", 5))}
        nets = {"q": {"bits": [6]}, **{name: {"bits": port["bits"]} for name, port in ports.items()}}
        return Design({"cells": cells, "ports": ports, "netnames": nets}, Aig(), self.GATES)

    def test_a_register_keeps_its_value_without_the_enable(self):
        design = self.design("$_DFF_P_")
        ((_, pins),) = design.flops
        self.assertEqual(pins["C"], 2)
        for enable, data, state, after in ((0, 1, 0, 0), (0, 0, 1, 1), (1, 1, 0, 1), (1, 0, 1, 0)):
            design.bits.update({3: (enable, 0), 5: (data, 0), 6: (state, 0)})
            design.bits.pop(pins["D"], None)
            self.assertEqual(design.value(pins["D"]), (after, 0))

    def test_a_falling_edge_behind_a_gate_is_refused(self):
        with self.assertRaises(Mismatch):
            self.design("$_DFF_N_")

    def test_logic_behind_a_gate_is_unknown(self):
        reader = {"type": "$_NOT_", "connections": {"A": [4], "Y": [7]}}
        self.assertEqual(self.design("$_DFF_P_", [("n", reader)]).value(7)[1], 1)

    def test_the_pins_come_from_the_library(self):
        library = pathlib.Path(__file__).resolve().parent.parent / "tests/liberty/tiny.lib"
        self.assertEqual(clock_gates_of(library), {"ICG": ("CP", "E", "Q")})


if __name__ == "__main__":
    unittest.main()
