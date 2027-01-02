-- top: Names
-- Names in any case, extended identifiers, aliases, attributes and odd ranges.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

ENTITY Names IS
  PORT (
    Clk        : IN STD_LOGIC;
    DATA       : IN Std_Logic_Vector(0 TO 7);
    \Strange_One\ : IN std_ulogic;
    Result     : OUT std_logic_vector(11 DOWNTO 4);
    top_half   : OUT std_logic_vector(3 DOWNTO 0);
    sign       : OUT std_logic;
    total      : OUT bit_vector(1 TO 2);
    Code       : OUT integer RANGE 0 TO 255
  );
END ENTITY Names;

ARCHITECTURE Rtl OF names IS
  TYPE kind_t IS (Plain, 'x', \Mixed Case\);
  SIGNAL Store : std_logic_vector(5 TO 12);
  ALIAS upper  : std_logic_vector(3 DOWNTO 0) IS store(5 TO 8);
  ALIAS msb IS store(store'left);
  SIGNAL kind  : kind_t := 'x';
  CONSTANT hex : bit_vector := X"5" & b"01_10";
BEGIN
  PROCESS (CLK)
  BEGIN
    IF Rising_Edge(cLK) THEN
      STORE <= data;
      IF \Strange_One\ = '1' THEN
        kind <= \Mixed Case\;
      ELSIF kind = \Mixed Case\ THEN
        kind <= plain;
      ELSE
        KIND <= 'x';
      END IF;
    END IF;
  END PROCESS;
  result   <= store;
  top_half <= upper;
  sign     <= msb XOR store(store'high) XOR data(data'low);
  total(1) <= '1' WHEN kind = 'x' ELSE '0';
  total(2) <= to_bit(\Strange_One\) AND hex(hex'left + 1);
  code     <= 16#1F# + kind_t'pos(kind) + data'length WHEN kind /= plain ELSE 2e1;
END ARCHITECTURE;
