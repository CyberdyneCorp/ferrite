-- A counter with load, enable and a synchronous reset.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity counter is
  generic (WIDTH : positive := 8; STEP : natural := 3);
  port (
    clk, rst, en, load : in std_logic;
    d                  : in std_logic_vector(WIDTH - 1 downto 0);
    q                  : out std_logic_vector(WIDTH - 1 downto 0);
    zero               : out std_logic
  );
end entity counter;

architecture rtl of counter is
  signal count : unsigned(WIDTH - 1 downto 0) := to_unsigned(5, WIDTH);
begin
  process (clk)
  begin
    if rising_edge(clk) then
      if rst = '1' then
        count <= (others => '0');
      elsif load = '1' then
        count <= unsigned(d);
      elsif en = '1' then
        count <= count + STEP;
      end if;
    end if;
  end process;

  q    <= std_logic_vector(count);
  zero <= '1' when count = 0 else '0';
end architecture rtl;
