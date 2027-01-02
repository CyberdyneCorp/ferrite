//! Turns clock gates in the source into enables of registers.

use rustc_hash::FxHashSet;

use crate::{Module, Op, Value, WireId};

/// A clock that only passes while `enable` was 1 before its rising edge.
struct Gate {
    clock: Value,
    enable: Value,
    latch: WireId,
}

/// Registers whose clock is `clock & latch`, where the latch follows its data while the clock is 0,
/// get that clock itself, and keep their values where the data of the latch is 0. That is the same, as the
/// latch holds what its data was before the edge.
///
/// `latches` are wires that read themselves. Returns those that are not needed any more.
pub fn remove_clock_gates(module: &mut Module, latches: &[WireId]) -> Vec<WireId> {
    if latches.is_empty() {
        return Vec::new();
    }
    let mut used = FxHashSet::default();
    for at in 0..module.registers.len() {
        // A gate may have the output of another one as its clock, but not in a loop.
        for _ in 0..latches.len() {
            let register = &module.registers[at];
            let Some(gate) = find_gate(module, register.clock, latches) else { break };
            if register.falling {
                break;
            }
            let (next, hold) = (register.next, register.hold);
            let next = module.graph.mux(gate.enable, next, hold);
            let register = &mut module.registers[at];
            (register.clock, register.next) = (gate.clock, next);
            used.insert(gate.latch);
        }
    }
    for at in 0..module.arrays.len() {
        for _ in 0..latches.len() {
            let array = &module.arrays[at];
            let Some((clock, next)) = array.write else { break };
            let Some(gate) = find_gate(module, clock, latches) else { break };
            let hold = module.graph.wire(array.wire, module.graph.width(next));
            let next = module.graph.mux(gate.enable, next, hold);
            module.arrays[at].write = Some((gate.clock, next));
        }
    }
    let needed = needed_wires(module);
    used.retain(|latch| !needed.contains(latch));
    for latch in &used {
        module.wires[latch.0 as usize].drivers.clear();
    }
    used.into_iter().collect()
}

fn find_gate(module: &Module, clock: Value, latches: &[WireId]) -> Option<Gate> {
    let is_latch = |wire: WireId| latches.contains(&wire);
    let source = |value| module.behind_wires(value, is_latch);
    let Op::And(a, b) = module.graph.node(source(clock)).op else { return None };
    [(a, b), (b, a)].into_iter().find_map(|(clock, latch)| {
        let Op::Wire(latch) = module.graph.node(source(latch)).op else { return None };
        let [driver] = module.wires[latch.0 as usize].drivers[..] else { return None };
        if !is_latch(latch) || module.wires[latch.0 as usize].width != 1 {
            return None;
        }
        let Op::Mux { select, when_true, when_false } = module.graph.node(driver.value).op else {
            return None;
        };
        let holds = matches!(module.graph.node(when_true).op, Op::Wire(wire) if wire == latch);
        (holds && source(select) == source(clock)).then_some(Gate {
            clock,
            enable: when_false,
            latch,
        })
    })
}

/// All wires that an output, a register or a cell depends on.
fn needed_wires(module: &Module) -> FxHashSet<WireId> {
    let registers = module.registers.iter().flat_map(|one| one.controls().chain([one.next]));
    let arrays = module.arrays.iter().filter_map(|array| array.write);
    let blocks = module.blocks.iter().flat_map(|block| block.inputs.iter().map(|input| input.1));
    let mut stack: Vec<Value> = registers.chain(blocks).collect();
    stack.extend(module.ports.iter().filter_map(|port| port.value));
    stack.extend(arrays.flat_map(|(clock, next)| [clock, next]));
    let (mut seen, mut wires) = (FxHashSet::default(), FxHashSet::default());
    while let Some(value) = stack.pop() {
        if !seen.insert(value) {
            continue;
        }
        if let Op::Wire(wire) = module.graph.node(value).op
            && wires.insert(wire)
        {
            stack.extend(module.wires[wire.0 as usize].drivers.iter().map(|driver| driver.value));
        }
        module.graph.for_operands(value, |operand| stack.push(operand));
    }
    wires
}
