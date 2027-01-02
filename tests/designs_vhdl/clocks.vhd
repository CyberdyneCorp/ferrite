-- All ways to write a clock and a reset.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity clocks is
  port (
    clk, rst, rst_n, en : in std_logic;
    d                   : in std_logic_vector(3 downto 0);
    a, b, c, e, f, g, h, i : out std_logic_vector(3 downto 0)
  );
end entity;

architecture rtl of clocks is
  signal kept : std_logic_vector(3 downto 0);
begin
  high : process (clk, rst)
  begin
    if rst = '1' then
      a <= "1010";
    elsif rising_edge(clk) then
      if en then
        a <= d;
      end if;
    end if;
  end process;

  low : process (clk, rst_n)
  begin
    if not rst_n then
      b <= (0 => '1', others => '0');
    elsif falling_edge(clk) then
      b <= not d;
    end if;
  end process;

  old_style : process (clk)
  begin
    if clk'event and clk = '1' then
      c <= d;
    end if;
  end process;

  old_falling : process (clk)
  begin
    if clk = '0' and clk'event then
      e <= d;
    end if;
  end process;

  with_enable : process (clk)
  begin
    if rising_edge(clk) and en = '1' then
      f <= d;
    end if;
  end process;

  waiting : process
  begin
    wait until rising_edge(clk);
    if rst then
      g <= x"F";
    else
      g <= d xor g;
    end if;
  end process;

  -- The edge may also be inside of the `else`.
  inner : process (clk, rst)
  begin
    if rst = '1' then
      i <= "0011";
    else
      if rising_edge(clk) then
        i <= d;
      end if;
    end if;
  end process;

  -- `kept` has no value during the reset, so it keeps its own.
  partly : process (clk, rst)
  begin
    if rst = '1' then
      h <= "0000";
    elsif rising_edge(clk) then
      kept <= d;
      h    <= kept;
    end if;
  end process;
end architecture;
