"""Tests of the parts of equiv.py that do not need Yosys."""

import json
import pathlib
import subprocess
import tempfile
import time
import unittest

from equiv import EQUAL, first_proof, sabotage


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


if __name__ == "__main__":
    unittest.main()
