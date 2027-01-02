library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package queue_types is
  type op_t is (op_add, op_sub, op_shift, op_max);
  type item_t is record
    op   : op_t;
    a, b : signed(7 downto 0);
  end record;
  constant item_zero : item_t := (op => op_add, others => (others => '0'));
  type items_t is array (natural range <>) of item_t;
  function run(i : item_t) return signed;
  function log2(n : positive) return natural;
end package;

package body queue_types is
  function log2(n : positive) return natural is
    variable r : natural := 0;
  begin
    while 2 ** r < n loop r := r + 1; end loop;
    return r;
  end function;
  function run(i : item_t) return signed is
    variable r : signed(8 downto 0);
  begin
    case i.op is
      when op_add => r := resize(i.a, 9) + i.b;
      when op_sub => r := resize(i.a, 9) - i.b;
      when op_shift => r := shift_right(resize(i.a, 9), to_integer(unsigned(i.b(2 downto 0))));
      when op_max => if i.a > i.b then return resize(i.a, 9); end if; r := resize(i.b, 9);
    end case;
    return r;
  end function;
end package body;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.queue_types.all;

entity queue is
  generic (depth : positive := 4);
  port (clk, rst_n, push, pop : in std_logic;
        op : in std_logic_vector(1 downto 0);
        a, b : in std_logic_vector(7 downto 0);
        full, empty, odd : out std_logic;
        level : out integer range 0 to depth;
        y : out std_logic_vector(8 downto 0));
end entity;

architecture rtl of queue is
  signal store : items_t(0 to depth - 1);
  signal rd, wr : unsigned(log2(depth) - 1 downto 0);
  signal count : integer range 0 to depth;
  signal parity : std_logic_vector(0 to 8);
  alias top : std_logic is a(a'left);
begin
  fifo : process (clk, rst_n)
  begin
    if rst_n = '0' then
      rd <= (others => '0'); wr <= (others => '0'); count <= 0;
      store <= (others => item_zero);
    elsif rising_edge(clk) then
      if push = '1' and count < depth then
        store(to_integer(wr)) <= (op => op_t'val(to_integer(unsigned(op))), a => signed(a), b => signed(b));
        wr <= wr + 1;
      end if;
      if pop = '1' and count > 0 then rd <= rd + 1; end if;
      if (push = '1' and count < depth) and not (pop = '1' and count > 0) then count <= count + 1;
      elsif (pop = '1' and count > 0) and not (push = '1' and count < depth) then count <= count - 1;
      end if;
    end if;
  end process;
  chain : for i in parity'range generate
    first : if i = 0 generate parity(i) <= top; end generate;
    rest : if i > 0 generate parity(i) <= parity(i - 1) xor y(i - 1); end generate;
  end generate;
  y <= std_logic_vector(run(store(to_integer(rd))));
  odd <= parity(8);
  full <= '1' when count = depth else '0';
  empty <= '1' when count = 0 else '0';
  level <= count;
end architecture;
