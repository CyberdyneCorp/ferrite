-- Choices: if, case, case?, select and conditions of one bit.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity choices is
  port (
    s          : in std_logic_vector(2 downto 0);
    a, b, c    : in std_logic_vector(3 downto 0);
    en         : in std_logic;
    w, x, y, z : out std_logic_vector(3 downto 0);
    grant      : out std_logic_vector(2 downto 0);
    small      : out std_logic;
    any        : out std_logic
  );
end entity;

architecture rtl of choices is
  signal number : natural range 0 to 7;
begin
  number <= to_integer(unsigned(s));

  with s select w <=
    a       when "000" | "001",
    b       when "010",
    a and b when "111",
    c       when others;

  process (all)
  begin
    case number is
      when 0      => x <= a;
      when 1 to 3 => x <= b;
      when 4 | 6  => x <= c;
      when others => x <= a xor c;
    end case;
  end process;

  process (all)
  begin
    case? s is
      when "1--"  => grant <= "100";
      when "01-"  => grant <= "010";
      when "001"  => grant <= "001";
      when others => grant <= "000";
    end case?;
  end process;

  process (s, a, b, c, en)
  begin
    y <= a;
    if s(0) = '1' and en = '1' then
      y <= b;
    elsif s(1) then
      y(3 downto 2) <= c(1 downto 0);
    else
      null;
    end if;
    z <= b when en else a when s(2) = '1' else not c;
  end process;

  small <= '1' when number < 3 and en /= '0' else '0';
  any   <= (s(0) or s(1)) nor (en nand s(2));
end architecture;
