//! Chooses the front end by the names of the files.

use std::path::Path;

use ferrite_base::{Diagnostic, Diagnostics, Severity, SourceMap};
use ferrite_verilog::{Compiled, Options};

/// Compiles source texts, each given with its name, as [`ferrite_verilog::compile`] does.
///
/// Files that end in `.vhd` or `.vhdl` are VHDL, and all others are Verilog. One design cannot use
/// both yet. VHDL has neither macros nor includes: defined macros are an error there.
#[must_use]
pub fn compile(files: Vec<(String, String)>, options: &Options<'_>) -> Compiled {
    let vhdl = files.iter().filter(|(name, _)| is_vhdl(name)).count();
    if vhdl == 0 {
        return ferrite_verilog::compile(files, options);
    }
    if vhdl < files.len() {
        return refused("one design cannot have both VHDL and Verilog files yet");
    }
    if !options.defines.is_empty() {
        return refused("macros can only be defined for Verilog files");
    }
    let ferrite_vhdl::Compiled { module, problems, sources } =
        ferrite_vhdl::compile(files, &ferrite_vhdl::Options { top: options.top });
    Compiled { module, problems, sources }
}

fn is_vhdl(name: &str) -> bool {
    let extension = Path::new(name).extension();
    extension.is_some_and(|end| end.eq_ignore_ascii_case("vhd") || end.eq_ignore_ascii_case("vhdl"))
}

fn refused(message: &str) -> Compiled {
    let mut problems = Diagnostics::default();
    let message = message.to_owned();
    problems.push(Diagnostic { severity: Severity::Error, span: None, message });
    Compiled { module: None, problems, sources: SourceMap::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VHDL: &str = "entity t is port (a : in bit; y : out bit); end;
        architecture rtl of t is begin y <= not a; end;";
    const VERILOG: &str = "module t(input a, output y); assign y = ~a; endmodule";

    fn run(files: &[(&str, &str)], defines: &[(String, String)]) -> Compiled {
        let files = files.iter().map(|&(name, text)| (name.to_owned(), text.to_owned())).collect();
        compile(files, &Options { top: None, defines, include: &|_| None })
    }

    fn message(compiled: &Compiled) -> &str {
        compiled.problems.list().first().map_or("", |problem| &problem.message)
    }

    #[test]
    fn the_name_of_a_file_tells_its_language() {
        for file in [("t.vhd", VHDL), ("t.vhdl", VHDL), ("T.VHD", VHDL), ("t.v", VERILOG)] {
            let compiled = run(&[file], &[]);
            assert!(compiled.module.is_some(), "{}: {}", file.0, message(&compiled));
        }
    }

    #[test]
    fn two_languages_are_an_error() {
        let compiled = run(&[("a.vhd", VHDL), ("b.v", VERILOG)], &[]);
        assert!(compiled.module.is_none());
        assert!(message(&compiled).contains("both VHDL and Verilog"));
    }

    #[test]
    fn macros_are_an_error_for_vhdl() {
        let compiled = run(&[("a.vhd", VHDL)], &[("WIDTH".to_owned(), "8".to_owned())]);
        assert!(compiled.module.is_none());
        assert!(message(&compiled).contains("macros"));
    }
}
