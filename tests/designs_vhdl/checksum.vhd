-- A checksum and a pseudo random number, with generics of several types.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity checksum is
  generic (
    BITS   : positive                     := 5;
    START  : std_logic_vector(7 downto 0) := x"5A";
    MODE   : string                       := "swap";
    CHECKS : boolean                      := BITS > 4
  );
  port (
    clk, rst : in std_logic;
    d        : in std_logic_vector(7 downto 0);
    crc, q   : out std_logic_vector(7 downto 0);
    random   : out std_logic_vector(0 to 4);
    count    : out natural range 0 to 2 ** BITS - 1;
    even     : out std_logic;
    partly   : out std_logic_vector(7 downto 0)
  );
end entity;

architecture rtl of checksum is
  function following(crc, d : std_logic_vector(7 downto 0)) return std_logic_vector is
    variable result : std_logic_vector(7 downto 0) := crc;
    variable high   : std_logic;
  begin
    for i in 7 downto 0 loop
      high   := result(7) xor d(i);
      result := result(6 downto 0) & '0';
      if high then
        result := result xor x"07";
      end if;
    end loop;
    return result;
  end function;
  signal shift  : std_logic_vector(0 to 4)          := "00001";
  signal state  : std_logic_vector(7 downto 0)      := START;
  signal number : natural range 0 to 2 ** BITS - 1 := 0;
begin
  main : process (clk)
    variable swapped : std_logic_vector(7 downto 0);
  begin
    if rising_edge(clk) then
      state  <= following(state, d);
      shift  <= (shift(4) xor shift(2)) & shift(0 to 3);
      number <= (number + 1) mod 2 ** BITS;
      swapped             := d;
      swapped(3 downto 0) := swapped(7 downto 4);
      if MODE = "swap" then
        q <= swapped;
      else
        q <= d;
      end if;
      if rst then
        state <= START;
        shift <= (4 => '1', others => '0');
      end if;
    end if;
  end process;

  check : if CHECKS generate
    even <= xnor d;
  else generate
    even <= '0';
  end generate;

  crc    <= state;
  random <= shift;
  count  <= number;
  partly <= (7 downto 4 => '1') & d(3 downto 0) when d(0) else
            (others => 'X') when d(1) else
            (d'range => '0');
end architecture;
