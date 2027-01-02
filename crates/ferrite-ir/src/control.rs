//! Finds synchronous resets and enables in the logic before registers.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Graph, Module, Op, Register, SyncReset, Value, WireId};

/// Registers narrower than this keep their enable in the logic, as its own logic would cost more
/// than it saves. Memory cells have one in any case.
const MIN_ENABLE_WIDTH: u32 = 2;

/// Moves choices before registers into their synchronous reset and enable. Use it for targets whose
/// flip-flops have these inputs.
pub fn infer_controls(module: &mut Module) {
    let arrays: FxHashSet<WireId> = module.arrays.iter().map(|array| array.wire).collect();
    for register in &mut module.registers {
        if register.async_reset.is_none() {
            infer_reset(&mut module.graph, register);
        }
        infer_enable(&mut module.graph, register, &arrays);
    }
}

fn infer_reset(graph: &mut Graph, register: &mut Register) {
    let Op::Mux { select, when_true, when_false } = graph.node(register.next).op else { return };
    if let Some(value) = graph.constant_of(when_true).cloned() {
        register.sync_reset = Some(SyncReset { active: select, value });
        register.next = when_false;
    } else if let Some(value) = graph.constant_of(when_false).cloned() {
        register.sync_reset = Some(SyncReset { active: graph.not(select), value });
        register.next = when_true;
    }
}

fn infer_enable(graph: &mut Graph, register: &mut Register, arrays: &FxHashSet<WireId>) {
    let narrow = register.width() < MIN_ENABLE_WIDTH;
    if narrow && arrays.is_empty() {
        return;
    }
    let mut split = Split { graph, hold: register.hold, known: FxHashMap::default() };
    let (enable, data) = split.visit(register.next);
    if graph.constant_of(enable).is_none() && (!narrow || reads_element(graph, data, arrays)) {
        register.enable = Some(enable);
        register.next = data;
    }
}

/// Whether a value comes straight from an array.
fn reads_element(graph: &Graph, value: Value, arrays: &FxHashSet<WireId>) -> bool {
    match graph.node(value).op {
        Op::Slice { of, .. } => reads_element(graph, of, arrays),
        Op::Select { of, .. } => {
            matches!(graph.node(of).op, Op::Wire(wire) if arrays.contains(&wire))
        }
        _ => false,
    }
}

/// Splits a choice between the old value and new ones into when to store and what.
struct Split<'a> {
    graph: &'a mut Graph,
    hold: Value,
    known: FxHashMap<Value, (Value, Value)>,
}

impl Split<'_> {
    fn visit(&mut self, value: Value) -> (Value, Value) {
        if value == self.hold {
            let width = self.graph.width(value);
            return (self.graph.number(1, 0), self.graph.unknown(width));
        }
        if let Some(&known) = self.known.get(&value) {
            return known;
        }
        let result = match self.graph.node(value).op {
            Op::Mux { select, when_true, when_false } => {
                let (enable_true, data_true) = self.visit(when_true);
                let (enable_false, data_false) = self.visit(when_false);
                let enable = self.graph.mux(select, enable_true, enable_false);
                (enable, self.graph.mux(select, data_true, data_false))
            }
            Op::OneHotMux(list) => {
                let list = self.graph.list(list).to_vec();
                let (default_enable, default) = self.visit(list[0]);
                let (mut enables, mut values) = (Vec::new(), Vec::new());
                for arm in list[1..].as_chunks::<2>().0 {
                    let (enable, data) = self.visit(arm[1]);
                    enables.push((arm[0], enable));
                    values.push((arm[0], data));
                }
                let enable = self.graph.one_hot_mux(default_enable, &enables);
                (enable, self.graph.one_hot_mux(default, &values))
            }
            _ => (self.graph.number(1, 1), value),
        };
        self.known.insert(value, result);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bits;

    #[test]
    fn finds_reset_and_enable() {
        let mut module = Module::default();
        let graph = &mut module.graph;
        let (clock, reset) = (graph.input(0, 1), graph.input(1, 1));
        let (enable, data) = (graph.input(2, 1), graph.input(3, 8));
        let (hold, zero) = (graph.wire(WireId(0), 8), graph.number(8, 0));
        let stored = graph.mux(enable, data, hold);
        let next = graph.mux(reset, zero, stored);
        module.registers.push(Register {
            names: (0..8).map(|bit| format!("q[{bit}]")).collect(),
            clock,
            falling: false,
            next,
            hold,
            async_reset: None,
            sync_reset: None,
            enable: None,
            initial: None,
        });
        infer_controls(&mut module);
        let register = &module.registers[0];
        let found = register.sync_reset.as_ref().unwrap();
        assert_eq!((found.active, &found.value), (reset, &Bits::zero(8)));
        assert_eq!((register.enable, register.next), (Some(enable), data));
    }
}
