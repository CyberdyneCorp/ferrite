//! Processes, and what they know of signals and variables while they run.

use ferrite_base::Span;
use ferrite_ir::{Bits, Op, Value, WireId};
use rustc_hash::{FxHashMap, FxHashSet};

use super::declare::Region;
use super::mask::Mask;
use super::place::Place;
use super::{Drive, Elaborator, ObjectClass, Result, ScopeId, VariableId, error};
use crate::syntax::tree::{Declaration, Sensitivity, Stmt, StmtKind};

/// What a process has assigned to a signal or variable up to some point.
#[derive(Clone, Debug)]
pub(super) struct State {
    pub(super) value: Value,
    /// Bits that some path to this point assigns.
    pub(super) may: Mask,
    /// Bits that every path to this point assigns.
    pub(super) must: Mask,
}

/// What one branch of a process assigned.
#[derive(Debug, Default)]
pub(super) struct Layer {
    states: FxHashMap<VariableId, State>,
}

impl Layer {
    pub(super) fn get(&self, variable: VariableId) -> Option<&State> {
        self.states.get(&variable)
    }

    pub(super) fn variables(&self) -> impl Iterator<Item = VariableId> {
        self.states.keys().copied()
    }

    pub(super) fn forget(&mut self, variable: VariableId) {
        self.states.remove(&variable);
    }
}

impl<'a> Elaborator<'a> {
    /// The value of a signal or variable now. A signal keeps the one from before the process.
    pub(super) fn read_variable(&mut self, id: VariableId) -> Value {
        if self.variables[id].class == ObjectClass::Signal {
            self.variables[id].read = true;
            self.reads.insert(id);
            return self.wire(id);
        }
        self.current(id).value
    }

    fn wire(&mut self, id: VariableId) -> Value {
        let total = self.variables[id].total;
        match self.variables[id].wire {
            Some(wire) => self.out.graph.wire(wire, total),
            None => self.out.graph.unknown(total),
        }
    }

    /// What is known of a signal or variable before an assignment.
    pub(super) fn current(&mut self, id: VariableId) -> State {
        if let Some(state) = self.layers.iter().rev().find_map(|layer| layer.get(id)) {
            return state.clone();
        }
        let value = self.wire(id);
        State { value, may: Mask::None, must: Mask::None }
    }

    pub(super) fn set(&mut self, id: VariableId, state: State) {
        if let Some(layer) = self.layers.last_mut() {
            layer.states.insert(id, state);
        }
    }

    pub(super) fn assign_place(&mut self, place: &Place, value: Value) {
        let old = self.current(place.root);
        let total = self.variables[place.root].total;
        let (value, may, must) = self.write_place(place, old.value, value);
        let (may, must) = (old.may.union(&may, total), old.must.union(&must, total));
        self.set(place.root, State { value, may, must });
    }

    pub(super) fn process(
        &mut self,
        sensitivity: &'a Sensitivity,
        declarations: &'a [Declaration],
        body: &'a [Stmt],
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        self.steps = 0;
        self.layers.clear();
        self.reads.clear();
        let first = self.variables.len();
        self.declarations(declarations, scope, Region::Process)?;
        let listed = self.listed(sensitivity, scope)?;
        let body = without_ends(body);
        if let Some(clocked) = self.find_clock(body)? {
            if clocked.waits != matches!(sensitivity, Sensitivity::None) {
                return error(span, "a process has either a sensitivity list or `wait`");
            }
            self.clocked(&clocked, scope, span)?;
        } else {
            if let [Stmt { kind: StmtKind::Wait(None), .. }] = body {
                // It only reported something at the start of a simulation.
                return Ok(());
            }
            if matches!(sensitivity, Sensitivity::None) {
                return error(
                    span,
                    "this process neither waits for a clock nor has a sensitivity list",
                );
            }
            self.combinational(body, scope, first, span)?;
        }
        if let Some(listed) = listed {
            self.check_sensitivity(&listed, span);
        }
        Ok(())
    }

    /// The signals of a sensitivity list, or `None` if there is none to check.
    fn listed(
        &mut self,
        sensitivity: &Sensitivity,
        scope: ScopeId,
    ) -> Result<Option<Vec<VariableId>>> {
        let Sensitivity::List(list) = sensitivity else { return Ok(None) };
        let roots = list.iter().map(|signal| Ok(self.target(signal, scope)?.root));
        roots.collect::<Result<_>>().map(Some)
    }

    fn check_sensitivity(&mut self, listed: &[VariableId], span: Span) {
        let missing: Vec<VariableId> =
            self.reads.iter().copied().filter(|id| !listed.contains(id)).collect();
        for id in missing {
            let name = &self.variables[id].name;
            let message = format!(
                "`{name}` is missing in the sensitivity list, but hardware reacts to it anyway"
            );
            self.problems.warn(span, message);
        }
    }

    /// Runs statements on their own and returns what they assigned.
    pub(super) fn run_process(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<Vec<(VariableId, State)>> {
        self.layers = vec![Layer::default()];
        f(self)?;
        let layer = self.layers.pop().unwrap_or_default();
        let mut all: Vec<_> = layer.states.into_iter().collect();
        all.retain(|(id, _)| self.variables[*id].class != ObjectClass::Temporary);
        all.sort_by_key(|(id, _)| *id);
        Ok(all)
    }

    fn combinational(
        &mut self,
        body: &'a [Stmt],
        scope: ScopeId,
        first: VariableId,
        span: Span,
    ) -> Result<()> {
        let assigned = self.run_process(|this| this.statements(body, scope))?;
        let is_signal =
            |this: &Self, id: VariableId| this.variables[id].class == ObjectClass::Signal;
        let values: Vec<Value> = assigned
            .iter()
            .filter(|(id, _)| is_signal(self, *id))
            .map(|(_, state)| state.value)
            .collect();
        self.check_memory_of(&values, first, span)?;
        for (id, state) in assigned {
            if !is_signal(self, id) {
                continue;
            }
            let total = self.variables[id].total;
            if !state.may.minus(&state.must, total).is_none() {
                let name = &self.variables[id].name;
                let message =
                    format!("`{name}` is not assigned on every path, which would need a latch");
                return error(span, message);
            }
            self.drive(id, state.value, &state.may, span);
        }
        Ok(())
    }

    /// Reports variables whose value from the last run of the process matters.
    fn check_memory_of(&self, values: &[Value], first: VariableId, span: Span) -> Result<()> {
        let variables: FxHashMap<WireId, VariableId> = (first..self.variables.len())
            .filter(|&id| self.variables[id].class == ObjectClass::Variable)
            .filter_map(|id| Some((self.variables[id].wire?, id)))
            .collect();
        if variables.is_empty() {
            return Ok(());
        }
        let (mut stack, mut seen) = (values.to_vec(), FxHashSet::default());
        while let Some(value) = stack.pop() {
            if !seen.insert(value) {
                continue;
            }
            if let Op::Wire(wire) = self.out.graph.node(value).op
                && let Some(&id) = variables.get(&wire)
            {
                let name = &self.variables[id].name;
                let message =
                    format!("`{name}` keeps its value in some case, which would need a latch");
                return error(span, message);
            }
            self.out.graph.for_operands(value, |operand| stack.push(operand));
        }
        Ok(())
    }

    /// Drives some bits of a signal.
    pub(super) fn drive(&mut self, id: VariableId, value: Value, bits: &Mask, span: Span) {
        let total = self.variables[id].total;
        for (lo, width) in bits.runs(total, total.max(1)) {
            let value = self.out.graph.slice(value, lo, width);
            self.variables[id].drives.push(Drive { lo, width, value, span });
        }
    }

    /// The bits of a constant that a signal or variable starts with.
    pub(super) fn initial_bits(&self, value: Value, span: Span) -> Result<Bits> {
        match self.out.graph.constant_of(value) {
            Some(bits) => Ok(bits.clone()),
            None => error(span, "an initial value must be constant"),
        }
    }
}

/// Leaves out statements without effect at both ends.
pub(super) fn without_ends(mut body: &[Stmt]) -> &[Stmt] {
    let null = |stmt: &Stmt| matches!(stmt.kind, StmtKind::Null);
    while let [first, rest @ ..] = body
        && null(first)
    {
        body = rest;
    }
    while let [rest @ .., last] = body
        && null(last)
    {
        body = rest;
    }
    body
}
