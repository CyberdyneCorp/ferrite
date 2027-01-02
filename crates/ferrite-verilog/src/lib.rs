//! Verilog-2005 (IEEE 1364-2005) and SystemVerilog (IEEE 1800-2017) for synthesis.
//!
//! [`compile`] reads source texts and returns a flat [`ferrite_ir::Module`]. Everything that it does
//! not support is an error, and never left out in silence. The crate does not touch files: the
//! caller brings the texts, also those of included files.

mod elaborate;
mod syntax;

use std::rc::Rc;

use ferrite_base::{Diagnostics, Interner, SourceMap};
use ferrite_ir::{Argument, Module, OtherLanguage};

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
    let (mut problems, mut sources) = (Diagnostics::default(), SourceMap::default());
    let library = Library::read(files, options, &mut sources, &mut problems);
    let module =
        library.and_then(|library| library.elaborate(options.top, &[], &Nothing, &mut problems));
    Compiled { module, problems, sources }
}

/// There is no other language.
struct Nothing;

impl OtherLanguage for Nothing {
    fn has(&self, _: &str) -> bool {
        false
    }

    fn elaborate(&self, _: &str, _: &[Argument], _: &mut Diagnostics) -> Option<Rc<Module>> {
        None
    }
}

/// Modules that are read but not elaborated.
#[derive(Debug)]
pub struct Library {
    design: syntax::tree::Design,
    names: Interner,
}

impl Library {
    /// Reads source texts, and adds them to `sources`. `None` after an error.
    pub fn read(
        files: Vec<(String, String)>,
        options: &Options<'_>,
        sources: &mut SourceMap,
        problems: &mut Diagnostics,
    ) -> Option<Self> {
        let names = syntax::keyword::interner();
        let mut preprocessor = Preprocessor::new(names, std::mem::take(sources), options.include);
        let any_system = files.iter().any(|(name, _)| is_system(name));
        for (name, value) in options.defines {
            preprocessor.define(name, value, any_system, problems);
        }
        for (name, text) in files {
            preprocessor.file(&name, text, is_system(&name), problems);
        }
        let (tokens, mut names, read) = preprocessor.finish();
        *sources = read;
        if problems.has_errors() {
            return None;
        }
        let design = syntax::parser::parse(&tokens, &mut names, problems);
        (!problems.has_errors()).then_some(Self { design, names })
    }

    /// Names of all modules.
    pub fn modules(&self) -> impl Iterator<Item = &str> + Clone {
        self.design.modules.iter().map(|module| self.names.name(module.name))
    }

    /// Names of the modules that instances use, which may be in another language.
    pub fn used(&self) -> impl Iterator<Item = &str> {
        elaborate::used_modules(&self.design).into_iter().map(|name| self.names.name(name))
    }

    /// Elaborates a module, or without `top` the only one that no other one uses.
    pub fn elaborate(
        &self,
        top: Option<&str>,
        arguments: &[Argument],
        others: &dyn OtherLanguage,
        problems: &mut Diagnostics,
    ) -> Option<Module> {
        elaborate::elaborate(
            &self.design,
            top,
            arguments,
            others,
            &mut self.names.clone(),
            problems,
        )
    }
}
