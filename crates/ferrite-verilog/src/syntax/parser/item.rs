//! Items of a module.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    Connection, DataType, Declaration, Declarator, Gate, GenerateBlock, Instance, Item, ItemKind,
    Parameter, Routine,
};
use super::statement::is_target;
use super::{Parser, Result};

impl Parser<'_> {
    /// Reads an item. After a problem it continues behind the next semicolon.
    pub(super) fn item_or_skip(&mut self, items: &mut Vec<Item>) {
        let Err(problem) = self.item(items) else { return };
        self.problems.push(problem);
        // A procedure or routine has semicolons inside, so the next item is a better place.
        loop {
            match self.kind() {
                TokenKind::End
                | TokenKind::Keyword(
                    kw::ENDMODULE | kw::ALWAYS | kw::INITIAL | kw::ASSIGN | kw::FUNCTION | kw::TASK,
                ) => return,
                _ => self.advance(),
            }
        }
    }

    pub(super) fn item(&mut self, items: &mut Vec<Item>) -> Result<()> {
        self.nested(|parser| parser.item_inner(items))
    }

    fn item_inner(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let attributes = self.attributes()?;
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::Punct(_) if self.take_punct(";") => return Ok(()),
            TokenKind::Directive(_) => {
                return Err(Diagnostic::error(start, "this directive belongs outside of modules"));
            }
            TokenKind::Name(_) => return self.instances(items),
            TokenKind::Keyword(kw::PARAMETER | kw::LOCALPARAM) => {
                return self.parameter_item(items);
            }
            TokenKind::Keyword(kw::GENERATE) => {
                self.advance();
                while !self.take_keyword(kw::ENDGENERATE) {
                    self.item(items)?;
                }
                return Ok(());
            }
            TokenKind::Keyword(kw::ASSIGN) => return self.assigns(items),
            TokenKind::Keyword(
                kw::AND | kw::NAND | kw::OR | kw::NOR | kw::XOR | kw::XNOR | kw::BUF | kw::NOT,
            ) => return self.gates(items),
            TokenKind::Keyword(kw::SPECIFY) => {
                self.skip_to(&[kw::ENDSPECIFY]);
                return self.expect_keyword(kw::ENDSPECIFY);
            }
            TokenKind::Keyword(kw::ALWAYS) => {
                self.advance();
                ItemKind::Always(self.sensitivity()?, self.statement()?)
            }
            TokenKind::Keyword(kw::INITIAL) => {
                self.advance();
                ItemKind::Initial(self.statement()?)
            }
            TokenKind::Keyword(kw::GENVAR) => {
                self.advance();
                self.list(Self::expect_name)?;
                self.expect_punct(";")?;
                ItemKind::Genvar
            }
            TokenKind::Keyword(kw::FUNCTION) => self.routine(true)?,
            TokenKind::Keyword(kw::TASK) => self.routine(false)?,
            TokenKind::Keyword(kw::FOR) => self.generate_for()?,
            TokenKind::Keyword(kw::IF) => self.generate_if()?,
            TokenKind::Keyword(kw::CASE) => self.generate_case()?,
            TokenKind::Keyword(kw::BEGIN) => ItemKind::GenerateBlock(self.generate_block()?),
            _ => {
                let mut item = self.declaration()?;
                if let ItemKind::Declaration(declaration) = &mut item.kind {
                    declaration.any_on_collision = attributes.no_rw_check;
                }
                items.push(item);
                return Ok(());
            }
        };
        items.push(Item { kind, span: start.to(self.last_span()) });
        Ok(())
    }

    pub(super) fn declaration(&mut self) -> Result<Item> {
        let start = self.span();
        let direction = self.direction();
        let mut supply = None;
        let (variable, data_type) = if direction.is_some() {
            self.port_type()?
        } else if let Some(data_type) = self.integer_type() {
            (Some(true), data_type)
        } else {
            let variable = match self.kind() {
                TokenKind::Keyword(kw::WIRE | kw::TRI | kw::UWIRE) => false,
                TokenKind::Keyword(kw::REG) => true,
                TokenKind::Keyword(kw::SUPPLY0) => {
                    supply = Some(false);
                    false
                }
                TokenKind::Keyword(kw::SUPPLY1) => {
                    supply = Some(true);
                    false
                }
                TokenKind::Keyword(keyword) => {
                    let message =
                        format!("`{}` is not supported for synthesis", self.names.name(keyword));
                    return Err(Diagnostic::error(start, message));
                }
                _ => return self.unexpected("a declaration"),
            };
            self.advance();
            if !self.take_keyword(kw::VECTORED) {
                self.take_keyword(kw::SCALARED);
            }
            (Some(variable), self.vector_type()?)
        };
        self.skip_delay()?;
        let names = self.list(Self::declarator)?;
        self.expect_punct(";")?;
        let declaration =
            Declaration { direction, variable, supply, data_type, any_on_collision: false, names };
        let span = start.to(self.last_span());
        Ok(Item { kind: ItemKind::Declaration(declaration), span })
    }

    fn declarator(&mut self) -> Result<Declarator> {
        let span = self.span();
        let name = self.expect_name()?;
        let mut dimensions = Vec::new();
        while self.is_punct(0, "[") {
            dimensions.push(self.range()?);
        }
        let value = if self.take_punct("=") { Some(self.expression()?) } else { None };
        Ok(Declarator { name, span, dimensions, value })
    }

    pub(super) fn parameter_item(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let local = self.is_keyword(kw::LOCALPARAM);
        self.advance();
        let at = self.at;
        loop {
            // Each parameter needs its own copy of the type, so the type is read again.
            let next = std::mem::replace(&mut self.at, at);
            let data_type = self.parameter_type()?;
            self.at = self.at.max(next);
            self.parameter(local, data_type, items)?;
            if !self.take_punct(",") {
                return self.expect_punct(";");
            }
        }
    }

    pub(super) fn parameter_type(&mut self) -> Result<Option<DataType>> {
        if let Some(data_type) = self.integer_type() {
            return Ok(Some(data_type));
        }
        if matches!(self.kind(), TokenKind::Keyword(kw::REAL | kw::REALTIME)) {
            return Err(Diagnostic::error(self.span(), "real numbers cannot be synthesized"));
        }
        let data_type = self.vector_type()?;
        Ok((data_type.signed || data_type.range.is_some()).then_some(data_type))
    }

    pub(super) fn parameter(
        &mut self,
        local: bool,
        data_type: Option<DataType>,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        let span = self.span();
        let name = self.expect_name()?;
        self.expect_punct("=")?;
        let value = self.expression()?;
        let parameter = Parameter { local, name, span, data_type, value };
        items.push(Item { kind: ItemKind::Parameter(parameter), span });
        Ok(())
    }

    fn assigns(&mut self, items: &mut Vec<Item>) -> Result<()> {
        self.advance();
        self.skip_delay()?;
        loop {
            let start = self.span();
            let target = self.target()?;
            if !is_target(&target) {
                return Err(Diagnostic::error(target.span, "this cannot be assigned"));
            }
            self.expect_punct("=")?;
            let value = self.expression()?;
            let span = start.to(self.last_span());
            items.push(Item { kind: ItemKind::Assign(target, value), span });
            if !self.take_punct(",") {
                return self.expect_punct(";");
            }
        }
    }

    fn gates(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let TokenKind::Keyword(kind) = self.kind() else { return self.unexpected("a gate") };
        self.advance();
        self.skip_delay()?;
        loop {
            let start = self.span();
            self.take_name();
            if self.is_punct(0, "[") {
                return Err(Diagnostic::error(start, "arrays of gates are not supported"));
            }
            self.expect_punct("(")?;
            let terminals = self.list(Self::expression)?;
            self.expect_punct(")")?;
            let span = start.to(self.last_span());
            if terminals.len() < 2 || !is_target(&terminals[0]) {
                return Err(Diagnostic::error(span, "a gate needs an output and inputs"));
            }
            items.push(Item { kind: ItemKind::Gate(Gate { kind, terminals }), span });
            if !self.take_punct(",") {
                return self.expect_punct(";");
            }
        }
    }

    fn instances(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let module = self.expect_name()?;
        let at = self.at;
        loop {
            // As for parameters, each instance gets its own copy.
            let next = std::mem::replace(&mut self.at, at);
            let parameters = if self.take_punct("#") { self.connections()? } else { Vec::new() };
            self.at = self.at.max(next);
            let start = self.span();
            let name = match self.take_name() {
                Some(name) => name,
                None if self.is_punct(0, "(") => {
                    self.blocks += 1;
                    self.names.intern(&format!("unnamed${}", self.blocks))
                }
                None => return self.unexpected("the name of an instance"),
            };
            if self.is_punct(0, "[") {
                return Err(Diagnostic::error(start, "arrays of instances are not supported"));
            }
            let ports = self.connections()?;
            let instance = Instance { module, name, parameters, ports };
            let span = start.to(self.last_span());
            items.push(Item { kind: ItemKind::Instance(instance), span });
            if !self.take_punct(",") {
                return self.expect_punct(";");
            }
        }
    }

    fn connections(&mut self) -> Result<Vec<Connection>> {
        self.expect_punct("(")?;
        if self.take_punct(")") {
            return Ok(Vec::new());
        }
        let list = self.list(Self::connection)?;
        self.expect_punct(")")?;
        Ok(list)
    }

    fn connection(&mut self) -> Result<Connection> {
        self.attributes()?;
        let start = self.span();
        if !self.take_punct(".") {
            let empty = self.is_punct(0, ",") || self.is_punct(0, ")");
            let value = if empty { None } else { Some(self.expression()?) };
            return Ok((None, value, start));
        }
        let name = self.expect_name()?;
        self.expect_punct("(")?;
        let value = if self.is_punct(0, ")") { None } else { Some(self.expression()?) };
        self.expect_punct(")")?;
        Ok((Some(name), value, start.to(self.last_span())))
    }

    fn routine(&mut self, function: bool) -> Result<ItemKind> {
        self.advance();
        self.take_keyword(kw::AUTOMATIC);
        let result = if function {
            Some(match self.integer_type() {
                Some(data_type) => data_type,
                None => self.vector_type()?,
            })
        } else {
            None
        };
        let name = self.expect_name()?;
        let mut items = Vec::new();
        if self.take_punct("(") && !self.take_punct(")") {
            self.routine_ports(&mut items)?;
        }
        self.expect_punct(";")?;
        items.extend(self.local_declarations()?);
        let end = if function { kw::ENDFUNCTION } else { kw::ENDTASK };
        let mut body = Vec::new();
        while !self.take_keyword(end) {
            body.push(self.statement()?);
        }
        Ok(ItemKind::Routine(Routine { name, result, items, body }))
    }

    fn routine_ports(&mut self, items: &mut Vec<Item>) -> Result<()> {
        loop {
            let start = self.span();
            let Some(direction) = self.direction() else {
                return self.unexpected("`input` or `output`");
            };
            let (_, data_type) = self.port_type()?;
            let mut names = vec![self.declarator()?];
            while self.is_punct(0, ",") && matches!(self.token(1).kind, TokenKind::Name(_)) {
                self.advance();
                names.push(self.declarator()?);
            }
            let kind = ItemKind::Declaration(Declaration {
                direction: Some(direction),
                variable: Some(true),
                supply: None,
                data_type,
                any_on_collision: false,
                names,
            });
            items.push(Item { kind, span: start.to(self.last_span()) });
            if !self.take_punct(",") {
                return self.expect_punct(")");
            }
        }
    }

    fn generate_block(&mut self) -> Result<GenerateBlock> {
        let mut items = Vec::new();
        if !self.take_keyword(kw::BEGIN) {
            self.item(&mut items)?;
            return Ok(GenerateBlock { name: None, items });
        }
        let name = if self.take_punct(":") { Some(self.expect_name()?) } else { None };
        while !self.take_keyword(kw::END) {
            self.item(&mut items)?;
        }
        Ok(GenerateBlock { name, items })
    }

    fn generate_for(&mut self) -> Result<ItemKind> {
        self.advance();
        self.expect_punct("(")?;
        self.take_keyword(kw::GENVAR);
        let (variable, span) = (self.expect_name()?, self.last_span());
        self.expect_punct("=")?;
        let init = self.expression()?;
        self.expect_punct(";")?;
        let condition = self.expression()?;
        self.expect_punct(";")?;
        self.expect_same(variable, span)?;
        self.expect_punct("=")?;
        let step = self.expression()?;
        self.expect_punct(")")?;
        let body = self.generate_block()?;
        Ok(ItemKind::GenerateFor { variable, init, condition, step, body })
    }

    fn expect_same(&mut self, variable: Symbol, span: Span) -> Result<()> {
        if self.expect_name()? == variable {
            return Ok(());
        }
        Err(Diagnostic::error(span, "the loop must step the variable that it starts with"))
    }

    fn generate_if(&mut self) -> Result<ItemKind> {
        self.advance();
        let condition = self.parenthesized()?;
        let then = self.generate_block()?;
        let otherwise =
            if self.take_keyword(kw::ELSE) { Some(self.generate_block()?) } else { None };
        Ok(ItemKind::GenerateIf { condition, then, otherwise })
    }

    fn generate_case(&mut self) -> Result<ItemKind> {
        self.advance();
        let subject = self.parenthesized()?;
        let mut arms = Vec::new();
        while !self.take_keyword(kw::ENDCASE) {
            let patterns = self.case_patterns()?;
            arms.push((patterns, self.generate_block()?));
        }
        Ok(ItemKind::GenerateCase { subject, arms })
    }
}
