//! Verilog-2005 (IEEE 1364-2005) for synthesis.
//!
//! [`compile`] reads source texts and returns a flat [`ferrite_ir::Module`]. Everything that it does
//! not support is an error, and never left out in silence. The crate does not touch files: the
//! caller brings the texts, also those of included files.

mod elaborate;
mod syntax;

use ferrite_base::{Diagnostics, SourceMap};
use ferrite_ir::Module;

use syntax::preprocess::{Preprocessor, is_system};

/// What to compile, apart from the texts.
pub struct Options<'a> {
    /// Name of the top module. Without it, the only module that no other one uses is taken.
    pub top: Option<&'a str>,
    /// Macros with their values.
    pub defines: &'a [(String, String)],
    /// Finds the text of an included file.
    pub include: &'a dyn Fn(&str) -> Option<String>,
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

/// Compiles source texts, each given with its name.
///
/// Recursion is bounded, but deep nesting needs up to a few megabytes of stack.
#[must_use]
pub fn compile(files: Vec<(String, String)>, options: &Options<'_>) -> Compiled {
    let mut problems = Diagnostics::default();
    let mut preprocessor = Preprocessor::new(syntax::keyword::interner(), options.include);
    let any_system = files.iter().any(|(name, _)| is_system(name));
    for (name, value) in options.defines {
        preprocessor.define(name, value, any_system, &mut problems);
    }
    for (name, text) in files {
        preprocessor.file(&name, text, is_system(&name), &mut problems);
    }
    let (tokens, mut names, sources) = preprocessor.finish();
    let mut module = None;
    if !problems.has_errors() {
        let trees = syntax::parser::parse(&tokens, &mut names, &mut problems);
        if !problems.has_errors() {
            module = elaborate::elaborate(&trees, options.top, &mut names, &mut problems);
        }
    }
    Compiled { module, problems, sources }
}
