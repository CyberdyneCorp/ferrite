//! What runs side by side: processes, instances and generated blocks.

use ferrite_base::Symbol;

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    Association, Body, Instance, Item, ItemKind, Sensitivity, Stmt, StmtKind,
};
use super::{Parser, Result};

impl Parser<'_> {
    /// Items up to a word that ends them.
    pub(super) fn items(&mut self) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        while !self.is_one_of(&[kw::END, kw::ELSIF, kw::ELSE, kw::WHEN]) {
            out.extend(self.nested(Self::item)?);
        }
        Ok(out)
    }

    /// Returns `None` for what has no effect.
    fn item(&mut self) -> Result<Option<Item>> {
        let start = self.span();
        let label = self.label();
        self.take_keyword(kw::POSTPONED);
        let kind = match self.kind() {
            TokenKind::Keyword(kw::PROCESS) => self.process(label)?,
            TokenKind::Keyword(kw::FOR) => self.generate_for(label)?,
            TokenKind::Keyword(kw::IF) => self.generate_if(label)?,
            TokenKind::Keyword(kw::CASE) => self.generate_case(label)?,
            TokenKind::Keyword(kw::BLOCK) => self.block(label)?,
            TokenKind::Keyword(kw::ASSERT) => {
                self.assertion()?;
                return Ok(None);
            }
            TokenKind::Keyword(kw::ENTITY | kw::COMPONENT | kw::CONFIGURATION) => {
                self.instance()?
            }
            TokenKind::Keyword(kw::WITH) => alone(self.selected(start)?),
            TokenKind::Name(_) if label.is_some() && self.is_component() => self.instance()?,
            _ => alone(self.assignment_or_call(start)?),
        };
        Ok(Some(Item { label, kind, span: self.span_from(start) }))
    }

    /// Whether a component follows, and not an assignment or a call.
    fn is_component(&self) -> bool {
        let mut ahead = 1;
        while self.is_punct(ahead, ".") {
            ahead += 2;
        }
        matches!(self.token(ahead).kind, TokenKind::Keyword(kw::GENERIC | kw::PORT))
            || self.is_punct(ahead, ";")
    }

    fn need_label(&self, label: Option<Symbol>) -> Result<()> {
        if label.is_some() { Ok(()) } else { self.fail("this needs a label") }
    }

    fn process(&mut self, label: Option<Symbol>) -> Result<ItemKind> {
        self.advance();
        let sensitivity = if self.take_punct("(") {
            let found = if self.take_keyword(kw::ALL) {
                Sensitivity::All
            } else {
                Sensitivity::List(self.list(",", Self::name)?)
            };
            self.expect_punct(")")?;
            found
        } else {
            Sensitivity::None
        };
        self.take_keyword(kw::IS);
        let declarations = self.declarations()?;
        self.expect_keyword(kw::BEGIN)?;
        let body = self.statements()?;
        self.expect_keyword(kw::END)?;
        self.take_keyword(kw::POSTPONED);
        self.expect_keyword(kw::PROCESS)?;
        self.end_of(None, label)?;
        Ok(ItemKind::Process { sensitivity, declarations, body })
    }

    fn instance(&mut self) -> Result<ItemKind> {
        if self.is_keyword(kw::CONFIGURATION) {
            return self.unsupported();
        }
        let direct = self.take_keyword(kw::ENTITY);
        if !direct {
            self.take_keyword(kw::COMPONENT);
        }
        let unit = self.mark()?;
        let mut architecture = None;
        if direct && self.take_punct("(") {
            architecture = Some(self.expect_name()?);
            self.expect_punct(")")?;
        }
        let generics = self.map(kw::GENERIC)?;
        let ports = self.map(kw::PORT)?;
        self.expect_punct(";")?;
        Ok(ItemKind::Instance(Instance { unit, direct, architecture, generics, ports }))
    }

    fn map(&mut self, keyword: Symbol) -> Result<Vec<Association>> {
        if !self.take_keyword(keyword) {
            return Ok(Vec::new());
        }
        self.expect_keyword(kw::MAP)?;
        self.associations()
    }

    fn generate_for(&mut self, label: Option<Symbol>) -> Result<ItemKind> {
        self.need_label(label)?;
        self.advance();
        let name = self.expect_name()?;
        self.expect_keyword(kw::IN)?;
        let range = self.choice()?;
        self.expect_keyword(kw::GENERATE)?;
        let body = self.generate_body(None)?;
        self.end_generate(label)?;
        Ok(ItemKind::GenerateFor { name, range, body })
    }

    fn generate_if(&mut self, label: Option<Symbol>) -> Result<ItemKind> {
        self.need_label(label)?;
        self.advance();
        let mut arms = Vec::new();
        loop {
            let name = self.label();
            let condition = Some(self.expression()?);
            self.expect_keyword(kw::GENERATE)?;
            arms.push((condition, self.generate_body(name)?));
            if !self.take_keyword(kw::ELSIF) {
                break;
            }
        }
        if self.take_keyword(kw::ELSE) {
            let name = self.label();
            self.expect_keyword(kw::GENERATE)?;
            arms.push((None, self.generate_body(name)?));
        }
        self.end_generate(label)?;
        Ok(ItemKind::GenerateIf(arms))
    }

    fn generate_case(&mut self, label: Option<Symbol>) -> Result<ItemKind> {
        self.need_label(label)?;
        self.advance();
        let subject = self.expression()?;
        self.expect_keyword(kw::GENERATE)?;
        let mut arms = Vec::new();
        while self.take_keyword(kw::WHEN) {
            let name = self.label();
            let choices = self.choices()?;
            self.expect_punct("=>")?;
            arms.push((choices, self.generate_body(name)?));
        }
        self.end_generate(label)?;
        Ok(ItemKind::GenerateCase { subject, arms })
    }

    fn end_generate(&mut self, label: Option<Symbol>) -> Result<()> {
        self.expect_keyword(kw::END)?;
        self.expect_keyword(kw::GENERATE)?;
        self.end_of(None, label)
    }

    /// Declarations are only there if `begin` follows. An `end;` of its own may close the body.
    fn generate_body(&mut self, label: Option<Symbol>) -> Result<Body> {
        let starts = [
            kw::SIGNAL,
            kw::CONSTANT,
            kw::TYPE,
            kw::SUBTYPE,
            kw::ATTRIBUTE,
            kw::ALIAS,
            kw::COMPONENT,
            kw::FUNCTION,
            kw::PROCEDURE,
            kw::PURE,
            kw::IMPURE,
            kw::USE,
            kw::SHARED,
            kw::BEGIN,
        ];
        let declarations = if self.is_one_of(&starts) { self.declarations()? } else { Vec::new() };
        let began = self.take_keyword(kw::BEGIN);
        if !declarations.is_empty() && !began {
            return self.unexpected("`begin`");
        }
        let items = self.items()?;
        let next = self.token(1).kind;
        if self.is_keyword(kw::END) && next != TokenKind::Keyword(kw::GENERATE) {
            self.advance();
            self.end_of(None, label)?;
        }
        Ok(Body { declarations, items })
    }

    fn block(&mut self, label: Option<Symbol>) -> Result<ItemKind> {
        self.need_label(label)?;
        self.advance();
        if self.is_punct(0, "(") || self.is_one_of(&[kw::GENERIC, kw::PORT]) {
            return self.unsupported();
        }
        self.take_keyword(kw::IS);
        let declarations = self.declarations()?;
        self.expect_keyword(kw::BEGIN)?;
        let items = self.items()?;
        self.expect_keyword(kw::END)?;
        self.expect_keyword(kw::BLOCK)?;
        self.end_of(None, label)?;
        Ok(ItemKind::Block(Body { declarations, items }))
    }
}

/// A statement outside of a process runs whenever one of its signals changes.
fn alone(stmt: Stmt) -> ItemKind {
    let body = match stmt.kind {
        StmtKind::Null => Vec::new(),
        _ => vec![stmt],
    };
    ItemKind::Process { sensitivity: Sensitivity::All, declarations: Vec::new(), body }
}
