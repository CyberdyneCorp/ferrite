//! Processes that wait for the edge of a clock.

use ferrite_base::Span;
use ferrite_ir::{Array, AsyncReset, Register, RegisterId, Value};

use super::mask::Mask;
use super::process::{State, without_ends};
use super::{Drive, Elaborator, ObjectClass, Result, ScopeId, VariableId, error};
use crate::syntax::tree::{
    Association, Binary, Comparison, Expr, ExprKind, Logic, LogicKind, Stmt, StmtKind,
};

/// A condition that holds at an edge.
struct Edge<'a> {
    clock: &'a Expr,
    falling: bool,
    /// What else must hold.
    enables: Vec<&'a Expr>,
}

/// The parts of a process with a clock.
pub(super) struct Clocked<'a> {
    edge: Edge<'a>,
    /// Asynchronous resets, which come before the edge.
    resets: Vec<&'a (Expr, Vec<Stmt>)>,
    body: &'a [Stmt],
    /// Whether it begins with `wait until`.
    pub(super) waits: bool,
}

/// The clock and the reset of registers.
struct Control {
    clock: Value,
    falling: bool,
    /// One bit that is 1 during the asynchronous reset.
    reset: Option<Value>,
    span: Span,
}

impl<'a> Elaborator<'a> {
    /// Takes a process with a clock apart. `None` if it has none at its outermost level.
    pub(super) fn find_clock(&self, body: &'a [Stmt]) -> Result<Option<Clocked<'a>>> {
        if let [Stmt { kind: StmtKind::Wait(Some(condition)), span }, rest @ ..] = body {
            let Some(edge) = self.edge(condition) else {
                return error(*span, "`wait` is only supported for the edge of a clock");
            };
            return Ok(Some(Clocked { edge, resets: Vec::new(), body: rest, waits: true }));
        }
        // The edge may be in an `elsif`, or in an `if` inside of the `else`.
        let (mut resets, mut rest) = (Vec::new(), body);
        while let [Stmt { kind: StmtKind::If { arms, otherwise }, span }] = rest {
            let found =
                arms.iter().enumerate().find_map(|(at, (test, _))| Some((at, self.edge(test)?)));
            let Some((at, edge)) = found else {
                resets.extend(arms);
                rest = otherwise.as_deref().map(without_ends).unwrap_or_default();
                continue;
            };
            if at + 1 < arms.len() || otherwise.is_some() {
                return error(*span, "nothing can happen when there is no edge of the clock");
            }
            resets.extend(&arms[..at]);
            return Ok(Some(Clocked { edge, resets, body: &arms[at].1, waits: false }));
        }
        Ok(None)
    }

    /// Recognizes `rising_edge(clk)` and `clk'event and clk = '1'`, also joined with enables.
    fn edge(&self, condition: &'a Expr) -> Option<Edge<'a>> {
        let mut parts = Vec::new();
        let mut rest = condition;
        while let ExprKind::Binary(Binary::Logic(logic), sides) = &rest.kind
            && *logic == (Logic { kind: LogicKind::And, invert: false })
        {
            parts.push(&sides[1]);
            rest = &sides[0];
        }
        parts.push(rest);
        parts.reverse();
        for at in 0..parts.len() {
            if let Some((clock, falling)) = self.edge_call(parts[at]) {
                parts.remove(at);
                return Some(Edge { clock, falling, enables: parts });
            }
        }
        let event = parts.iter().position(|part| self.event(part).is_some())?;
        let clock = self.event(parts.remove(event))?;
        let (level, falling) =
            parts.iter().enumerate().find_map(|(at, part)| Some((at, self.level(part, clock)?)))?;
        parts.remove(level);
        Some(Edge { clock, falling, enables: parts })
    }

    fn edge_call(&self, expr: &'a Expr) -> Option<(&'a Expr, bool)> {
        let ExprKind::Apply(name, arguments) = &expr.kind else { return None };
        let [Association { choices, value }] = &arguments[..] else { return None };
        let name = Self::path_of(name)?;
        match self.names.name(*name.last()?) {
            "rising_edge" if choices.is_empty() => Some((value, false)),
            "falling_edge" if choices.is_empty() => Some((value, true)),
            _ => None,
        }
    }

    /// The signal of `clk'event`.
    fn event(&self, expr: &'a Expr) -> Option<&'a Expr> {
        match &expr.kind {
            ExprKind::Attribute(signal, name) if self.names.name(*name) == "event" => Some(signal),
            _ => None,
        }
    }

    /// Whether `clk = '1'` or `clk = '0'` tells of a falling edge.
    fn level(&self, expr: &Expr, clock: &Expr) -> Option<bool> {
        let ExprKind::Binary(Binary::Compare(Comparison::Equal), sides) = &expr.kind else {
            return None;
        };
        let ExprKind::Name(level) = sides[1].kind else { return None };
        if Self::path_of(&sides[0])? != Self::path_of(clock)? {
            return None;
        }
        match self.names.name(level) {
            "'1'" => Some(false),
            "'0'" => Some(true),
            _ => None,
        }
    }

    pub(super) fn clocked(
        &mut self,
        clocked: &Clocked<'a>,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let edge = &clocked.edge;
        let clock = self.eval(edge.clock, scope, None)?;
        if !clock.ty.is_bit() {
            return error(edge.clock.span, "a clock must be a single bit");
        }
        let mut resets = Vec::new();
        for (condition, body) in &clocked.resets {
            let value = self.condition(condition, scope)?;
            match self.out.graph.constant_of(value).map(|bits| bits.get(0)) {
                None => resets.push((value, &body[..])),
                // A generic may turn a reset off.
                Some(Some(false)) => {}
                Some(_) => return error(condition.span, "this reset never ends"),
            }
        }
        // What the registers read has no place in the sensitivity list.
        let reads = std::mem::take(&mut self.reads);
        let reset = resets.iter().map(|(value, _)| *value).collect::<Vec<_>>().into_iter();
        let reset = reset.reduce(|a, b| self.out.graph.or(a, b));
        let control = Control { clock: clock.value, falling: edge.falling, reset, span };
        let during = if resets.is_empty() {
            Vec::new()
        } else {
            self.run_process(|this| {
                let mut layers = Vec::new();
                for (condition, body) in resets {
                    layers.push((condition, this.run_branch(|t| t.statements(body, scope))?));
                }
                this.join(&layers, None, false);
                Ok(())
            })?
        };
        let after = self.run_process(|this| {
            let mut enable = this.out.graph.number(1, 1);
            for part in &edge.enables {
                let value = this.condition(part, scope)?;
                enable = this.out.graph.and(enable, value);
            }
            this.when(enable, |this| this.statements(clocked.body, scope))
        })?;
        self.registers(&control, during, after)?;
        self.reads = reads;
        Ok(())
    }

    /// Makes registers of what a process assigned during the reset and at the edge.
    fn registers(
        &mut self,
        control: &Control,
        during: Vec<(VariableId, State)>,
        mut after: Vec<(VariableId, State)>,
    ) -> Result<()> {
        for (id, reset) in during {
            let next = match after.iter().position(|(other, _)| *other == id) {
                Some(at) => after.remove(at).1,
                None => {
                    let value = self.stored(id);
                    State { value, may: Mask::None, must: Mask::None }
                }
            };
            let total = self.variables[id].total;
            if reset.may != reset.must {
                let name = &self.variables[id].name;
                let message = format!("the reset must give `{name}` one constant value");
                return error(control.span, message);
            }
            let free = next.may.minus(&reset.may, total);
            self.store(control, id, &reset.may, next.value, Some(reset.value))?;
            self.store(control, id, &free, next.value, None)?;
        }
        for (id, next) in after {
            self.store(control, id, &next.may, next.value, None)?;
        }
        Ok(())
    }

    /// How a register reads itself.
    fn stored(&mut self, id: VariableId) -> Value {
        let layers = std::mem::take(&mut self.layers);
        let value = self.current(id).value;
        self.layers = layers;
        value
    }

    /// Makes registers for some bits of a signal or variable, one for each word of a memory.
    fn store(
        &mut self,
        control: &Control,
        id: VariableId,
        bits: &Mask,
        next: Value,
        reset: Option<Value>,
    ) -> Result<()> {
        let all = self.stored(id);
        let info = &self.variables[id];
        let total = info.total;
        let memory = info.ty.element().filter(|_| info.ty.is_memory());
        let step = memory.and_then(super::types::Type::width).map_or(total, |width| width as u32);
        let simple = control.reset.is_none() && !control.falling;
        if let (true, true, Some(wire)) = (simple, memory.is_some(), info.wire)
            && bits.runs(total, total) == [(0, total)]
        {
            self.out.arrays.push(Array {
                wire,
                width: step,
                write: Some((control.clock, next)),
                initial: None,
                any_on_collision: false,
            });
        }
        for (lo, width) in bits.runs(total, step.max(1)) {
            let graph = &mut self.out.graph;
            let hold = graph.slice(all, lo, width);
            let mut next = graph.slice_deep(next, lo, width);
            let async_reset = match (control.reset, reset) {
                (Some(active), Some(value)) => {
                    let value = graph.slice(value, lo, width);
                    let Some(value) = graph.constant_of(value).cloned() else {
                        let name = &self.variables[id].name;
                        let message = format!("the reset must give `{name}` one constant value");
                        return error(control.span, message);
                    };
                    Some(AsyncReset { active, value })
                }
                // The register keeps its value while others are reset.
                (Some(active), None) => {
                    next = graph.mux(active, hold, next);
                    None
                }
                _ => None,
            };
            let names = (lo..lo + width).map(|bit| self.variables[id].bit_name(bit)).collect();
            let register = Register {
                names,
                clock: control.clock,
                falling: control.falling,
                next,
                hold,
                async_reset,
                sync_reset: None,
                enable: None,
                initial: None,
            };
            self.add_register(id, lo, register, control.span);
        }
        Ok(())
    }

    fn add_register(&mut self, variable: VariableId, lo: u32, register: Register, span: Span) {
        debug_assert!(self.variables[variable].class != ObjectClass::Temporary);
        let width = register.width();
        let id = RegisterId(self.out.registers.len() as u32);
        self.out.registers.push(register);
        self.register_places.push((variable, lo));
        let value = self.out.graph.register(id, width);
        self.variables[variable].drives.push(Drive { lo, width, value, span });
    }
}
