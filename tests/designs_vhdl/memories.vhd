-- Memories that fit block RAM, one with bytes, and a table of constants.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity memories is
  port (
    clk, we    : in std_logic;
    lanes      : in std_logic_vector(1 downto 0);
    waddr      : in unsigned(5 downto 0);
    raddr      : in std_logic_vector(5 downto 0);
    d          : in std_logic_vector(7 downto 0);
    q, held, s : out std_logic_vector(7 downto 0);
    now        : out std_logic_vector(7 downto 0);
    square     : out unsigned(7 downto 0)
  );
end entity;

architecture rtl of memories is
  type ram_t is array (0 to 63) of std_logic_vector(7 downto 0);
  type down_t is array (natural range <>) of std_logic_vector(7 downto 0);
  type table_t is array (0 to 15) of unsigned(7 downto 0);
  function squares return table_t is
    variable result : table_t;
  begin
    for i in result'range loop
      result(i) := to_unsigned(i * i, 8);
    end loop;
    return result;
  end function;
  constant TABLE : table_t := squares;
  signal plain   : ram_t;
  signal filled  : down_t(63 downto 0) := (5 => x"A5", 9 => x"3C", others => x"00");
  signal bytes   : ram_t;
  signal few     : down_t(3 downto 0);
  signal address : integer range 0 to 63;
begin
  process (clk)
  begin
    if rising_edge(clk) then
      if we = '1' then
        plain(to_integer(waddr)) <= d;
      end if;
      q <= plain(to_integer(unsigned(raddr)));
    end if;
  end process;

  process (clk)
  begin
    if rising_edge(clk) then
      if we = '1' then
        filled(to_integer(waddr)) <= d;
      end if;
      address <= to_integer(unsigned(raddr));
    end if;
  end process;
  held <= filled(address);

  process (clk)
  begin
    if rising_edge(clk) then
      for lane in lanes'range loop
        if lanes(lane) = '1' then
          bytes(to_integer(waddr))(4 * lane + 3 downto 4 * lane) <= d(4 * lane + 3 downto 4 * lane);
        end if;
      end loop;
      s <= bytes(to_integer(unsigned(raddr)));
    end if;
  end process;

  process (clk)
  begin
    if rising_edge(clk) then
      if we = '1' then
        few(to_integer(waddr(1 downto 0))) <= d;
      end if;
    end if;
  end process;
  now    <= few(to_integer(unsigned(raddr(1 downto 0))));
  square <= TABLE(to_integer(waddr(3 downto 0)));
end architecture;
