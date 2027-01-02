-- A FIFO with a serial transmitter behind it.
-- top: transmitter
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity fifo is
  generic (WIDTH : positive := 8; BITS : positive := 3);
  port (
    clk, rst    : in std_logic;
    write, read : in std_logic;
    d           : in std_logic_vector(WIDTH - 1 downto 0);
    q           : out std_logic_vector(WIDTH - 1 downto 0);
    empty, full : out std_logic
  );
end entity;

architecture rtl of fifo is
  type memory_t is array (0 to 2 ** BITS - 1) of std_logic_vector(WIDTH - 1 downto 0);
  signal memory     : memory_t;
  signal head, tail : unsigned(BITS downto 0);
begin
  process (clk)
  begin
    if rising_edge(clk) then
      if write and not full then
        memory(to_integer(head(BITS - 1 downto 0))) <= d;
        head <= head + 1;
      end if;
      if read and not empty then
        tail <= tail + 1;
      end if;
      if rst then
        head <= (others => '0');
        tail <= (others => '0');
      end if;
    end if;
  end process;

  q     <= memory(to_integer(tail(BITS - 1 downto 0)));
  empty <= head ?= tail;
  full  <= '1' when head - tail = 2 ** BITS else '0';
end architecture;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity transmitter is
  generic (CLOCKS : positive := 10);
  port (
    clk, rst : in std_logic;
    valid    : in std_logic;
    data     : in std_logic_vector(7 downto 0);
    ready    : out std_logic;
    tx       : out std_logic
  );
end entity;

architecture rtl of transmitter is
  type state_t is (Idle, Start, Bits, Stop);
  signal state             : state_t;
  signal timer             : natural range 0 to CLOCKS - 1;
  signal number            : natural range 0 to 7;
  signal word, shift       : std_logic_vector(7 downto 0);
  signal empty, full, take : std_logic;
begin
  queue : entity work.fifo
    port map (clk => clk, rst => rst, write => valid, read => take, d => data, q => word, empty => empty, full => full);

  ready <= not full;
  take  <= '1' when state = Idle and empty = '0' else '0';

  process (clk)
  begin
    if rising_edge(clk) then
      if rst = '1' then
        state <= Idle;
        timer <= 0;
        tx    <= '1';
      elsif state = Idle then
        tx <= '1';
        if take = '1' then
          shift <= word;
          state <= Start;
        end if;
      elsif timer /= CLOCKS - 1 then
        timer <= timer + 1;
      else
        timer <= 0;
        case state is
          when Start =>
            tx     <= '0';
            number <= 0;
            state  <= Bits;
          when Bits =>
            tx    <= shift(0);
            shift <= '1' & shift(7 downto 1);
            if number = 7 then
              state <= Stop;
            else
              number <= number + 1;
            end if;
          when others =>
            tx    <= '1';
            state <= Idle;
        end case;
      end if;
    end if;
  end process;
end architecture;
