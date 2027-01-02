-- Slices at places that a signal tells, ranges in both directions, and aggregates.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity slices is
  port (
    index    : in unsigned(1 downto 0);
    word     : in std_logic_vector(15 downto 0);
    up       : in std_logic_vector(0 to 7);
    nibble   : out std_logic_vector(3 downto 0);
    pair     : out std_logic_vector(0 to 1);
    replaced : out std_logic_vector(15 downto 0);
    reversed : out std_logic_vector(7 downto 0);
    mixed    : out std_logic_vector(7 downto 0);
    first    : out std_logic_vector(0 to 3);
    joined   : out std_logic_vector(5 downto 0)
  );
end entity;

architecture rtl of slices is
  function reverse(value : std_logic_vector) return std_logic_vector is
    alias source    : std_logic_vector(0 to value'length - 1) is value;
    variable result : std_logic_vector(value'length - 1 downto 0);
  begin
    for i in source'range loop
      result(i) := source(i);
    end loop;
    return result;
  end function;
  signal place : natural range 0 to 3;
begin
  place    <= to_integer(index);
  nibble   <= word(4 * place + 3 downto 4 * place);
  pair     <= up(2 * place to 2 * (place + 1) - 1);
  reversed <= reverse(up);
  first    <= (word(0), word(1), others => word(2));
  mixed    <= (7 downto 4 => word(0), 3 => word(1), 1 | 0 => word(2), others => '0');
  joined   <= word(9 downto 7) & up(2 to 4);

  process (all)
  begin
    replaced <= word;
    replaced(4 * place + 3 downto 4 * place) <= up(4 to 7);
  end process;
end architecture;
