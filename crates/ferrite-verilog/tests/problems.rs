//! What the frontend refuses, and that it survives any input.

#![allow(clippy::panic, reason = "a failure is the result of the test")]

use ferrite_verilog::{Options, compile};
use proptest::prelude::*;

/// The messages for a source, and whether there is a design.
fn problems(source: &str) -> (String, bool) {
    problems_in("test.v", source)
}

/// The same for a file with this name, whose ending decides the language.
fn problems_in(name: &str, source: &str) -> (String, bool) {
    let files = vec![(name.to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let messages = compiled.problems.list().iter().map(|one| one.render(&compiled.sources));
    (messages.collect(), compiled.module.is_some())
}

/// Checks that a source is refused with a message that has all `parts`.
fn refused(source: &str, parts: &[&str]) {
    refused_in("test.v", source, parts);
}

fn refused_in(name: &str, source: &str, parts: &[&str]) {
    let (messages, accepted) = problems_in(name, source);
    assert!(!accepted, "accepted: {source}");
    for part in parts {
        assert!(messages.contains(part), "no {part:?} in:\n{messages}");
    }
}

#[test]
fn unsupported_constructs_are_errors() {
    refused(
        "module t(output reg q);\ninitial\n  fork q = 1; join\nendmodule",
        &["test.v:3:3", "fork"],
    );
    refused("module t(inout a);\nendmodule", &["test.v:1:"]);
    refused("module t(input a, output q);\nmissing u(a, q);\nendmodule", &["test.v:2:", "missing"]);
    refused("module t(output q);\nassign q = nothing;\nendmodule", &["test.v:2:12", "nothing"]);
}

/// Regression: `z` was taken for an unknown value, which made a switched driver a plain wire.
#[test]
fn high_impedance_is_an_error_outside_of_patterns() {
    refused(
        "module t(input a, e, output q);\nassign q = e ? a : 1'bz;\nendmodule",
        &["test.v:2:20", "`z`"],
    );
    refused("module t(output q);\nparameter P = 1'bz;\nassign q = P;\nendmodule", &["test.v:3:"]);
    let source = "module t(input [1:0] s, output reg q);\nlocalparam P = 2'b1?;\n\
                  always @* casez (s) P: q = 1; 2'b0z: q = 0; endcase\nendmodule";
    assert!(problems(source).1, "{}", problems(source).0);
}

/// The user guide lists what has no effect.
#[test]
fn delays_and_initial_prints_are_ignored() {
    let source = "module t(input a, output reg q);\nalways @* #5 q = a;\n\
                  initial $display(\"hello\");\nendmodule";
    assert!(problems(source).1, "{}", problems(source).0);
}

#[test]
fn latches_are_errors() {
    let source = "module t(input e, d, output reg q);\nalways @* if (e) q = d;\nendmodule";
    refused(source, &["test.v:2:", "`q`", "latch"]);
    let source = "module t(input [1:0] s, output reg q);\nalways @* case (s) 0: q = 1; 2: q = 0; \
                  endcase\nendmodule";
    refused(source, &["`q`", "latch"]);
}

/// A module with a clock gate and the given items.
fn gated(latch: &str, items: &str) -> String {
    format!(
        "module t(input clk, e, d, output reg q, output o);\nreg l;\nalways @* {latch}\n\
         wire g = clk & l;\n{items}\nendmodule"
    )
}

#[test]
fn clock_gates_are_no_latches() {
    let (messages, accepted) = problems(&gated("if (!clk) l = e;", "always @(posedge g) q <= d;"));
    assert!(accepted, "{messages}");
}

/// In all of these, the latch itself can be seen.
#[test]
fn latches_in_other_gates_are_errors() {
    let stores = "always @(posedge g) q <= d;";
    for (latch, items) in [
        ("if (clk) l = e;", stores),
        ("if (!e) l = d;", stores),
        ("if (!clk) l = e;", "always @(negedge g) q <= d;"),
        ("if (!clk) l = e;", "always @(posedge g) q <= d;\nassign o = l;"),
        ("if (!clk) l = e;", "always @(posedge g) q <= d;\nassign o = g;"),
        ("if (!clk) l = e;", "always @(posedge clk) q <= g;"),
        ("if (!clk) l = e;", "always @(posedge g or posedge l) if (l) q <= 0; else q <= d;"),
    ] {
        refused(&gated(latch, items), &["test.v:3:", "`l`", "latch"]);
    }
}

/// Regression: Ibex gives a signal that nothing reads such a value.
#[test]
fn initial_values_must_be_constant_where_they_are_read() {
    let source = "module t(input a, output q);\nreg unused = a;\nassign q = a;\nendmodule";
    assert!(problems(source).1, "{}", problems(source).0);
    let source = "module t(input a, output q);\nreg r = a;\nassign q = r;\nendmodule";
    refused(source, &["test.v:2:", "`r`", "not constant"]);
}

#[test]
fn several_drivers_are_errors() {
    refused("module t(input a, b, output q);\nassign q = a;\nassign q = b;\nendmodule", &["`q`"]);
}

#[test]
fn unsupported_systemverilog_is_an_error() {
    for (source, parts) in [
        ("interface bus;\nlogic a;\nendinterface", ["test.sv:1:", "interface"]),
        ("module t(output logic q);\nclass c; endclass\nendmodule", ["test.sv:2:", "class"]),
        (
            "module t(input e, d, output logic q);\nalways_latch if (e) q = d;\nendmodule",
            ["test.sv:2:", "latch"],
        ),
        (
            "module t(input e, d, output logic q);\nalways_comb if (e) q = d;\nendmodule",
            ["`q`", "latch"],
        ),
        ("module t(output logic q);\nreal r;\nendmodule", ["test.sv:2:", "real"]),
        (
            "module t(input a, output logic q);\nassign q = a;\nalways_comb q = a;\nendmodule",
            ["`q`", "driver"],
        ),
        (
            "module t(output logic q);\nassign q = missing::A;\nendmodule",
            ["test.sv:2:", "`missing`"],
        ),
        (
            "package p;\nendpackage\nmodule t(output logic q);\nassign q = p::A;\nendmodule",
            ["test.sv:4:", "`A`"],
        ),
        ("module t(output logic [1:0] q[2]);\nassign q = '{2'd1};\nendmodule", ["test.sv:2:", ""]),
        (
            "module t(output logic [1:0] q);\nassign q = '{1, 1};\nassign q[0] = '{1};\nendmodule",
            ["test.sv:", ""],
        ),
        ("module t;\nif (1) $fatal(1, \"bad width\");\nendmodule", ["test.sv:2:", "bad width"]),
        (
            "module t(output logic q);\nalways_comb begin break; q = 1; end\nendmodule",
            ["test.sv:2:", "loop"],
        ),
        (
            "module t(output logic q);\nalways_comb begin q = 1; return; end\nendmodule",
            ["test.sv:2:", "return"],
        ),
        ("module u(input a);\nendmodule\nmodule t;\nu i(.*);\nendmodule", ["test.sv:4:", "`a`"]),
    ] {
        refused_in("test.sv", source, &parts);
    }
}

#[test]
fn names_in_several_packages_are_ambiguous() {
    let source = "package a; localparam X = 1; endpackage\npackage b; localparam X = 2; endpackage\n\
                  module t(output logic [1:0] q);\nimport a::*;\nimport b::*;\n";
    refused_in("test.sv", &format!("{source}assign q = X;\nendmodule"), &["test.sv:6:", "`X`"]);
    let (messages, accepted) =
        problems_in("test.sv", &format!("{source}import b::X;\nassign q = X;\nendmodule"));
    assert!(accepted, "{messages}");
    refused_in(
        "test.sv",
        "package a; import b::*; localparam X = Y; endpackage\n\
         package b; import a::*; localparam Y = X; endpackage\n\
         module t(output logic q); assign q = a::X; endmodule",
        &["package"],
    );
}

/// The words of SystemVerilog are names in Verilog.
#[test]
fn the_file_name_decides_the_language() {
    let source = "module t(input logic, output q);\nassign q = logic;\nendmodule";
    assert!(problems(source).1, "{}", problems(source).0);
    refused_in("test.sv", source, &["test.sv:"]);
    refused("module t(output logic q);\nendmodule", &["test.v:1:"]);
}

#[test]
fn endless_loops_and_recursion_are_errors() {
    refused(
        "module t(output reg q);\ninteger i;\nalways @* begin q = 0; for (i = 0; i < 1; i = i) \
             q = 1; end\nendmodule",
        &["test.v:3:"],
    );
    refused(
        "module t(output q);\nfunction f(input a); f = f(a); endfunction\nassign q = f(1);\n\
             endmodule",
        &["test.v:"],
    );
    refused("module t(output q);\nt u(q);\nendmodule", &["test.v:"]);
    refused("`define A `A\nmodule t(output q); assign q = `A; endmodule", &["test.v:"]);
}

#[test]
fn deep_nesting_is_an_error() {
    // Tests have small stacks, unlike the program.
    let worker = std::thread::Builder::new().stack_size(256 << 20).spawn(|| {
        for (open, close) in [("(", ")"), ("~", ""), ("{", "}"), ("a?a:", ""), ("a[", "]")] {
            let (open, close) = (open.repeat(100_000), close.repeat(100_000));
            let source =
                format!("module t(input a, output q);\nassign q = {open}a{close};\nendmodule");
            refused(&source, &["test.v:2:", "deep"]);
        }
        let begins = "begin ".repeat(100_000);
        refused(&format!("module t;\nalways @* {begins}"), &["test.v:2:"]);
        let ifs = "generate ".to_owned() + &"if (1) ".repeat(100_000);
        refused(&format!("module t;\n{ifs}"), &["test.v:2:"]);
    });
    if let Err(panic) = worker.map(std::thread::JoinHandle::join).unwrap_or(Ok(())) {
        std::panic::resume_unwind(panic);
    }
}

const SEEDS: [&str; 9] = [
    include_str!("../../../tests/designs/hierarchy.v"),
    include_str!("../../../tests/designs/procedures.v"),
    include_str!("../../../tests/designs/cases.v"),
    include_str!("../../../tests/designs/memories.v"),
    include_str!("../../../tests/designs_sv/sv_arrays.sv"),
    include_str!("../../../tests/designs_sv/sv_flow.sv"),
    include_str!("../../../tests/designs_sv/sv_modules.sv"),
    include_str!("../../../tests/designs_sv/sv_operators.sv"),
    include_str!("../../../tests/designs_sv/sv_types.sv"),
];

/// Splits a source into words and single characters, which can be mixed anew.
fn pieces(source: &str) -> Vec<&str> {
    let mut list = Vec::new();
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let word = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
        let (piece, after) = rest.split_at(word.max(first.len_utf8()));
        list.push(piece);
        rest = after;
    }
    list
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 800, ..ProptestConfig::default() })]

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
                _ => list.truncate(at.max(1)),
            }
        }
        problems_in(if seed < 4 { "test.v" } else { "test.sv" }, &list.concat());
    }

    #[test]
    fn random_text_does_not_crash(text in "\\PC{0,200}") {
        problems(&text);
        problems_in("test.sv", &text);
    }
}
