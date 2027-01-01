//! Reading source text.

#[allow(dead_code, reason = "the list names every keyword, also those without support")]
pub(crate) mod keyword;
pub(crate) mod lexer;
pub(crate) mod number;
pub(crate) mod parser;
pub(crate) mod preprocess;
pub(crate) mod token;
pub(crate) mod tree;
