//! Items of a module.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    Connection, DataType, Declaration, Declarator, ExprKind, Gate, GenerateBlock, Instance, Item,
    ItemKind, Parameter, PortDirection, Routine, Sensitivity, TypeKind,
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
                    kw::ENDMODULE
                    | kw::ENDPACKAGE
                    | kw::ALWAYS
                    | kw::ALWAYS_COMB
                    | kw::ALWAYS_FF
                    | kw::INITIAL
                    | kw::ASSIGN
                    | kw::FUNCTION
                    | kw::TASK,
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
            TokenKind::Name(_) if self.is_punct(1, ":") => {
                // The label of an assertion.
                self.advance();
                self.advance();
                return self.item(items);
            }
            TokenKind::Name(_) if self.is_instance() => return self.instances(items),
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
            TokenKind::Keyword(kw::ALWAYS | kw::ALWAYS_COMB | kw::ALWAYS_FF | kw::ALWAYS_LATCH) => {
                self.process()?
            }
            TokenKind::System(_)
            | TokenKind::Keyword(
                kw::TYPEDEF
                | kw::IMPORT
                | kw::EXPORT
                | kw::ASSERT
                | kw::ASSUME
                | kw::COVER
                | kw::RESTRICT
                | kw::PROPERTY
                | kw::SEQUENCE
                | kw::FINAL,
            ) => return self.system_item(items),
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

    fn process(&mut self) -> Result<ItemKind> {
        let start = self.span();
        if self.take_keyword(kw::ALWAYS_LATCH) {
            return Err(Diagnostic::error(start, "latches are not supported"));
        }
        if self.take_keyword(kw::ALWAYS_COMB) {
            return Ok(ItemKind::Always(Sensitivity::Any, self.statement()?));
        }
        let clocked = self.is_keyword(kw::ALWAYS_FF);
        self.advance();
        let sensitivity = self.sensitivity()?;
        if clocked && matches!(sensitivity, Sensitivity::Any) {
            return Err(Diagnostic::error(start, "`always_ff` needs the edge of a clock"));
        }
        Ok(ItemKind::Always(sensitivity, self.statement()?))
    }

    /// Items that only SystemVerilog has.
    pub(super) fn system_item(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::System(task) => self.message(task)?,
            TokenKind::Keyword(kw::TYPEDEF) => self.type_definition()?,
            TokenKind::Keyword(kw::IMPORT | kw::EXPORT) => return self.import(items),
            TokenKind::Keyword(kw::PROPERTY) => return self.skip_to_end(kw::ENDPROPERTY),
            TokenKind::Keyword(kw::SEQUENCE) => return self.skip_to_end(kw::ENDSEQUENCE),
            TokenKind::Keyword(kw::FINAL) => {
                // It runs when a simulation ends.
                self.advance();
                return self.statement().map(|_| ());
            }
            _ => return self.skip_assertion(),
        };
        items.push(Item { kind, span: start.to(self.last_span()) });
        Ok(())
    }

    fn skip_to_end(&mut self, end: Symbol) -> Result<()> {
        self.skip_to(&[end]);
        self.expect_keyword(end)?;
        self.end_label().map(|_| ())
    }

    /// `$error("text");` and others in place of an item.
    fn message(&mut self, task: Symbol) -> Result<ItemKind> {
        let name = self.names.name(task);
        if !["$fatal", "$error", "$warning", "$info"].contains(&name) {
            let message = format!("`{name}` is not supported here for synthesis");
            return Err(Diagnostic::error(self.span(), message));
        }
        self.advance();
        let first = (0..4).find_map(|ahead| match self.token(ahead).kind {
            TokenKind::Text(text) => Some(self.names.name(text).to_owned()),
            _ => None,
        });
        self.skip_arguments()?;
        self.expect_punct(";")?;
        Ok(ItemKind::Message(task, first.unwrap_or_default()))
    }

    pub(super) fn declaration(&mut self) -> Result<Item> {
        let start = self.span();
        let mut automatic = false;
        loop {
            automatic |= self.is_keyword(kw::AUTOMATIC);
            if ![kw::CONST, kw::STATIC, kw::AUTOMATIC].iter().any(|&word| self.take_keyword(word)) {
                break;
            }
        }
        let direction = self.direction();
        let supply = match self.kind() {
            TokenKind::Keyword(kw::SUPPLY0) => Some(false),
            TokenKind::Keyword(kw::SUPPLY1) => Some(true),
            _ => None,
        };
        if supply.is_none() && direction.is_none() && !self.starts_variable() {
            if let TokenKind::Keyword(keyword) = self.kind() {
                let message =
                    format!("`{}` is not supported for synthesis", self.names.name(keyword));
                return Err(Diagnostic::error(start, message));
            }
            return self.unexpected("a declaration");
        }
        let (variable, data_type) = if supply.is_some() {
            self.advance();
            (Some(false), self.optional_type()?)
        } else {
            self.port_type()?
        };
        self.skip_delay()?;
        let names = self.list(Self::declarator)?;
        self.expect_punct(";")?;
        let any_on_collision = false;
        let declaration = Declaration {
            direction,
            variable,
            supply,
            data_type,
            any_on_collision,
            automatic,
            names,
        };
        let span = start.to(self.last_span());
        Ok(Item { kind: ItemKind::Declaration(declaration), span })
    }

    /// Whether a declaration without a direction starts here.
    fn starts_variable(&self) -> bool {
        let words = [kw::WIRE, kw::TRI, kw::UWIRE, kw::REG, kw::VAR];
        self.is_type() || words.iter().any(|&word| self.is_keyword(word))
    }

    pub(super) fn declarator(&mut self) -> Result<Declarator> {
        let span = self.span();
        let name = self.expect_name()?;
        let dimensions = self.dimensions()?;
        let value = if self.take_punct("=") { Some(self.expression()?) } else { None };
        Ok(Declarator { name, span, dimensions, value })
    }

    pub(super) fn parameter_item(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let local = self.is_keyword(kw::LOCALPARAM);
        self.advance();
        self.parameter_list(local, items)?;
        self.expect_punct(";")
    }

    /// Parameters after the keyword, up to one that brings its own. A type holds for all that
    /// follow without one.
    pub(super) fn parameter_list(&mut self, local: bool, items: &mut Vec<Item>) -> Result<()> {
        let types = self.take_keyword(kw::TYPE);
        let mut data_type = None;
        loop {
            if types {
                let span = self.span();
                let name = self.expect_name()?;
                self.expect_punct("=")?;
                let kind = ItemKind::TypeParameter { local, name, value: self.data_type()? };
                items.push(Item { kind, span });
            } else {
                data_type = self.parameter_type()?.or(data_type);
                self.parameter(local, data_type.clone(), items)?;
            }
            let own = matches!(
                self.token(1).kind,
                TokenKind::Keyword(kw::PARAMETER | kw::LOCALPARAM | kw::TYPE)
            );
            if own || !self.take_punct(",") {
                return Ok(());
            }
        }
    }

    fn parameter_type(&mut self) -> Result<Option<DataType>> {
        if matches!(self.kind(), TokenKind::Keyword(kw::REAL | kw::REALTIME)) {
            return Err(Diagnostic::error(self.span(), "real numbers cannot be synthesized"));
        }
        let data_type = self.optional_type()?;
        let given = !matches!(data_type.kind, TypeKind::Implicit)
            || data_type.signed.is_some()
            || !data_type.ranges.is_empty();
        Ok(given.then_some(data_type))
    }

    fn parameter(
        &mut self,
        local: bool,
        data_type: Option<DataType>,
        items: &mut Vec<Item>,
    ) -> Result<()> {
        let span = self.span();
        let name = self.expect_name()?;
        let dimensions = self.dimensions()?;
        self.expect_punct("=")?;
        let value = self.expression()?;
        let parameter = Parameter { local, name, span, data_type, dimensions, value };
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

    /// Whether an instance starts here, and not a declaration with the name of a type.
    fn is_instance(&self) -> bool {
        self.is_punct(1, "#") || self.is_punct(self.after_brackets(2), "(") || !self.is_type()
    }

    fn instances(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let module = self.expect_name()?;
        let parameters = if self.take_punct("#") { self.connections()? } else { Vec::new() };
        loop {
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
            let (ports, wildcard) = self.connection_list()?;
            let parameters = parameters.clone();
            let instance = Instance { module, name, parameters, ports, wildcard };
            let span = start.to(self.last_span());
            items.push(Item { kind: ItemKind::Instance(instance), span });
            if !self.take_punct(",") {
                return self.expect_punct(";");
            }
        }
    }

    pub(super) fn connections(&mut self) -> Result<Vec<Connection>> {
        let start = self.span();
        let (list, wildcard) = self.connection_list()?;
        if wildcard {
            return Err(Diagnostic::error(start, "`.*` is only for the ports of an instance"));
        }
        Ok(list)
    }

    /// Connections, and whether `.*` is one of them.
    fn connection_list(&mut self) -> Result<(Vec<Connection>, bool)> {
        self.expect_punct("(")?;
        let (mut list, mut wildcard) = (Vec::new(), false);
        if self.take_punct(")") {
            return Ok((list, wildcard));
        }
        loop {
            if self.is_punct(0, ".") && self.is_punct(1, "*") {
                self.advance();
                self.advance();
                wildcard = true;
            } else {
                list.push(self.connection()?);
            }
            if !self.take_punct(",") {
                self.expect_punct(")")?;
                return Ok((list, wildcard));
            }
        }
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
        if self.is_punct(0, ",") || self.is_punct(0, ")") {
            // The signal has the same name.
            let value = self.expr(self.last_span(), ExprKind::Name(name))?;
            return Ok((Some(name), Some(value), start));
        }
        self.expect_punct("(")?;
        let value = if self.is_punct(0, ")") { None } else { Some(self.expression()?) };
        self.expect_punct(")")?;
        Ok((Some(name), value, start.to(self.last_span())))
    }

    pub(super) fn routine(&mut self, function: bool) -> Result<ItemKind> {
        self.advance();
        if !self.take_keyword(kw::AUTOMATIC) {
            self.take_keyword(kw::STATIC);
        }
        let void = self.take_keyword(kw::VOID);
        let result = if function && !void { Some(self.optional_type()?) } else { None };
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
        self.end_label()?;
        Ok(ItemKind::Routine(Routine { name, result, items, body }))
    }

    fn routine_ports(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let mut direction = PortDirection::Input;
        loop {
            let start = self.span();
            direction = self.direction().unwrap_or(direction);
            let (_, data_type) = self.port_type()?;
            let kind = ItemKind::Declaration(Declaration {
                direction: Some(direction),
                variable: Some(true),
                supply: None,
                data_type,
                any_on_collision: false,
                automatic: true,
                names: self.port_names()?,
            });
            items.push(Item { kind, span: start.to(self.last_span()) });
            if !self.take_punct(",") {
                return self.expect_punct(")");
            }
        }
    }

    /// The names that share the type before them, up to a comma with a new one behind it.
    pub(super) fn port_names(&mut self) -> Result<Vec<Declarator>> {
        let mut names = vec![self.declarator()?];
        while self.is_punct(0, ",")
            && matches!(self.token(1).kind, TokenKind::Name(_))
            && !self.is_named_type(1)
        {
            self.advance();
            names.push(self.declarator()?);
        }
        Ok(names)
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
        self.end_label()?;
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
        let before = self.count_operator();
        self.expect_same(variable, span)?;
        let name = self.expr(span, ExprKind::Name(variable))?;
        let step = match before {
            Some(op) => self.counted(name, op)?,
            None => self.step_value(name)?,
        };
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
