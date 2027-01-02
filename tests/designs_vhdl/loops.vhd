-- Loops that are left early, and searches.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity loops is
  port (
    d          : in std_logic_vector(7 downto 0);
    limit      : in unsigned(2 downto 0);
    first      : out natural range 0 to 8;
    ones       : out unsigned(3 downto 0);
    last       : out unsigned(2 downto 0);
    found      : out std_logic;
    gray, bin  : out std_logic_vector(7 downto 0);
    row        : out std_logic_vector(3 downto 0);
    leading    : out natural range 0 to 8
  );
end entity;

architecture rtl of loops is
  function leading_zeros(value : std_logic_vector) return natural is
    variable count : natural range 0 to value'length := 0;
  begin
    for i in value'range loop
      if value(i) = '1' then
        return count;
      end if;
      count := count + 1;
    end loop;
    return count;
  end function;
begin
  process (all)
  begin
    first <= 8;
    for i in 0 to 7 loop
      if d(i) = '1' then
        first <= i;
        exit;
      end if;
    end loop;
  end process;

  counting : process (all)
    variable count : unsigned(3 downto 0);
  begin
    count := (others => '0');
    for i in d'reverse_range loop
      next when d(i) = '0' or i > to_integer(limit);
      count := count + 1;
    end loop;
    ones <= count;
  end process;

  searching : process (d)
    variable at : integer range 0 to 7;
  begin
    at    := 0;
    found <= '0';
    for i in 7 downto 0 loop
      if d(i) = '1' then
        at    := i;
        found <= '1';
        exit;
      end if;
    end loop;
    last <= to_unsigned(at, 3);
  end process;

  gray <= d xor ('0' & d(7 downto 1));

  decode : process (all)
    variable value : std_logic_vector(7 downto 0);
  begin
    value := d;
    for i in value'high - 1 downto 0 loop
      value(i) := value(i + 1) xor d(i);
    end loop;
    bin <= value;
  end process;

  nested : process (all)
  begin
    row <= "0000";
    outer : for i in 0 to 3 loop
      for j in 0 to 1 loop
        next outer when d(2 * i + j) = '0';
        exit outer when i = to_integer(limit);
      end loop;
      row(i) <= '1';
    end loop;
  end process;

  leading <= leading_zeros(d);
end architecture;
