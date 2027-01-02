-- State machines with enumerations, one process and two processes.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity machine is
  port (
    clk, rst       : in std_logic;
    start, stop, x : in std_logic;
    busy, done     : out std_logic;
    code           : out std_logic_vector(1 downto 0);
    lamp           : out std_logic_vector(2 downto 0)
  );
end entity;

architecture rtl of machine is
  type state_t is (Idle, Load, Run, Pause, Finish);
  type light_t is (Red, Green, Yellow);
  signal state, following : state_t;
  signal light            : light_t := Green;
begin
  process (clk, rst)
  begin
    if rst = '1' then
      state <= Idle;
    elsif rising_edge(clk) then
      state <= following;
    end if;
  end process;

  process (all)
  begin
    following <= state;
    busy      <= '1';
    done      <= '0';
    case state is
      when Idle =>
        busy <= '0';
        if start = '1' then
          following <= Load;
        end if;
      when Load =>
        following <= Run;
      when Run | Pause =>
        if stop = '1' then
          following <= Finish;
        elsif x = '1' then
          following <= Pause;
        else
          following <= Run;
        end if;
      when Finish =>
        done      <= '1';
        following <= Idle;
    end case;
  end process;

  with state select code <=
    "00" when Idle,
    "01" when Load to Run,
    "10" when Pause,
    "11" when others;

  process (clk)
  begin
    if rising_edge(clk) then
      case light is
        when Red    => light <= Green;
        when Green  => if x = '1' then light <= Yellow; end if;
        when Yellow => light <= Red;
      end case;
    end if;
  end process;

  lamp <= "100" when light = Red else
          "010" when light = Yellow else
          "001";
end architecture;
