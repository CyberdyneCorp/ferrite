-- top: packages
-- Types, constants, functions and procedures of a package, and records.
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package tools is
  constant WIDTH : positive := 6;
  constant MASK  : std_logic_vector(WIDTH - 1 downto 0);
  subtype word_t is std_logic_vector(WIDTH - 1 downto 0);
  type operation_t is (Add, Subtract, Both);
  type request_t is record
    valid     : std_logic;
    operation : operation_t;
    data      : word_t;
  end record;
  type requests_t is array (0 to 1) of request_t;
  function log2(value : positive) return natural;
  function parity(value : std_logic_vector) return std_logic;
  function pick(a, b : word_t; first : boolean := true) return word_t;
  function pick(a, b : natural) return natural;
  procedure count(signal value : inout unsigned; enable : in std_logic; step : in natural := 1);
end package;

package body tools is
  constant MASK : std_logic_vector(WIDTH - 1 downto 0) := "110011";

  function log2(value : positive) return natural is
    variable rest   : natural := value;
    variable result : natural := 0;
  begin
    while rest > 1 loop
      rest   := rest / 2;
      result := result + 1;
    end loop;
    return result;
  end function;

  function parity(value : std_logic_vector) return std_logic is
  begin
    if value'length = 1 then
      return value(value'left);
    end if;
    return value(value'left) xor parity(value(value'left - 1 downto value'right));
  end function;

  function pick(a, b : word_t; first : boolean := true) return word_t is
  begin
    if first then
      return a;
    else
      return b and MASK;
    end if;
  end function;

  function pick(a, b : natural) return natural is
  begin
    return maximum(a, b);
  end function;

  procedure count(signal value : inout unsigned; enable : in std_logic; step : in natural := 1) is
  begin
    if enable /= '1' then
      return;
    end if;
    value <= value + step;
  end procedure;
end package body;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.tools.all;

entity packages is
  port (
    clk, valid  : in std_logic;
    a, b        : in std_logic_vector(5 downto 0);
    op          : in std_logic_vector(1 downto 0);
    result      : out word_t;
    odd         : out std_logic;
    selected    : out word_t;
    ticks       : out unsigned(log2(40) - 1 downto 0);
    larger      : out natural range 0 to 63
  );
end entity;

architecture rtl of packages is
  signal request  : request_t;
  signal requests : requests_t;
  signal number   : unsigned(log2(40) - 1 downto 0) := (others => '0');
  signal twos     : unsigned(3 downto 0)            := (others => '0');

  function decode(code : std_logic_vector(1 downto 0)) return operation_t is
  begin
    case code is
      when "00"   => return Add;
      when "01"   => return Subtract;
      when others => return Both;
    end case;
  end function;
begin
  request.valid     <= valid;
  request.operation <= decode(op);
  request.data      <= a;

  process (clk)
  begin
    if rising_edge(clk) then
      if request.valid = '1' then
        requests(0) <= request;
      end if;
      requests(1) <= (valid => requests(0).valid, operation => Add, data => requests(0).data xor b);
      count(number, valid);
      count(twos, a(0), 2);
    end if;
  end process;

  process (all)
    procedure apply(x, y : in word_t; z : out word_t) is
    begin
      case requests(0).operation is
        when Add      => z := std_logic_vector(unsigned(x) + unsigned(y));
        when Subtract => z := std_logic_vector(unsigned(x) - unsigned(y));
        when Both     => z := x or y;
      end case;
    end procedure;
    variable value : word_t;
  begin
    apply(requests(0).data, requests(1).data, value);
    result <= value;
  end process;

  odd      <= parity(a) xor requests(1).valid xor twos(3);
  selected <= pick(a, b) when valid = '1' else pick(a, b, first => false);
  larger   <= work.tools.pick(to_integer(unsigned(a)), to_integer(unsigned(b)));
  ticks    <= number;
end architecture;
