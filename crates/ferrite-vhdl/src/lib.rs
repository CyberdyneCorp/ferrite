//! VHDL-2008 (IEEE 1076-2008) for synthesis.
//!
//! [`compile`] reads source texts and returns a flat [`ferrite_ir::Module`]. Everything that it does
//! not support is an error, and never left out in silence. The crate does not touch files: the
//! caller brings the texts. `std_logic_1164` and `numeric_std` are built in.
//!
//! Registers have the names that GHDL gives them: in lower case, with the path of labels before
//! them, and with the bits of a vector counted from the right, whatever its range is. Only the top
//! entity and its ports keep the case of the source, as GHDL does it.

mod elaborate;
mod syntax;

use ferrite_base::{Diagnostic, Diagnostics, Severity, SourceMap};
use ferrite_ir::Module;

/// What to compile, apart from the texts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    /// Name of the top entity. Without it, the only entity that no other one uses is taken.
    pub top: Option<&'a str>,
}

/// The result of [`compile`].
#[derive(Debug)]
pub struct Compiled {
    /// The design, if there was no error.
    pub module: Option<Module>,
    /// Errors and warnings.
    pub problems: Diagnostics,
    /// All texts, to show where problems are.
    pub sources: SourceMap,
}

/// Compiles source texts, each given with its name. Their order does not matter.
///
/// Recursion is bounded, but deep nesting needs up to a few megabytes of stack.
#[must_use]
pub fn compile(files: Vec<(String, String)>, options: &Options<'_>) -> Compiled {
    let mut problems = Diagnostics::default();
    let mut sources = SourceMap::default();
    let mut names = syntax::keyword::interner();
    let mut units = Vec::new();
    for (name, text) in files {
        let Some((text, base)) = sources.add(&name, text) else {
            let message = "the sources are larger than 4 GiB".to_owned();
            problems.push(Diagnostic { severity: Severity::Error, span: None, message });
            break;
        };
        match syntax::lexer::tokens(&text, base, &mut names) {
            Ok(tokens) => units.extend(syntax::parser::parse(&tokens, &mut names, &mut problems)),
            Err(problem) => problems.push(problem),
        }
    }
    let module = if problems.has_errors() {
        None
    } else {
        elaborate::elaborate(&units, options.top, &mut names, &sources, &mut problems)
    };
    Compiled { module, problems, sources }
}
