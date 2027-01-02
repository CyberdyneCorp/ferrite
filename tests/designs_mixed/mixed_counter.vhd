-- An entity that is used from Verilog, with a package, a record and generics.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package mixed_types is
  type state_t is (idle, up, down);
  type flags_t is record
    state : state_t;
    full  : std_logic;
  end record;
end package;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.mixed_types.all;

entity mixed_counter is
  generic (width : positive := 4; start : std_logic_vector(3 downto 0) := "0001"; wrap : boolean := false);
  port (clk, rst_n : in std_logic;
        step : in signed(2 downto 0);
        count : out std_logic_vector(width - 1 downto 0);
        full : out std_logic);
end entity;

architecture rtl of mixed_counter is
  signal value : signed(width - 1 downto 0);
  signal flags : flags_t;
begin
  process (clk, rst_n)
  begin
    if rst_n = '0' then
      value <= resize(signed('0' & start), width);
      flags <= (state => idle, full => '0');
    elsif rising_edge(clk) then
      if step > 0 then flags.state <= up;
      elsif step < 0 then flags.state <= down;
      else flags.state <= idle; end if;
      flags.full <= '0';
      if wrap or value < 2 ** (width - 2) or step < 0 then
        value <= value + step;
      else
        flags.full <= '1';
      end if;
    end if;
  end process;
  count <= std_logic_vector(value);
  full <= '1' when flags.full = '1' and flags.state = up else '0';
end architecture;
