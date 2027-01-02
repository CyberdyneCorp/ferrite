-- top: hierarchy
-- Entities and components in generate statements and blocks, with all kinds of maps.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity stage is
  generic (WIDTH : positive; VALUE : std_logic_vector; INVERT : boolean := false);
  port (
    clk  : in std_logic;
    d    : in std_logic_vector(WIDTH - 1 downto 0);
    mask : in std_logic_vector(WIDTH - 1 downto 0) := (others => '1');
    q    : out std_logic_vector(WIDTH - 1 downto 0);
    any  : out std_logic
  );
end entity;

architecture rtl of stage is
  signal stored : std_logic_vector(WIDTH - 1 downto 0) := VALUE;
begin
  stored <= d and mask when rising_edge(clk);
  direct : if INVERT generate
    q <= not stored;
  else generate
    q <= stored;
  end generate;
  any <= or stored;
end architecture;

library ieee;
use ieee.std_logic_1164.all;

entity gate is
  port (a, b : in std_logic; y : out std_logic);
end entity;

architecture both of gate is
begin
  y <= a and b;
end architecture;

architecture either of gate is
begin
  y <= a or b;
end architecture;

library ieee;
use ieee.std_logic_1164.all;

entity hierarchy is
  port (
    clk        : in std_logic;
    a, b       : in std_logic_vector(3 downto 0);
    x, y, z    : out std_logic_vector(3 downto 0);
    chain      : out std_logic_vector(3 downto 0);
    flags      : out std_logic_vector(3 downto 0);
    pair       : out std_logic_vector(1 downto 0)
  );
end entity;

architecture rtl of hierarchy is
  component stage is
    generic (WIDTH : positive; VALUE : std_logic_vector; INVERT : boolean := true);
    port (
      clk  : in std_logic;
      d    : in std_logic_vector(WIDTH - 1 downto 0);
      mask : in std_logic_vector(WIDTH - 1 downto 0) := (others => '1');
      q    : out std_logic_vector(WIDTH - 1 downto 0);
      any  : out std_logic
    );
  end component;
  type chain_t is array (0 to 3) of std_logic_vector(3 downto 0);
  signal links : chain_t;
  constant KIND : integer := 2;
begin
  named : entity work.stage(rtl)
    generic map (WIDTH => 4, VALUE => "0110")
    port map (clk => clk, d => a, mask => b, q => x, any => flags(0));

  placed : component stage
    generic map (4, "0000")
    port map (clk, a xor b, open, y, flags(1));

  parts : stage
    generic map (WIDTH => 4, VALUE => x"9", INVERT => false)
    port map (
      clk           => clk,
      d(3 downto 2) => b(1 downto 0),
      d(1 downto 0) => b(3 downto 2),
      q(0)          => z(3),
      q(3 downto 1) => z(2 downto 0),
      any           => open
    );

  links(0) <= a;
  steps : for i in 1 to 3 generate
    signal inner : std_logic_vector(3 downto 0);
  begin
    even : if i mod 2 = 0 generate
      inner <= links(i - 1) when rising_edge(clk);
    elsif i = 3 generate
      signal more : std_logic_vector(3 downto 0);
    begin
      more  <= links(i - 1) when falling_edge(clk);
      inner <= more;
    else generate
      step : entity work.stage generic map (4, "0001") port map (clk => clk, d => links(0), q => inner, any => open);
    end generate;
    links(i) <= inner;
  end generate;
  chain <= links(3);

  all_ones : entity work.gate(both) port map (a(0), b(0), flags(2));
  any_ones : entity work.gate(either) port map (a => a(0), b => b(0), y => flags(3));

  choice : case KIND generate
    when 0 to 1 =>
      pair <= "00";
    when 2 =>
      signal held : std_logic_vector(1 downto 0);
    begin
      held <= a(1 downto 0) when rising_edge(clk);
      pair <= held;
    when others =>
      pair <= "11";
  end generate;
end architecture;
