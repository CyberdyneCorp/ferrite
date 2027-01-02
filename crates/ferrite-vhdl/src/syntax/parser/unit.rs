//! Entities, architectures and packages.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{Body, Expr, Unit, UnitKind};
use super::{Parser, Result};

/// The libraries that are there. All files belong to `work`.
const LIBRARIES: [&str; 3] = ["ieee", "std", "work"];

/// The name of a unit, where it stands, and the unit.
type Head = (Symbol, Span, UnitKind);

impl Parser<'_> {
    /// Reads a unit with the `library` and `use` clauses before it.
    pub(super) fn design_unit(&mut self) -> Result<Unit> {
        let mut uses: Vec<Expr> = Vec::new();
        loop {
            match self.kind() {
                TokenKind::Keyword(kw::LIBRARY) => self.library()?,
                TokenKind::Keyword(kw::USE) => uses.extend(self.use_clause()?),
                _ => break,
            }
        }
        let (name, span, kind) = match self.kind() {
            TokenKind::Keyword(kw::ENTITY) => self.entity()?,
            TokenKind::Keyword(kw::ARCHITECTURE) => self.architecture()?,
            TokenKind::Keyword(kw::PACKAGE) => self.package()?,
            TokenKind::Keyword(kw::CONFIGURATION | kw::CONTEXT) => return self.unsupported(),
            _ => return self.unexpected("an entity, architecture or package"),
        };
        Ok(Unit { kind, name, uses, span })
    }

    fn library(&mut self) -> Result<()> {
        self.advance();
        for (name, span) in self.names()? {
            let name = self.names.name(name);
            if !LIBRARIES.contains(&name) {
                let message = format!("there is no library `{name}`: all files belong to `work`");
                return Err(Diagnostic::error(span, message));
            }
        }
        self.expect_punct(";")
    }

    fn entity(&mut self) -> Result<Head> {
        self.advance();
        let (span, name) = (self.span(), self.expect_name()?);
        self.expect_keyword(kw::IS)?;
        let (generics, ports) = self.generics_and_ports()?;
        let declarations = self.declarations()?;
        if self.is_keyword(kw::BEGIN) {
            return self.fail("statements in an entity are not supported");
        }
        self.expect_keyword(kw::END)?;
        self.end_of(Some(kw::ENTITY), Some(name))?;
        Ok((name, span, UnitKind::Entity { generics, ports, declarations }))
    }

    fn architecture(&mut self) -> Result<Head> {
        self.advance();
        let (span, name) = (self.span(), self.expect_name()?);
        self.expect_keyword(kw::OF)?;
        let entity = self.expect_name()?;
        self.expect_keyword(kw::IS)?;
        let declarations = self.declarations()?;
        self.expect_keyword(kw::BEGIN)?;
        let items = self.items()?;
        self.expect_keyword(kw::END)?;
        self.end_of(Some(kw::ARCHITECTURE), Some(name))?;
        Ok((name, span, UnitKind::Architecture { entity, body: Body { declarations, items } }))
    }

    fn package(&mut self) -> Result<Head> {
        self.advance();
        let body = self.take_keyword(kw::BODY);
        let (span, name) = (self.span(), self.expect_name()?);
        self.expect_keyword(kw::IS)?;
        if self.is_one_of(&[kw::NEW, kw::GENERIC]) {
            return self.fail("packages with generics are not supported");
        }
        let declarations = self.declarations()?;
        self.expect_keyword(kw::END)?;
        if self.take_keyword(kw::PACKAGE) && body {
            self.expect_keyword(kw::BODY)?;
        }
        self.end_of(None, Some(name))?;
        let kind = if body {
            UnitKind::PackageBody(declarations)
        } else {
            UnitKind::Package(declarations)
        };
        Ok((name, span, kind))
    }
}
