//! What the frontend refuses, and that it survives any input.

#![allow(clippy::panic, reason = "a failure is the result of the test")]

use ferrite_verilog::{Options, compile};
use proptest::prelude::*;

/// The messages for a source, and whether there is a design.
fn problems(source: &str) -> (String, bool) {
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let messages = compiled.problems.list().iter().map(|one| one.render(&compiled.sources));
    (messages.collect(), compiled.module.is_some())
}

/// Checks that a source is refused with a message that has all `parts`.
fn refused(source: &str, parts: &[&str]) {
    let (messages, accepted) = problems(source);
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

#[test]
fn several_drivers_are_errors() {
    refused("module t(input a, b, output q);\nassign q = a;\nassign q = b;\nendmodule", &["`q`"]);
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

const SEEDS: [&str; 4] = [
    include_str!("../../../tests/designs/hierarchy.v"),
    include_str!("../../../tests/designs/procedures.v"),
    include_str!("../../../tests/designs/cases.v"),
    include_str!("../../../tests/designs/memories.v"),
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
                _ => list.truncate(at.max(1)),
            }
        }
        problems(&list.concat());
    }

    #[test]
    fn random_text_does_not_crash(text in "\\PC{0,200}") {
        problems(&text);
    }
}
