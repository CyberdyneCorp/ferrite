"""Tests of the parts of equiv.py that do not need Yosys."""

import json
import pathlib
import subprocess
import tempfile
import time
import unittest

from equiv import EQUAL, Aig, Design, Mismatch, add_vhdl_names, clock_gates_of, counts_up, first_proof, \
    note_of, sabotage, top_of, without_parameters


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


class VhdlNames(unittest.TestCase):
    TEXT = """
      type up_t is array (0 to 3) of word_t;
      type down_t is array (natural range <>) of word_t;
      signal a, rise : up_t;
      signal fall : down_t(3 downto 0);
    """

    def named(self, name, bits, used):
        source = {"netnames": {name: {"bits": bits}}}
        mapped = {"netnames": {one: {"bits": [at]} for at, one in enumerate(used)}}
        add_vhdl_names(source, mapped, [], self.TEXT)
        return {one: net["bits"][0] for one, net in source["netnames"].items() if one != name}

    def test_directions_come_from_the_signal_or_its_type(self):
        for name, up in (("rise", True), ("u.a", True), ("fall", False), ("other", False)):
            self.assertEqual(counts_up(self.TEXT, name), up, name)

    def test_the_leftmost_element_has_the_highest_bits(self):
        bits = list(range(10, 18))
        self.assertEqual(self.named("rise", bits, ["rise[0][1]"])["rise[0][1]"], 17)
        self.assertEqual(self.named("fall", bits, ["fall[0][1]"])["fall[0][1]"], 11)

    def test_vectors_keep_their_names(self):
        self.assertEqual(self.named("v", [5, 6], ["v[0]", "v[1]"]), {})

    def test_parts_of_a_memory_are_joined(self):
        source = {"netnames": {"m:2[3]": {"bits": [7, 8]}, "m:1[3]": {"bits": [4, 5]}}}
        add_vhdl_names(source, {"netnames": {}}, [], self.TEXT)
        self.assertEqual([source["netnames"][f"m[3][{at}]"]["bits"] for at in range(4)], [[4], [5], [7], [8]])

    def test_comments_of_both_languages_count(self):
        with tempfile.TemporaryDirectory() as folder:
            for mark in ("//", "--"):
                path = pathlib.Path(folder) / "design"
                path.write_text(f"{mark} top: cpu\n{mark} targets: ecp5\n")
                self.assertEqual((top_of(path), note_of(path, "targets")), ("cpu", "ecp5"))


class MixedLanguages(unittest.TestCase):
    def test_instances_lose_their_parameters(self):
        text = "child #(.A(f(1)), .B(2)) x(a); child y(b); other #(3) z(c); child#(4) w(d);"
        self.assertEqual(without_parameters(text, "child"),
                         "child  x(a); child y(b); other #(3) z(c); child w(d);")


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
