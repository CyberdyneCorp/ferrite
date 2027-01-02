//! Modules and their ports.

use ferrite_base::{Diagnostic, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    DataType, Declaration, Design, ExprKind, Item, ItemKind, ModuleTree, PackageTree, PortDirection,
};
use super::{Parser, Result};

impl Parser<'_> {
    /// Reads a module, a package or an item that stands outside of both.
    pub(super) fn design_unit(&mut self, design: &mut Design) -> Result<()> {
        self.attributes()?;
        match self.kind() {
            TokenKind::Directive(kind) => {
                self.advance();
                self.implicit_wires = self.names.name(kind) != "none";
                Ok(())
            }
            TokenKind::Keyword(kw::MODULE | kw::MACROMODULE) => {
                let module = self.module()?;
                design.modules.push(module);
                Ok(())
            }
            TokenKind::Keyword(kw::PACKAGE) => {
                let package = self.package()?;
                design.packages.push(package);
                Ok(())
            }
            TokenKind::End => Ok(()),
            TokenKind::Punct(_) if self.take_punct(";") => Ok(()),
            TokenKind::Keyword(kw::PRIMITIVE) => {
                Err(Diagnostic::error(self.span(), "user-defined primitives are not supported"))
            }
            TokenKind::Keyword(
                keyword @ (kw::INTERFACE | kw::PROGRAM | kw::CLASS | kw::CHECKER | kw::BIND),
            ) => {
                let message = format!("`{}` is not supported", self.names.name(keyword));
                Err(Diagnostic::error(self.span(), message))
            }
            TokenKind::Keyword(kw::TIMEUNIT | kw::TIMEPRECISION) => self.skip_time(),
            TokenKind::Keyword(
                kw::TYPEDEF | kw::IMPORT | kw::PARAMETER | kw::LOCALPARAM | kw::FUNCTION | kw::TASK,
            ) => self.item(&mut design.items),
            _ => self.unexpected("`module`"),
        }
    }

    /// Skips the unit of time, which has no effect on hardware.
    pub(super) fn skip_time(&mut self) -> Result<()> {
        while !self.is_punct(0, ";") && !matches!(self.kind(), TokenKind::End) {
            self.advance();
        }
        self.expect_punct(";")
    }

    fn package(&mut self) -> Result<PackageTree> {
        self.advance();
        self.take_keyword(kw::AUTOMATIC);
        let (name, span) = (self.expect_name()?, self.last_span());
        self.expect_punct(";")?;
        let items = self.items_up_to(kw::ENDPACKAGE)?;
        Ok(PackageTree { name, span, items })
    }

    /// All items up to a keyword and the name behind it.
    fn items_up_to(&mut self, end: Symbol) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        while !self.take_keyword(end) {
            if matches!(self.kind(), TokenKind::End) {
                let end = format!("`{}`", self.names.name(end));
                return self.unexpected(&end);
            }
            if self.gave_up() {
                return Ok(items);
            }
            self.item_or_skip(&mut items);
        }
        self.end_label()?;
        Ok(items)
    }

    fn module(&mut self) -> Result<ModuleTree> {
        self.advance();
        if !self.take_keyword(kw::AUTOMATIC) {
            self.take_keyword(kw::STATIC);
        }
        let span = self.span();
        let name = self.expect_name()?;
        let (mut ports, mut items) = (Vec::new(), Vec::new());
        while self.is_keyword(kw::IMPORT) {
            self.import(&mut items)?;
        }
        if self.take_punct("#") {
            self.expect_punct("(")?;
            self.parameter_ports(&mut items)?;
        }
        if self.take_punct("(") && !self.take_punct(")") {
            self.attributes()?;
            if matches!(self.kind(), TokenKind::Name(_)) && !self.is_named_type(0) {
                ports = self.list(|parser| Ok((parser.expect_name()?, parser.last_span())))?;
            } else {
                self.port_declarations(&mut ports, &mut items)?;
            }
            self.expect_punct(")")?;
        }
        self.expect_punct(";")?;
        let implicit_wires = self.implicit_wires;
        items.extend(self.items_up_to(kw::ENDMODULE)?);
        let port_names = ports.iter().map(|&(name, span)| self.expr(span, ExprKind::Name(name)));
        let port_names = port_names.collect::<Result<_>>()?;
        Ok(ModuleTree { name, span, ports, port_names, items, implicit_wires })
    }

    fn parameter_ports(&mut self, items: &mut Vec<Item>) -> Result<()> {
        if self.take_punct(")") {
            return Ok(());
        }
        let mut local = false;
        loop {
            if matches!(self.kind(), TokenKind::Keyword(kw::PARAMETER | kw::LOCALPARAM)) {
                local = self.is_keyword(kw::LOCALPARAM);
                self.advance();
            }
            self.parameter_list(local, items)?;
            if !self.take_punct(",") {
                return self.expect_punct(")");
            }
        }
    }

    /// Ports that are declared in the list itself.
    fn port_declarations(
        &mut self,
        ports: &mut Vec<(Symbol, ferrite_base::Span)>,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        let mut last = None;
        loop {
            self.attributes()?;
            let start = self.span();
            let Some(direction) = self.direction().or(last) else {
                return self.unexpected("`input` or `output`");
            };
            last = Some(direction);
            let (variable, data_type) = self.port_type()?;
            let names = self.port_names()?;
            ports.extend(names.iter().map(|name| (name.name, name.span)));
            let kind = ItemKind::Declaration(Declaration {
                direction: Some(direction),
                variable,
                supply: None,
                data_type,
                any_on_collision: false,
                automatic: false,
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
        } else if self.take_keyword(kw::REG) || self.take_keyword(kw::VAR) {
            variable = Some(true);
        }
        if !self.take_keyword(kw::VECTORED) {
            self.take_keyword(kw::SCALARED);
        }
        if variable.is_none() && self.is_type() {
            variable = Some(true);
        }
        Ok((variable, self.optional_type()?))
    }

    /// A type if there is one, and otherwise only a sign and ranges.
    pub(super) fn optional_type(&mut self) -> Result<DataType> {
        if matches!(self.kind(), TokenKind::Name(_)) && !self.is_type() {
            return Ok(DataType::default());
        }
        self.data_type()
    }
}
