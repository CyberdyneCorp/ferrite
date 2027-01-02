//! What the front end refuses, and that it survives any input.

#![allow(clippy::panic, reason = "a failure is the result of the test")]

use ferrite_vhdl::{Options, compile};
use proptest::prelude::*;

const HEAD: &str = "library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all;\n";

/// The messages for a source, and whether there is a design.
fn problems(source: &str) -> (String, bool) {
    let files = vec![("test.vhd".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options::default());
    let messages = compiled.problems.list().iter().map(|one| one.render(&compiled.sources));
    (messages.collect(), compiled.module.is_some())
}

/// Compiles any text. Tests have small stacks, unlike the program.
fn survives(source: String) {
    let worker = std::thread::Builder::new().stack_size(64 << 20).spawn(move || problems(&source));
    let result = worker.map(std::thread::JoinHandle::join);
    assert!(matches!(result, Ok(Ok(_))), "crashed");
}

/// A design with the usual ports. Its declarations are in line 4, and its statements in line 6.
fn design(declarations: &str, statements: &str) -> String {
    format!(
        "{HEAD}entity t is port (clk, a, b : in std_logic; v, w : in std_logic_vector(3 downto 0); \
         n : in unsigned(3 downto 0); y : out std_logic; z : out std_logic_vector(3 downto 0)); end;\n\
         architecture rtl of t is\n{declarations}\nbegin\n{statements}\nend;"
    )
}

fn accepted(source: &str) -> String {
    let (messages, accepted) = problems(source);
    assert!(accepted, "{messages}\nin:\n{source}");
    messages
}

/// Checks that a source is refused with a message that has all `parts`.
fn refused(source: &str, parts: &[&str]) {
    let (messages, accepted) = problems(source);
    assert!(!accepted, "accepted: {source}");
    for part in parts {
        assert!(messages.contains(part), "no {part:?} in:\n{messages}");
    }
}

fn refused_body(statements: &str, parts: &[&str]) {
    refused(&design("", statements), &[&["test.vhd:6:"], parts].concat());
}

#[test]
fn widths_must_match() {
    for wrong in [
        "z <= v(2 downto 0);",
        "z <= v & a;",
        "z <= \"10101\";",
        "z <= v and w(1 downto 0);",
        "z <= std_logic_vector(resize(n, 5));",
        "z <= std_logic_vector(n * n);",
        "z(1 downto 0) <= v;",
        "y <= '1' when v = \"101\" else '0';",
    ] {
        refused_body(wrong, &["error"]);
    }
    refused_body("z <= v(2 downto 0);", &["3", "4"]);
}

#[test]
fn moving_slices_have_a_constant_length() {
    for slice in ["3 downto to_integer(n)", "to_integer(n) downto 2 * to_integer(n)"] {
        refused_body(&format!("z <= v({slice});"), &["length", "constant"]);
    }
    refused_body("z <= v(to_integer(n) + 2 downto to_integer(n));", &["3", "4"]);
    refused_body("z <= v(to_integer(n) to to_integer(n) + 3);", &["direction"]);
    accepted(&design("", "z <= v(2 * (to_integer(n) + 2) - 1 downto 2 * to_integer(n));"));
}

#[test]
fn types_must_match() {
    for wrong in [
        "z <= n;",
        "y <= v;",
        "y <= 1;",
        "y <= a = b;",
        "z <= v + 1;",
        "z <= v + w;",
        "y <= '1' when n = v else '0';",
        "y <= not 3;",
        "y <= a and true;",
        "z <= unsigned(v);",
        "y <= v(a);",
        "y <= v(5);",
        "y <= v(0 to 1);",
    ] {
        refused_body(wrong, &["error"]);
    }
}

#[test]
fn integers_have_ranges() {
    refused(&design("signal i : integer range 0 to 7 := 9;", "y <= a;"), &["test.vhd:4:", "9"]);
    refused(&design("constant C : natural := -1;", "y <= a;"), &["test.vhd:4:"]);
    refused(&design("constant C : integer := 2 ** 40;", "y <= a;"), &["test.vhd:4:"]);
    refused(&design("constant C : integer := 1 / 0;", "y <= a;"), &["test.vhd:4:", "zero"]);
}

#[test]
fn unsupported_constructs_are_errors() {
    refused("entity t is port (a : inout bit); end; architecture r of t is begin end;", &["inout"]);
    refused(&design("shared variable s : integer;", "y <= a;"), &["test.vhd:4:", "shared"]);
    refused(&design("type p is access integer;", "y <= a;"), &["test.vhd:4:", "access"]);
    refused(&design("file f : text;", "y <= a;"), &["test.vhd:4:", "file"]);
    refused(&design("", "y <= a;\nprocess begin wait for 10 ns; end process;"), &["test.vhd:7:"]);
    refused(
        "library ieee; use ieee.std_logic_arith.all;\nentity t is end; architecture r of t is \
         begin end;",
        &["std_logic_arith"],
    );
    refused("library vendor;\nentity t is end;", &["vendor"]);
    refused_body("u : entity work.missing port map (a, y);", &["missing"]);
    refused_body("y <= nothing;", &["nothing"]);
}

#[test]
fn high_impedance_is_an_error() {
    refused_body("y <= a when b = '1' else 'Z';", &["'Z'"]);
}

#[test]
fn latches_are_errors() {
    for latch in [
        "process (all) begin if a then y <= b; end if; end process;",
        "process (all) begin z <= v; if a then y <= b; end if; end process;",
        "process (all) begin case n is when \"0000\" => y <= b; when others => null; end case; \
         end process;",
        "y <= b when a;",
    ] {
        refused_body(latch, &["`y`", "latch"]);
    }
    refused_body(
        "process (all) begin z(2 downto 0) <= v(2 downto 0); if a then z(3) <= b; end if; \
         end process;",
        &["`z`", "latch"],
    );
}

/// A variable that is read before it is assigned has its value from the last run.
#[test]
fn variables_that_keep_values_are_errors() {
    refused_body(
        "p : process (all) variable x : std_logic; begin if a then x := b; end if; y <= x; \
         end process;",
        &["`p.x`", "latch"],
    );
    accepted(&design(
        "",
        "p : process (all) variable x : std_logic; begin x := b; if a then x := not x; end if; \
         y <= x; end process;",
    ));
}

#[test]
fn several_drivers_are_errors() {
    refused_body("y <= a; y <= b;", &["`y`", "driver"]);
    refused_body("z <= v; z(2) <= b;", &["`z[2]`", "driver"]);
    accepted(&design("", "z(3 downto 2) <= w(1 downto 0); z(1 downto 0) <= v(1 downto 0);"));
}

#[test]
fn choices_must_be_complete_and_different() {
    let case = |arms: &str| {
        design(
            "type s is (A1, B1, C1); signal q : s;",
            &format!("process (all) begin y <= a; case q is {arms} end case; end process;"),
        )
    };
    refused(&case("when A1 => null; when B1 => null;"), &["test.vhd:6:", "others"]);
    refused(&case("when A1 | B1 => null; when B1 => null; when others => null;"), &["overlap"]);
    accepted(&case("when A1 | B1 => null; when C1 => null;"));
    refused_body("with v select y <= a when \"0000\", b when \"0001\";", &["others"]);
}

#[test]
fn clocks_have_one_form() {
    for wrong in [
        "process (clk) begin if rising_edge(clk) then y <= a; else y <= b; end if; end process;",
        "process (clk) begin if a then if rising_edge(clk) then y <= a; end if; end if; \
         end process;",
        "process (clk) begin if rising_edge(clk) then y <= a; end if; z <= v; end process;",
        "process begin y <= a; end process;",
        "process (clk) begin wait until rising_edge(clk); y <= a; end process;",
        "process (clk, b) begin if b then y <= a; elsif rising_edge(clk) then y <= b; end if; \
         end process;",
    ] {
        refused_body(wrong, &["error"]);
    }
}

/// Regression: `others` counted as a path, although the choices before it cover all values.
#[test]
fn others_that_no_value_reaches_need_no_assignment() {
    accepted(&design(
        "",
        "process (all) begin case v(1 downto 0) is when \"00\" | \"01\" => y <= a; \
         when \"10\" => y <= b; when \"11\" => y <= '0'; when others => null; end case; end process;",
    ));
    refused_body(
        "process (all) begin case v(1 downto 0) is when \"00\" | \"01\" => y <= a; \
         when \"10\" => y <= b; when others => null; end case; end process;",
        &["`y`", "latch"],
    );
}

/// Regression: a process that only checks generics was refused.
#[test]
fn processes_that_only_report_are_ignored() {
    accepted(&design(
        "",
        "y <= a; process begin report \"text\" severity note; wait; end process;",
    ));
    refused_body("process begin y <= a; wait; end process;", &["waits for a clock"]);
}

#[test]
fn inputs_need_a_value() {
    let unit = "entity u is port (i, j : in bit; o : out bit); end;\n\
                architecture r of u is begin o <= i and j; end;\n\
                entity t is port (a : in bit; y : out bit); end;\n\
                architecture r of t is begin\n";
    let with = |map: &str| format!("{unit}c : entity work.u port map ({map}); end;");
    refused(&with("i => a, o => y"), &["test.vhd:5:", "`j`"]);
    refused(&with("i => a, j => a, x => a, o => y"), &["test.vhd:5:"]);
    refused(&with("i => a, i => a, j => a, o => y"), &["test.vhd:5:", "twice"]);
    refused(&with("i => a, j => a, o => a"), &["test.vhd:5:"]);
    accepted(&with("i => a, j => '1', o => y"));
}

#[test]
fn a_short_sensitivity_list_gives_a_warning() {
    let source = design("", "process (a) begin y <= a and b; end process;");
    let messages = accepted(&source);
    assert!(messages.contains("warning") && messages.contains("`b`"), "{messages}");
    let complete = design("", "z <= v; process (a, b) begin y <= a and b; end process;");
    assert_eq!(accepted(&complete), "");
}

#[test]
fn several_architectures_give_a_warning() {
    let source = "entity t is port (y : out bit); end; architecture a of t is begin y <= '0'; end;\n\
                  architecture b of t is begin y <= '1'; end;";
    let messages = accepted(source);
    assert!(messages.contains("several architectures"), "{messages}");
}

/// The user guide lists what has no effect.
#[test]
fn checks_and_delays_are_ignored() {
    accepted(&design(
        "attribute keep : string; attribute keep of y : signal is \"true\";",
        "y <= a after 5 ns; assert a = '1' report \"text\" severity note;",
    ));
}

#[test]
fn units_may_have_any_order() {
    let top = "use work.p.all; entity t is port (a : in bit; y : out bit); end;\n\
               architecture r of t is begin c : entity work.u port map (a, y); end;";
    let unit = "architecture r of u is begin o <= f(i); end;";
    let rest = "entity u is port (i : in bit; o : out bit); end;\n\
                package body p is function f(x : bit) return bit is begin return not x; end; end;";
    let package = "use work.p.all;";
    let declared = "package p is function f(x : bit) return bit; end;";
    let texts = [top, &format!("{package}{unit}"), rest, declared];
    let files = |order: &[usize]| {
        order.iter().map(|&at| (format!("{at}.vhd"), texts[at].to_owned())).collect::<Vec<_>>()
    };
    for order in [[0, 1, 2, 3], [3, 2, 1, 0], [1, 3, 0, 2]] {
        let compiled = compile(files(&order), &Options::default());
        let messages = compiled.problems.list().iter().map(|one| one.render(&compiled.sources));
        assert!(compiled.module.is_some(), "{order:?}: {}", messages.collect::<String>());
    }
}

#[test]
fn the_top_entity_must_be_clear() {
    let two = "entity a is port (y : out bit); end; architecture r of a is begin y <= '1'; end;\n\
               entity b is port (y : out bit); end; architecture r of b is begin y <= '1'; end;";
    refused(two, &["`a`", "`b`"]);
    let files = || vec![("test.vhd".to_owned(), two.to_owned())];
    let compiled = compile(files(), &Options { top: Some("B") });
    assert_eq!(compiled.module.map(|module| module.name).as_deref(), Some("b"));
    assert!(compile(files(), &Options { top: Some("c") }).module.is_none());
}

#[test]
fn registers_have_the_names_of_ghdl() {
    let source = "entity u is port (Clk : in bit; D : in bit_vector(0 to 0); Q : out bit); end;\n\
                  architecture r of u is signal Store : bit_vector(4 to 5); begin\n\
                  process (Clk) begin if Clk'event and Clk = '1' then Store <= D & D; end if; \
                  end process;\nQ <= Store(4); end;\n\
                  entity Top is port (Clk : in bit; D : in bit_vector(0 to 0); Q : out bit); end;\n\
                  architecture r of Top is begin G : for i in 3 to 3 generate\n\
                  One : entity work.u port map (Clk, D, Q); end generate; end;";
    let files = vec![("test.vhd".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options::default());
    let messages: String =
        compiled.problems.list().iter().map(|one| one.render(&compiled.sources)).collect();
    let Some(module) = compiled.module else { panic!("{messages}") };
    assert_eq!(module.name, "Top");
    let ports: Vec<_> = module.ports.iter().map(|port| port.name.as_str()).collect();
    assert_eq!(ports, ["Clk", "D", "Q"]);
    let names: Vec<_> = module.registers.iter().flat_map(|register| &register.names).collect();
    assert_eq!(names, ["g[3].one.store[0]", "g[3].one.store[1]"]);
}

#[test]
fn endless_loops_and_recursion_are_errors() {
    refused_body("process (all) begin while true loop y <= a; end loop; end process;", &["steps"]);
    refused_body("process (all) begin while a loop y <= a; end loop; end process;", &["constant"]);
    refused(
        &design(
            "function f(x : std_logic) return std_logic is begin return f(x); end;",
            "y <= f(a);",
        ),
        &["test.vhd:4:", "deep"],
    );
    refused(
        "entity t is port (y : out bit); end; architecture r of t is begin\n\
         u : entity work.t port map (y); end;",
        &["test.vhd:"],
    );
    refused(
        "use work.q.all; package p is constant A : integer := 1; end;\n\
         use work.p.all; package q is constant B : integer := 1; end;\n\
         use work.p.all; entity t is end; architecture r of t is begin end;",
        &["circle"],
    );
    refused_body("g : for i in 0 to 100000000 generate end generate;", &["copies"]);
}

#[test]
fn large_arrays_are_errors() {
    refused(
        &design("signal m : std_logic_vector(0 to 2000000000);", "y <= a;"),
        &["test.vhd:4:", "bits"],
    );
}

#[test]
fn deep_nesting_is_an_error() {
    // Tests have small stacks, unlike the program.
    let worker = std::thread::Builder::new().stack_size(256 << 20).spawn(|| {
        for (open, close) in
            [("(", ")"), ("not (", ")"), ("v(", ")"), ("(a => ", ")"), ("a and (", ")")]
        {
            let (open, close) = (open.repeat(100_000), close.repeat(100_000));
            refused_body(&format!("y <= {open}a{close};"), &["deep"]);
        }
        let chain = " and a".repeat(100_000);
        problems(&design("", &format!("y <= a{chain};")));
        for (open, close) in [
            ("if a then ", "end if;"),
            ("for i in 0 to 0 loop ", "end loop;"),
            ("case a is when others => ", "end case;"),
        ] {
            let (open, close) = (open.repeat(100_000), close.repeat(100_000));
            let source = format!("process (all) begin {open} y <= a; {close} end process;");
            refused_body(&source, &["deep"]);
        }
        let (open, close) =
            ("g : if true generate ".repeat(100_000), "end generate;".repeat(100_000));
        refused_body(&format!("{open} y <= a; {close}"), &["deep"]);
    });
    worker.unwrap().join().unwrap();
}

const SEEDS: [&str; 9] = [
    include_str!("../../../tests/designs_vhdl/arrays.vhd"),
    include_str!("../../../tests/designs_vhdl/choices.vhd"),
    include_str!("../../../tests/designs_vhdl/clocks.vhd"),
    include_str!("../../../tests/designs_vhdl/hierarchy.vhd"),
    include_str!("../../../tests/designs_vhdl/integers.vhd"),
    include_str!("../../../tests/designs_vhdl/loops.vhd"),
    include_str!("../../../tests/designs_vhdl/names.vhd"),
    include_str!("../../../tests/designs_vhdl/packages.vhd"),
    include_str!("../../../tests/designs_vhdl/variables.vhd"),
];

/// Splits a text into words, spaces and single characters.
fn pieces(text: &str) -> Vec<&str> {
    let mut list = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let end = if word(first) {
            rest.find(|c| !word(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (piece, after) = rest.split_at(end);
        list.push(piece);
        rest = after;
    }
    list
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// Sources with exchanged, repeated and missing pieces may be refused, but nothing may crash.
    #[test]
    fn changed_sources_do_not_crash(
        seed in 0..SEEDS.len(),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<prop::sample::Index>(), 0..4u8), 1..6),
    ) {
        let original = pieces(SEEDS[seed]);
        let mut list = original.clone();
        for (at, from, kind) in changes {
            let (at, piece) = (at.index(list.len()), original[from.index(original.len())]);
            match kind {
                // One piece must stay, as the next change needs a place.
                0 if list.len() > 1 => { list.remove(at); }
                0 => {}
                1 => list.insert(at, piece),
                2 => list[at] = piece,
                _ => {
                    let end = (at + 3).min(list.len());
                    list.drain(at..end);
                    if list.is_empty() { list.push(piece); }
                }
            }
        }
        survives(list.concat());
    }

    #[test]
    fn random_text_does_not_crash(text in "\\PC{0,200}") {
        survives(text);
    }
}
