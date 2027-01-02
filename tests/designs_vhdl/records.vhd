-- top: records
-- Arrays of records, records in functions, and arrays with enumerations as indices.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package points is
  type point_t is record
    x, y : unsigned(3 downto 0);
    tag  : std_logic_vector(0 to 2);
  end record;
  type points_t is array (natural range <>) of point_t;
  type speed_t is (Off, Slow, Fast);
  type speeds_t is array (speed_t) of unsigned(3 downto 0);
  constant SPEEDS : speeds_t := (Off => "0000", Slow => "0011", Fast => "1111");
  constant ORIGIN : point_t  := (x => "0001", y => "1000", tag => "101");
  function add(a, b : point_t) return point_t;
  function total(list : points_t) return unsigned;
end package;

package body points is
  function add(a, b : point_t) return point_t is
    variable result : point_t := a;
  begin
    result.x      := result.x + b.x;
    result.y      := result.y + b.y;
    result.tag(1) := b.tag(2);
    return result;
  end function;

  function total(list : points_t) return unsigned is
    variable result : unsigned(5 downto 0) := (others => '0');
  begin
    for i in list'range loop
      result := result + list(i).x;
    end loop;
    return result;
  end function;
end package body;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.points.all;

entity records is
  port (
    clk     : in std_logic;
    i, j, m : in unsigned(1 downto 0);
    a, b    : in unsigned(3 downto 0);
    speed   : out unsigned(3 downto 0);
    x, y    : out unsigned(3 downto 0);
    tag     : out std_logic_vector(0 to 2);
    sum     : out unsigned(5 downto 0)
  );
end entity;

architecture rtl of records is
  signal list : points_t(0 to 3);
  signal both : point_t;
  signal mode : speed_t;
begin
  mode  <= Slow when m = 1 else Fast when m = 2 else Off;
  speed <= SPEEDS(mode);

  process (clk)
  begin
    if rising_edge(clk) then
      list(to_integer(i)).x             <= a;
      list(to_integer(i)).y(3 downto 2) <= b(1 downto 0);
      list(2).tag                       <= "110";
      if a = b then
        list <= (others => ORIGIN);
      end if;
    end if;
  end process;

  both <= add(list(0), list(to_integer(j)));
  x    <= both.x;
  y    <= both.y;
  tag  <= both.tag;
  sum  <= total(list) + total(list(1 to 2));
end architecture;
