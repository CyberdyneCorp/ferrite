//! Declarations.

use std::rc::Rc;

use ferrite_base::{Diagnostic, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    ArrayIndex, Class, Component, Declaration, DeclarationKind, ExprKind, Interface, Mode, Routine,
    RoutineBody, TypeKind,
};
use super::{Parser, Result};

impl Parser<'_> {
    /// All declarations up to `begin` or `end`.
    pub(super) fn declarations(&mut self) -> Result<Vec<Declaration>> {
        let mut out = Vec::new();
        while !self.is_one_of(&[kw::BEGIN, kw::END]) {
            let start = self.span();
            if let Some(kind) = self.declaration()? {
                out.push(Declaration { kind, span: start });
            }
        }
        Ok(out)
    }

    /// Returns `None` for what has no effect.
    fn declaration(&mut self) -> Result<Option<DeclarationKind>> {
        let TokenKind::Keyword(keyword) = self.kind() else {
            return self.unexpected("a declaration");
        };
        let kind = match keyword {
            kw::TYPE => self.type_declaration()?,
            kw::SUBTYPE => {
                self.advance();
                let name = self.expect_name()?;
                self.expect_keyword(kw::IS)?;
                let subtype = self.subtype()?;
                self.expect_punct(";")?;
                DeclarationKind::Subtype(name, subtype)
            }
            kw::CONSTANT | kw::SIGNAL | kw::VARIABLE => self.objects(keyword)?,
            kw::ALIAS => self.alias()?,
            kw::ATTRIBUTE => {
                // Notes for other tools.
                self.skip_to(&[";"]);
                self.expect_punct(";")?;
                return Ok(None);
            }
            kw::COMPONENT => self.component()?,
            kw::FUNCTION | kw::PROCEDURE | kw::PURE | kw::IMPURE => {
                DeclarationKind::Routine(self.nested(Self::routine)?)
            }
            kw::USE => DeclarationKind::Use(self.use_clause()?),
            kw::SHARED => return self.fail("shared variables are not supported"),
            _ => return self.unsupported(),
        };
        Ok(Some(kind))
    }

    pub(super) fn use_clause(&mut self) -> Result<Vec<super::super::tree::Expr>> {
        self.expect_keyword(kw::USE)?;
        let list = self.list(",", Self::mark)?;
        self.expect_punct(";")?;
        Ok(list)
    }

    fn type_declaration(&mut self) -> Result<DeclarationKind> {
        self.advance();
        let name = self.expect_name()?;
        self.expect_keyword(kw::IS)?;
        let kind = match self.kind() {
            TokenKind::Punct("(") => {
                self.advance();
                let list = self.names()?;
                self.expect_punct(")")?;
                TypeKind::Enumeration(list)
            }
            TokenKind::Keyword(kw::RANGE) => {
                self.advance();
                let range = self.choice()?;
                if self.is_keyword(kw::UNITS) {
                    return self.fail("types with units are not supported");
                }
                TypeKind::Integer(range)
            }
            TokenKind::Keyword(kw::ARRAY) => self.array()?,
            TokenKind::Keyword(kw::RECORD) => self.record(name)?,
            _ => return self.unsupported(),
        };
        self.expect_punct(";")?;
        Ok(DeclarationKind::Type(name, kind))
    }

    fn array(&mut self) -> Result<TypeKind> {
        self.advance();
        self.expect_punct("(")?;
        let free = self.token_after_mark_is_box();
        let index = if free {
            let mark = self.mark()?;
            self.expect_keyword(kw::RANGE)?;
            self.expect_punct("<>")?;
            ArrayIndex::Free(mark)
        } else {
            ArrayIndex::Range(self.choice()?)
        };
        if self.is_punct(0, ",") {
            return self.fail("arrays with several dimensions are not supported");
        }
        self.expect_punct(")")?;
        self.expect_keyword(kw::OF)?;
        Ok(TypeKind::Array { index, element: self.subtype()? })
    }

    /// Whether `<>` stands before the next parenthesis or comma.
    fn token_after_mark_is_box(&self) -> bool {
        (0..).map(|ahead| self.token(ahead).kind).find_map(|kind| match kind {
            TokenKind::Punct("<>") => Some(true),
            TokenKind::Punct(")" | ",") | TokenKind::End => Some(false),
            _ => None,
        }) == Some(true)
    }

    fn record(&mut self, name: Symbol) -> Result<TypeKind> {
        self.advance();
        let mut fields = Vec::new();
        while !self.take_keyword(kw::END) {
            let names = self.names()?;
            self.expect_punct(":")?;
            fields.push((names, self.subtype()?));
            self.expect_punct(";")?;
        }
        self.expect_keyword(kw::RECORD)?;
        let span = self.span();
        if self.take_name().is_some_and(|found| found != name) {
            return Err(Diagnostic::error(span, "this is not the name at the start"));
        }
        Ok(TypeKind::Record(fields))
    }

    fn objects(&mut self, keyword: Symbol) -> Result<DeclarationKind> {
        self.advance();
        let class = match keyword {
            kw::CONSTANT => Class::Constant,
            kw::SIGNAL => Class::Signal,
            _ => Class::Variable,
        };
        let names = self.names()?;
        self.expect_punct(":")?;
        let subtype = self.subtype()?;
        let value = if self.take_punct(":=") { Some(self.expression()?) } else { None };
        self.expect_punct(";")?;
        Ok(DeclarationKind::Object { class, names, subtype, value })
    }

    fn alias(&mut self) -> Result<DeclarationKind> {
        self.advance();
        let name = self.expect_name()?;
        let subtype = if self.take_punct(":") { Some(self.subtype()?) } else { None };
        self.expect_keyword(kw::IS)?;
        let value = self.name()?;
        self.expect_punct(";")?;
        Ok(DeclarationKind::Alias { name, subtype, value })
    }

    fn component(&mut self) -> Result<DeclarationKind> {
        self.advance();
        let name = self.expect_name()?;
        self.take_keyword(kw::IS);
        let (generics, ports) = self.generics_and_ports()?;
        self.expect_keyword(kw::END)?;
        self.end_of(Some(kw::COMPONENT), Some(name))?;
        Ok(DeclarationKind::Component(Component { name, generics, ports }))
    }

    pub(super) fn generics_and_ports(&mut self) -> Result<(Vec<Interface>, Vec<Interface>)> {
        let mut lists = [Vec::new(), Vec::new()];
        for (list, keyword) in lists.iter_mut().zip([kw::GENERIC, kw::PORT]) {
            if self.take_keyword(keyword) {
                *list = self.interfaces()?;
                self.expect_punct(";")?;
            }
        }
        let [generics, ports] = lists;
        Ok((generics, ports))
    }

    /// `(a, b : in std_logic; c : out std_logic)`
    fn interfaces(&mut self) -> Result<Vec<Interface>> {
        self.expect_punct("(")?;
        let mut out = Vec::new();
        loop {
            self.interface(&mut out)?;
            if !self.take_punct(";") {
                break;
            }
        }
        self.expect_punct(")")?;
        Ok(out)
    }

    fn interface(&mut self, out: &mut Vec<Interface>) -> Result<()> {
        let classes = [
            (kw::CONSTANT, Class::Constant),
            (kw::SIGNAL, Class::Signal),
            (kw::VARIABLE, Class::Variable),
        ];
        let class = classes.iter().find(|(keyword, _)| self.take_keyword(*keyword));
        if matches!(self.kind(), TokenKind::Keyword(_)) {
            return self.unsupported();
        }
        let names = self.names()?;
        self.expect_punct(":")?;
        let modes = [
            (kw::IN, Mode::In),
            (kw::OUT, Mode::Out),
            (kw::INOUT, Mode::Inout),
            (kw::BUFFER, Mode::Out),
        ];
        let mode = modes.iter().find(|(keyword, _)| self.take_keyword(*keyword));
        let subtype = Rc::new(self.subtype()?);
        let default = if self.take_punct(":=") { Some(Rc::new(self.expression()?)) } else { None };
        out.extend(names.into_iter().map(|(name, span)| Interface {
            class: class.map(|(_, class)| *class),
            name,
            mode: mode.map(|(_, mode)| *mode),
            subtype: subtype.clone(),
            default: default.clone(),
            span,
        }));
        Ok(())
    }

    fn routine(&mut self) -> Result<Routine> {
        let pure = self.take_keyword(kw::PURE) || self.take_keyword(kw::IMPURE);
        let function = pure || self.is_keyword(kw::FUNCTION);
        let keyword = if function { kw::FUNCTION } else { kw::PROCEDURE };
        self.expect_keyword(keyword)?;
        if matches!(self.kind(), TokenKind::Text(_)) {
            return self.fail("operators cannot be overloaded yet");
        }
        let name = self.expect_name()?;
        if self.is_keyword(kw::GENERIC) {
            return self.unsupported();
        }
        let parameters = if self.is_punct(0, "(") { self.interfaces()? } else { Vec::new() };
        let result = if function {
            self.expect_keyword(kw::RETURN)?;
            Some(self.subtype()?)
        } else {
            None
        };
        let body = if self.take_keyword(kw::IS) {
            let declarations = self.declarations()?;
            self.expect_keyword(kw::BEGIN)?;
            let statements = self.statements()?;
            self.expect_keyword(kw::END)?;
            self.end_of(Some(keyword), Some(name))?;
            Some(RoutineBody { declarations, statements })
        } else {
            self.expect_punct(";")?;
            None
        };
        Ok(Routine { name, parameters, result, body })
    }

    /// A call as a statement: only a name, perhaps with arguments.
    pub(super) fn is_call(kind: &ExprKind) -> bool {
        match kind {
            ExprKind::Name(_) | ExprKind::Member(..) => true,
            ExprKind::Apply(base, _) => Self::is_call(&base.kind),
            _ => false,
        }
    }
}
