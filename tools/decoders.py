"""Prints Verilog with many signals that are almost never 1, which random patterns cannot tell apart.

They all become candidates for the constant 0, which is the worst case for the search for equal logic.
`shared` decodes one address, as register files do. `separate` gives each comparator its own input.
"""

import argparse
import random


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=["shared", "separate"])
    parser.add_argument("count", type=int)
    arguments = parser.parse_args()
    numbers = random.Random(1)
    last = arguments.count - 1
    width = 32 if arguments.kind == "shared" else 24 * arguments.count
    print(f"module decoders(input clk, input d, input [{width - 1}:0] a, output reg [{last}:0] q);")
    print("always @(posedge clk) begin")
    for at in range(arguments.count):
        if arguments.kind == "shared":
            print(f"  if (a == 32'd{numbers.getrandbits(32)}) q[{at}] <= d;")
        else:
            print(f"  q[{at}] <= a[{24 * at + 23}:{24 * at}] == 24'd{numbers.getrandbits(24)};")
    print("end\nendmodule")


if __name__ == "__main__":
    main()
