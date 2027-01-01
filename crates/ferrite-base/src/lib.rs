//! Source files, diagnostics and interned names, shared by the crates of Ferrite.

mod diagnostic;
mod intern;
mod source;

pub use diagnostic::{Diagnostic, Diagnostics, Severity};
pub use intern::{Interner, Symbol};
pub use source::{Location, SourceMap, Span};
