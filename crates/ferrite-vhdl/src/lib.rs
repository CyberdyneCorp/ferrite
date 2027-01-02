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

use std::rc::Rc;

use ferrite_base::{Diagnostic, Diagnostics, Interner, Severity, SourceMap};
use ferrite_ir::{Argument, Module, OtherLanguage};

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
    let (mut problems, mut sources) = (Diagnostics::default(), SourceMap::default());
    let library = Library::read(files, &mut sources, &mut problems);
    let module = library
        .and_then(|library| library.elaborate(options.top, &[], &Nothing, &sources, &mut problems));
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

/// Units that are read but not elaborated.
#[derive(Debug)]
pub struct Library {
    units: Vec<syntax::tree::Unit>,
    names: Interner,
}

impl Library {
    /// Reads source texts, and adds them to `sources`. `None` after an error.
    pub fn read(
        files: Vec<(String, String)>,
        sources: &mut SourceMap,
        problems: &mut Diagnostics,
    ) -> Option<Self> {
        let mut names = syntax::keyword::interner();
        let mut units = Vec::new();
        for (name, text) in files {
            let Some((text, base)) = sources.add(&name, text) else {
                let message = "the sources are larger than 4 GiB".to_owned();
                problems.push(Diagnostic { severity: Severity::Error, span: None, message });
                break;
            };
            match syntax::lexer::tokens(&text, base, &mut names) {
                Ok(tokens) => units.extend(syntax::parser::parse(&tokens, &mut names, problems)),
                Err(problem) => problems.push(problem),
            }
        }
        (!problems.has_errors()).then_some(Self { units, names })
    }

    /// Names of all entities, in lower case.
    pub fn entities(&self) -> impl Iterator<Item = &str> + Clone {
        elaborate::entities(&self.units).map(|name| self.names.name(name))
    }

    /// Names of the units that instances use, which may be in another language.
    pub fn used(&self) -> impl Iterator<Item = &str> {
        elaborate::used_units(&self.units).into_iter().map(|name| self.names.name(name))
    }

    /// Elaborates an entity, or without `top` the only one that no other one uses. The `sources`
    /// must be those that it was read from.
    pub fn elaborate(
        &self,
        top: Option<&str>,
        arguments: &[Argument],
        others: &dyn OtherLanguage,
        sources: &SourceMap,
        problems: &mut Diagnostics,
    ) -> Option<Module> {
        let names = &mut self.names.clone();
        elaborate::elaborate(&self.units, top, arguments, others, names, sources, problems)
    }
}
