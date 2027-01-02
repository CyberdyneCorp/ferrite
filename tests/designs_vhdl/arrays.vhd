-- Arrays that are no memories: shift registers and arrays with a reset.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity arrays is
  port (
    clk, rst   : in std_logic;
    index      : in unsigned(1 downto 0);
    d          : in std_logic_vector(4 downto 0);
    up, down   : out std_logic_vector(4 downto 0);
    one, other : out std_logic_vector(4 downto 0);
    swapped    : out std_logic_vector(0 to 4);
    delayed    : out std_logic
  );
end entity;

architecture rtl of arrays is
  subtype word_t is std_logic_vector(4 downto 0);
  type up_t is array (0 to 3) of word_t;
  type down_t is array (3 downto 0) of word_t;
  signal rising     : up_t;
  signal falling    : down_t;
  signal file_up    : up_t;
  signal file_down  : down_t;
  signal line       : std_logic_vector(0 to 6);
begin
  process (clk)
  begin
    if rising_edge(clk) then
      rising  <= d & rising(0 to 2);
      falling <= falling(2 downto 0) & d;
      line    <= d(0) & line(0 to 5);
      if rst = '1' then
        file_up   <= (others => (others => '0'));
        file_down <= (2 => "10101", others => (1 => '1', others => '0'));
      else
        file_up(to_integer(index))   <= d;
        file_down(to_integer(index)) <= d;
      end if;
    end if;
  end process;

  up      <= rising(3);
  down    <= falling(3);
  one     <= file_up(to_integer(index));
  other   <= file_down(1) xor file_down(to_integer(index));
  delayed <= line(line'right);
  turn : for i in d'range generate
    swapped(i) <= d(i);
  end generate;
end architecture;
