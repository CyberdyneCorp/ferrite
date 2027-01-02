//! Modules and their ports.

use ferrite_base::{Diagnostic, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    DataType, Declaration, Declarator, Item, ItemKind, ModuleTree, PortDirection,
};
use super::{Parser, Result};

impl Parser<'_> {
    /// A module, or `None` for something outside of modules that has no effect.
    pub(super) fn design_unit(&mut self) -> Result<Option<ModuleTree>> {
        self.attributes()?;
        match self.kind() {
            TokenKind::Directive(kind) => {
                self.advance();
                self.implicit_wires = self.names.name(kind) != "none";
                Ok(None)
            }
            TokenKind::Keyword(kw::MODULE | kw::MACROMODULE) => self.module().map(Some),
            TokenKind::End => Ok(None),
            TokenKind::Keyword(kw::PRIMITIVE) => {
                Err(Diagnostic::error(self.span(), "user-defined primitives are not supported"))
            }
            _ => self.unexpected("`module`"),
        }
    }

    fn module(&mut self) -> Result<ModuleTree> {
        self.advance();
        let span = self.span();
        let name = self.expect_name()?;
        let (mut ports, mut items) = (Vec::new(), Vec::new());
        if self.take_punct("#") {
            self.expect_punct("(")?;
            self.parameter_ports(&mut items)?;
        }
        if self.take_punct("(") && !self.take_punct(")") {
            self.attributes()?;
            if matches!(self.kind(), TokenKind::Name(_)) {
                ports = self.list(|parser| Ok((parser.expect_name()?, parser.last_span())))?;
            } else {
                self.port_declarations(&mut ports, &mut items)?;
            }
            self.expect_punct(")")?;
        }
        self.expect_punct(";")?;
        let implicit_wires = self.implicit_wires;
        while !self.take_keyword(kw::ENDMODULE) {
            if matches!(self.kind(), TokenKind::End) {
                return self.unexpected("`endmodule`");
            }
            if self.gave_up() {
                break;
            }
            self.item_or_skip(&mut items);
        }
        Ok(ModuleTree { name, span, ports, items, implicit_wires })
    }

    fn parameter_ports(&mut self, items: &mut Vec<Item>) -> Result<()> {
        if self.take_punct(")") {
            return Ok(());
        }
        loop {
            let local = self.is_keyword(kw::LOCALPARAM);
            if !self.take_keyword(kw::LOCALPARAM) {
                self.expect_keyword(kw::PARAMETER)?;
            }
            let data_type = self.parameter_type()?;
            self.parameter(local, data_type, items)?;
            // The next parameter either shares the keyword or brings its own.
            while self.take_punct(",") {
                if matches!(self.kind(), TokenKind::Keyword(kw::PARAMETER | kw::LOCALPARAM)) {
                    break;
                }
                let data_type = self.parameter_type()?;
                self.parameter(local, data_type, items)?;
            }
            if self.take_punct(")") {
                return Ok(());
            }
            if !self.is_keyword(kw::PARAMETER) && !self.is_keyword(kw::LOCALPARAM) {
                return self.unexpected("`)`");
            }
        }
    }

    /// Ports that are declared in the list itself.
    fn port_declarations(
        &mut self,
        ports: &mut Vec<(Symbol, ferrite_base::Span)>,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        loop {
            self.attributes()?;
            let start = self.span();
            let Some(direction) = self.direction() else {
                return self.unexpected("`input` or `output`");
            };
            let (variable, data_type) = self.port_type()?;
            let mut names = Vec::new();
            loop {
                let span = self.span();
                let name = self.expect_name()?;
                let value = if self.take_punct("=") { Some(self.expression()?) } else { None };
                ports.push((name, span));
                names.push(Declarator { name, span, dimensions: Vec::new(), value });
                // A comma is followed by another name or by another direction.
                if !(self.is_punct(0, ",") && matches!(self.token(1).kind, TokenKind::Name(_))) {
                    break;
                }
                self.advance();
            }
            let kind = ItemKind::Declaration(Declaration {
                direction: Some(direction),
                variable,
                supply: None,
                data_type,
                any_on_collision: false,
                names,
            });
            items.push(Item { kind, span: start.to(self.last_span()) });
            if !self.take_punct(",") {
                return Ok(());
            }
        }
    }

    pub(super) fn direction(&mut self) -> Option<PortDirection> {
        let direction = match self.kind() {
            TokenKind::Keyword(kw::INPUT) => PortDirection::Input,
            TokenKind::Keyword(kw::OUTPUT) => PortDirection::Output,
            TokenKind::Keyword(kw::INOUT) => PortDirection::Inout,
            _ => return None,
        };
        self.advance();
        Some(direction)
    }

    /// What stands between a direction and the name.
    pub(super) fn port_type(&mut self) -> Result<(Option<bool>, DataType)> {
        let mut variable = None;
        if self.take_keyword(kw::WIRE) || self.take_keyword(kw::TRI) || self.take_keyword(kw::UWIRE)
        {
            variable = Some(false);
        } else if self.take_keyword(kw::REG) {
            variable = Some(true);
        }
        if let Some(data_type) = self.integer_type() {
            return Ok((Some(true), data_type));
        }
        Ok((variable, self.vector_type()?))
    }

    pub(super) fn integer_type(&mut self) -> Option<DataType> {
        let (width, signed) = match self.kind() {
            TokenKind::Keyword(kw::INTEGER) => (32, true),
            TokenKind::Keyword(kw::TIME) => (64, false),
            _ => return None,
        };
        self.advance();
        Some(DataType { signed, range: None, integer: Some(width) })
    }

    pub(super) fn vector_type(&mut self) -> Result<DataType> {
        let signed = self.take_keyword(kw::SIGNED);
        let range = if self.is_punct(0, "[") { Some(self.range()?) } else { None };
        Ok(DataType { signed, range, integer: None })
    }
}
