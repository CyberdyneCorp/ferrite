-- VHDL above Verilog, in a loop of `generate`, with other connections for each copy.
-- with: mixed_fifo.v
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity mixed_top_vhdl is
  port (clk, rst : in std_logic;
        push, pop : in std_logic_vector(1 downto 0);
        data : in std_logic_vector(5 downto 0);
        sum : out unsigned(5 downto 0);
        levels : out std_logic_vector(0 to 5));
end entity;

architecture rtl of mixed_top_vhdl is
  component mixed_fifo is
    generic (WIDTH : integer := 8; LOG : natural := 2; MASK : std_logic_vector(5 downto 0) := "000000");
    port (clk, rst, push : in std_logic;
          pop : in std_logic := '0';
          data : in std_logic_vector(width - 1 downto 0);
          front : out std_logic_vector(width - 1 downto 0);
          level : out std_logic_vector(log downto 0));
  end component;
  type fronts_t is array (0 to 1) of std_logic_vector(5 downto 0);
  signal fronts : fronts_t;
  signal inputs : fronts_t;
begin
  inputs(0) <= data;
  inputs(1) <= fronts(0);
  fifos : for i in 0 to 1 generate
    fifo : mixed_fifo
      generic map (WIDTH => 6, MASK => "010010")
      port map (clk => clk, rst => rst, push => push(i), pop => pop(i), data => inputs(i),
                front => fronts(i), level => levels(3 * i to 3 * i + 2));
  end generate;
  process (clk)
  begin
    if rising_edge(clk) then
      sum <= unsigned(fronts(0)) + unsigned(fronts(1));
    end if;
  end process;
end architecture;
