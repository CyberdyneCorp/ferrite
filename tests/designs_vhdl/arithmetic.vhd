-- Calculations of numeric_std with different lengths and signs.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity arithmetic is
  port (
    a, b       : in unsigned(5 downto 0);
    s, t       : in signed(5 downto 0);
    n          : in unsigned(2 downto 0);
    bit_in     : in std_logic;
    sum, diff  : out unsigned(5 downto 0);
    wide       : out unsigned(8 downto 0);
    product    : out unsigned(8 downto 0);
    scaled     : out signed(11 downto 0);
    ssum, neg  : out signed(5 downto 0);
    size       : out signed(5 downto 0);
    shorter    : out signed(3 downto 0);
    longer     : out signed(8 downto 0);
    left       : out unsigned(5 downto 0);
    right      : out signed(5 downto 0);
    turn, back : out unsigned(5 downto 0);
    quotient   : out unsigned(5 downto 0);
    rest       : out unsigned(2 downto 0);
    lt, ge     : out std_logic;
    slt, sle   : out boolean;
    eq, ne     : out std_logic
  );
end entity;

architecture rtl of arithmetic is
begin
  sum      <= a + b;
  diff     <= a - 7;
  wide     <= resize(a, 9) + b + n;
  product  <= a * n;
  scaled   <= s * 5;
  ssum     <= s + t;
  neg      <= -s;
  size     <= abs s;
  shorter  <= resize(s, 4);
  longer   <= resize(s, longer'length) - t;
  left     <= shift_left(a, to_integer(n));
  right    <= shift_right(s, to_integer(n));
  turn     <= rotate_left(a, to_integer(n));
  back     <= a ror 2;
  quotient <= a / 5;
  rest     <= a mod to_unsigned(6, 3);
  lt       <= '1' when a < b else '0';
  ge       <= a ?>= 17;
  slt      <= s < t;
  sle      <= s <= -3;
  eq       <= (a ?= b) and bit_in;
  ne       <= '1' when s /= t else '0';
end architecture;
