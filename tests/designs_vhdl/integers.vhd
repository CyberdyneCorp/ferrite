-- Integers with ranges, also negative ones.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity integers is
  port (
    clk, rst : in std_logic;
    x        : in integer range -8 to 7;
    y        : in natural range 0 to 9;
    sum      : out integer range -8 to 16;
    product  : out integer range -72 to 63;
    left     : out integer range -7 to 7;
    rest     : out integer range 0 to 4;
    large    : out boolean;
    hours    : out natural range 0 to 23;
    level    : out integer range -4 to 3
  );
end entity;

architecture rtl of integers is
  subtype hour_t is natural range 0 to 23;
  signal hour   : hour_t := 12;
  signal amount : integer range -4 to 3;
begin
  sum     <= x + y;
  product <= x * y;
  left    <= x rem 8;
  rest    <= x mod 5;
  large   <= x > y - 2;
  hours   <= hour;
  level   <= amount;

  process (clk)
  begin
    if rising_edge(clk) then
      if hour = hour_t'high then
        hour <= 0;
      else
        hour <= hour + 1;
      end if;
      if rst = '1' then
        amount <= -1;
      elsif amount < 3 then
        amount <= amount + 1;
      end if;
    end if;
  end process;
end architecture;
