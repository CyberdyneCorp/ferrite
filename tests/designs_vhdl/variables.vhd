-- Variables, in processes with and without a clock.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity variables is
  port (
    clk, rst : in std_logic;
    d        : in unsigned(4 downto 0);
    average  : out unsigned(4 downto 0);
    peak     : out unsigned(4 downto 0);
    toggles  : out std_logic;
    sorted   : out std_logic_vector(14 downto 0);
    a, b, c  : in std_logic_vector(4 downto 0)
  );
end entity;

architecture rtl of variables is
begin
  filter : process (clk)
    variable sum    : unsigned(6 downto 0) := (others => '0');
    variable last   : unsigned(4 downto 0);
    variable change : boolean;
    type history_t is array (0 to 3) of unsigned(4 downto 0);
    variable history : history_t := (others => "00000");
  begin
    if rising_edge(clk) then
      change := d /= last;
      last   := d;
      sum    := sum + d - history(3);
      for i in 3 downto 1 loop
        history(i) := history(i - 1);
      end loop;
      history(0) := d;
      if rst = '1' then
        sum     := (others => '0');
        history := (others => (others => '0'));
      end if;
      average <= sum(6 downto 2);
      toggles <= '1' when change else '0';
    end if;
  end process;

  highest : process (clk, rst)
    variable found : unsigned(4 downto 0);
  begin
    if rst = '1' then
      found := (others => '0');
      peak  <= (others => '0');
    elsif rising_edge(clk) then
      if d > found then
        found := d;
      end if;
      peak <= found;
    end if;
  end process;

  sort : process (all)
    variable x, y, z, t : std_logic_vector(4 downto 0);
  begin
    x := a;
    y := b;
    z := c;
    if x > y then
      t := x;
      x := y;
      y := t;
    end if;
    if y > z then
      t := y;
      y := z;
      z := t;
    end if;
    if x > y then
      t := x;
      x := y;
      y := t;
    end if;
    sorted <= x & y & z;
  end process;
end architecture;
