//! Procedures and continuous assignments.

use ferrite_base::Span;
use ferrite_ir::{Array, AsyncReset, Bits, Register, Value, WireId};
use rustc_hash::FxHashMap;

use super::access::{Place, Root};
use super::mask::Mask;
use super::types::Type;
use super::{Drive, Elaborator, Result, ScopeId, VariableId, error};
use crate::syntax::keyword as kw;
use crate::syntax::tree::{Edge, Expr, ExprKind, Gate, Stmt, StmtKind};

/// The value of a variable at some point of a procedure.
#[derive(Clone, Debug)]
pub(super) struct State {
    pub(super) value: Value,
    /// Bits that some path to this point assigns.
    pub(super) may: Mask,
    /// Bits that every path to this point assigns.
    pub(super) must: Mask,
}

pub(super) type States = FxHashMap<VariableId, State>;

/// What one branch of a procedure assigned.
#[derive(Debug, Default)]
pub(super) struct Layer {
    /// With `=`, visible at once.
    pub(super) blocking: States,
    /// With `<=`, visible after the procedure.
    pub(super) delayed: States,
}

impl Layer {
    pub(super) fn states(&self, blocking: bool) -> &States {
        if blocking { &self.blocking } else { &self.delayed }
    }

    pub(super) fn states_mut(&mut self, blocking: bool) -> &mut States {
        if blocking { &mut self.blocking } else { &mut self.delayed }
    }
}

/// The clock and the reset of a procedure.
struct Control {
    clock: Value,
    falling: bool,
    /// One bit that is 1 during the asynchronous reset.
    reset: Option<Value>,
    span: Span,
}

impl<'a> Elaborator<'a> {
    /// The value of a variable that an expression reads now.
    pub(super) fn read(&mut self, variable: VariableId) -> Value {
        for layer in self.layers.iter().rev() {
            if let Some(state) = layer.blocking.get(&variable) {
                let info = &mut self.variables[variable];
                // Some path leaves old bits, which makes the procedure depend on them.
                info.read |= !state.may.minus(&state.must, info.total).is_none();
                return state.value;
            }
        }
        if self.variables[variable].temporary {
            return self.out.graph.unknown(self.variables[variable].total);
        }
        self.variables[variable].read = true;
        self.wire(variable)
    }

    /// What is known of a variable before an assignment of one kind.
    pub(super) fn current(&mut self, variable: VariableId, blocking: bool) -> State {
        let found = self.layers.iter().rev().find_map(|l| l.states(blocking).get(&variable));
        if let Some(state) = found {
            return state.clone();
        }
        let value = if self.exits.contains(&Some(variable)) {
            self.out.graph.number(1, 0)
        } else if self.variables[variable].temporary {
            self.out.graph.unknown(self.variables[variable].total)
        } else {
            self.wire(variable)
        };
        State { value, may: Mask::None, must: Mask::None }
    }

    pub(super) fn set(&mut self, variable: VariableId, blocking: bool, state: State) {
        if let Some(layer) = self.layers.last_mut() {
            layer.states_mut(blocking).insert(variable, state);
        }
    }

    /// Splits a value over the parts of a left side.
    fn distribute(
        &mut self,
        target: &Expr,
        value: Value,
        scope: ScopeId,
        f: &mut impl FnMut(&mut Self, Place, Value) -> Result<()>,
    ) -> Result<()> {
        let ExprKind::Concat(list) = &target.kind else {
            let place = self.any_place(target, scope)?;
            return f(self, place, value);
        };
        let mut lo = 0;
        for part in list.iter().rev() {
            let width = self.target_width(part, scope)?;
            let bits = self.out.graph.slice(value, lo, width);
            self.distribute(part, bits, scope, f)?;
            lo += width;
        }
        Ok(())
    }

    pub(super) fn target_width(&mut self, target: &Expr, scope: ScopeId) -> Result<u32> {
        match &target.kind {
            ExprKind::Concat(_)
            | ExprKind::Name(_)
            | ExprKind::Scoped(..)
            | ExprKind::Member(..)
            | ExprKind::Index(..)
            | ExprKind::Range(_)
            | ExprKind::Part { .. } => Ok(self.type_of(target, scope)?.0),
            _ => error(target.span, "this cannot be assigned"),
        }
    }

    /// Evaluates the right side of an assignment for its left side.
    pub(super) fn for_target(
        &mut self,
        target: &Expr,
        value: &Expr,
        scope: ScopeId,
    ) -> Result<Value> {
        let width = self.target_width(target, scope)?;
        if matches!(target.kind, ExprKind::Concat(_)) {
            return self.sized(value, scope, width);
        }
        let data_type = self.place_type(target, scope)?;
        self.typed(value, scope, &data_type)
    }

    /// Converts the value of a port for what it is connected to.
    pub(super) fn convert_for(
        &mut self,
        target: &Expr,
        value: Value,
        from: &Type,
        scope: ScopeId,
    ) -> Result<Value> {
        let width = self.target_width(target, scope)?;
        if matches!(target.kind, ExprKind::Concat(_)) {
            return Ok(self.out.graph.extend(value, width, from.signed));
        }
        let data_type = self.place_type(target, scope)?;
        self.convert(value, from, &data_type, target.span)
    }

    /// An assignment in a procedure.
    pub(super) fn assign(
        &mut self,
        target: &Expr,
        value: Value,
        blocking: bool,
        scope: ScopeId,
    ) -> Result<()> {
        self.distribute(target, value, scope, &mut |this, place, value| {
            let Root::Variable(variable) = place.root else {
                return error(place.span, "a constant cannot be assigned");
            };
            let info = &this.variables[variable];
            if !info.variable && !info.temporary {
                let message = format!("`{}` is a wire, so a procedure cannot assign it", info.name);
                return error(place.span, message);
            }
            if this.functions > 0 && !info.temporary {
                return error(place.span, "a function may only assign its own variables");
            }
            let old = this.current(variable, blocking);
            let width = this.variables[variable].total;
            let (value, may, must) = this.write_place(&place, old.value, value);
            let state = State {
                value,
                may: old.may.union(&may, width),
                must: old.must.union(&must, width),
            };
            this.set(variable, blocking, state);
            Ok(())
        })
    }

    /// Drives a left side from outside of procedures.
    pub(super) fn drive_target(
        &mut self,
        target: &Expr,
        value: Value,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        self.distribute(target, value, scope, &mut |this, place, value| {
            let Root::Variable(variable) = place.root else {
                return error(place.span, "a constant cannot be driven");
            };
            let info = &this.variables[variable];
            if !info.net {
                let message =
                    format!("`{}` is a variable, which only procedures assign", info.name);
                return error(place.span, message);
            }
            let total = info.total;
            let unknown = this.out.graph.unknown(total);
            let (value, may, must) = this.write_place(&place, unknown, value);
            if may != must {
                return error(place.span, "the index must be constant here");
            }
            this.drive(variable, value, &may, span);
            Ok(())
        })
    }

    fn drive(&mut self, variable: VariableId, value: Value, bits: &Mask, span: Span) {
        let total = self.variables[variable].total;
        for (lo, width) in bits.runs(total, total) {
            let value = self.out.graph.slice(value, lo, width);
            self.variables[variable].drives.push(Drive { lo, width, value, span });
        }
    }

    pub(super) fn continuous(
        &mut self,
        target: &Expr,
        value: &Expr,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let value = self.for_target(target, value, scope)?;
        self.drive_target(target, value, scope, span)
    }

    pub(super) fn gate(&mut self, gate: &Gate, scope: ScopeId, span: Span) -> Result<()> {
        let (invert, kind) = Self::gate_kind(gate.kind);
        // `buf` and `not` have their input last, and may have several outputs.
        let single = kind == kw::BUF;
        let split = if single { gate.terminals.len() - 1 } else { 1 };
        let (outputs, inputs) = gate.terminals.split_at(split);
        let mut result = None;
        for input in inputs {
            let value = self.sized(input, scope, 1)?;
            let graph = &mut self.out.graph;
            result = Some(match (result, kind) {
                (None, _) => value,
                (Some(before), kw::AND) => graph.and(before, value),
                (Some(before), kw::OR) => graph.or(before, value),
                (Some(before), _) => graph.xor(before, value),
            });
        }
        let Some(mut value) = result else { return Ok(()) };
        if invert {
            value = self.out.graph.not(value);
        }
        for output in outputs {
            let value = self.convert_for(output, value, &Type::word(1, false), scope)?;
            self.drive_target(output, value, scope, span)?;
        }
        Ok(())
    }

    /// Runs a procedure on its own and returns what it assigned.
    fn run_procedure(&mut self, body: Option<&'a Stmt>, scope: ScopeId) -> Result<Layer> {
        self.layers = vec![Layer::default()];
        if let Some(body) = body {
            self.execute(body, scope)?;
        }
        Ok(self.layers.pop().unwrap_or_default())
    }

    /// All variables that were assigned, each with its state.
    fn assigned(&self, layer: Layer, span: Span) -> Result<Vec<(VariableId, State)>> {
        let mut all: Vec<_> = layer.blocking.into_iter().collect();
        for (variable, state) in layer.delayed {
            if all.iter().any(|(other, _)| *other == variable) {
                let name = &self.variables[variable].name;
                return error(span, format!("`{name}` is assigned with both `=` and `<=`"));
            }
            all.push((variable, state));
        }
        all.retain(|(variable, _)| !self.variables[*variable].temporary);
        all.sort_by_key(|(variable, _)| *variable);
        Ok(all)
    }

    pub(super) fn combinational(&mut self, body: &'a Stmt, scope: ScopeId) -> Result<()> {
        let layer = self.run_procedure(Some(body), scope)?;
        for (variable, state) in self.assigned(layer, body.span)? {
            self.drive(variable, state.value, &state.may, body.span);
            let info = &mut self.variables[variable];
            let kept = state.may.minus(&state.must, info.total);
            if !kept.is_none() {
                info.latches.push((kept, body.span));
            }
        }
        Ok(())
    }

    pub(super) fn initial(&mut self, body: &'a Stmt, scope: ScopeId) -> Result<()> {
        let layer = self.run_procedure(Some(body), scope)?;
        for (variable, state) in self.assigned(layer, body.span)? {
            self.initialize(variable, state.value, &state.may, body.span)?;
        }
        Ok(())
    }

    /// Notes the value of a variable at power-on.
    pub(super) fn initialize(
        &mut self,
        variable: VariableId,
        value: Value,
        bits: &Mask,
        span: Span,
    ) -> Result<()> {
        let total = self.variables[variable].total;
        let mut initial =
            self.variables[variable].initial.take().unwrap_or_else(|| Bits::unknown(total));
        for (lo, width) in bits.runs(total, total) {
            let part = self.out.graph.slice(value, lo, width);
            let Some(part) = self.out.graph.constant_of(part) else {
                // Only matters if something reads the variable, which is known at the end.
                self.variables[variable].unknown_start = Some(span);
                continue;
            };
            (0..width).for_each(|bit| initial.set(lo + bit, part.get(bit)));
        }
        self.variables[variable].initial = Some(initial);
        Ok(())
    }

    pub(super) fn clocked(
        &mut self,
        edges: &'a [(Edge, Expr)],
        body: &'a Stmt,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let mut signals = Vec::new();
        for (edge, signal) in edges {
            let value = self.condition(signal, scope)?;
            signals.push((*edge, value));
        }
        if let [(edge, clock)] = signals[..] {
            let falling = edge == Edge::Falling;
            let control = Control { clock, falling, reset: None, span };
            let layer = self.run_procedure(Some(body), scope)?;
            return self.registers(&control, Layer::default(), layer);
        }
        let Some((condition, then, otherwise)) = reset_branches(body) else {
            let message = "a procedure with several edges must start with `if` on its reset";
            return error(body.span, message);
        };
        let reset = self.condition(condition, scope)?;
        let place = signals.iter().position(|&(edge, signal)| {
            let active = match edge {
                Edge::Rising => signal,
                Edge::Falling => self.out.graph.not(signal),
            };
            active == reset
        });
        let Some(place) = place else {
            return error(condition.span, "this does not test the edge of a reset");
        };
        signals.remove(place);
        let [(edge, clock)] = signals[..] else {
            return error(span, "only one asynchronous reset is supported");
        };
        let falling = edge == Edge::Falling;
        let control = Control { clock, falling, reset: Some(reset), span };
        let during = self.run_procedure(Some(then), scope)?;
        let after = self.run_procedure(otherwise, scope)?;
        self.registers(&control, during, after)
    }

    /// Makes registers of what a clocked procedure assigned during the reset and otherwise.
    fn registers(&mut self, control: &Control, during: Layer, after: Layer) -> Result<()> {
        let during = self.assigned(during, control.span)?;
        let mut after = self.assigned(after, control.span)?;
        for (variable, reset) in during {
            let other = after.iter().position(|(other, _)| *other == variable);
            let next = match other {
                Some(at) => after.remove(at).1,
                None => {
                    let value = self.wire(variable);
                    State { value, may: Mask::None, must: Mask::None }
                }
            };
            let total = self.variables[variable].total;
            if reset.may != reset.must {
                let name = &self.variables[variable].name;
                let message = format!("the reset must give `{name}` a constant value");
                return error(control.span, message);
            }
            let free = next.may.minus(&reset.may, total);
            self.store(control, variable, &reset.may, next.value, Some(reset.value))?;
            self.store(control, variable, &free, next.value, None)?;
        }
        for (variable, next) in after {
            self.store(control, variable, &next.may, next.value, None)?;
        }
        Ok(())
    }

    /// Makes registers for some bits of a variable, one for each element of an array.
    fn store(
        &mut self,
        control: &Control,
        variable: VariableId,
        bits: &Mask,
        next: Value,
        reset: Option<Value>,
    ) -> Result<()> {
        let all = self.wire(variable);
        let info = &self.variables[variable];
        let (total, step) = (info.total, info.width);
        let simple = control.reset.is_none() && !control.falling;
        if simple && !info.dimensions.is_empty() && bits.runs(total, total) == [(0, total)] {
            self.out.arrays.push(Array {
                wire: WireId(variable as u32),
                width: step,
                write: Some((control.clock, next)),
                initial: None,
                any_on_collision: info.any_on_collision,
            });
        }
        for (lo, width) in bits.runs(total, step) {
            let graph = &mut self.out.graph;
            let hold = graph.slice(all, lo, width);
            let mut next = graph.slice_deep(next, lo, width);
            let async_reset = match (control.reset, reset) {
                (Some(active), Some(value)) => {
                    let value = graph.slice(value, lo, width);
                    let Some(value) = graph.constant_of(value).cloned() else {
                        let name = &self.variables[variable].name;
                        let message = format!("the reset must give `{name}` a constant value");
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
            let names = (lo..lo + width).map(|bit| self.variables[variable].bit_name(bit));
            let register = Register {
                names: names.collect(),
                clock: control.clock,
                falling: control.falling,
                next,
                hold,
                async_reset,
                sync_reset: None,
                enable: None,
                initial: None,
            };
            self.add_register(variable, lo, register, control.span);
        }
        Ok(())
    }
}

/// Splits `if (reset) ... else ...`, which may stand in a block.
fn reset_branches(body: &Stmt) -> Option<(&Expr, &Stmt, Option<&Stmt>)> {
    match &body.kind {
        StmtKind::Block { items, body, .. } if items.is_empty() => match &body[..] {
            [only] => reset_branches(only),
            _ => None,
        },
        StmtKind::If { condition, then, otherwise, .. } => {
            Some((condition, then, otherwise.as_deref()))
        }
        _ => None,
    }
}
