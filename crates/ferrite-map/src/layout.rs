//! Changes that tools for placement and routing need: each output is driven by a cell of its own, and no pin
//! has a constant.

use ferrite_ir::Direction;
use ferrite_liberty::Library;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::cells::MapError;
use crate::netlist::{Cell, CellKind, Net, Netlist};

/// Puts buffers before outputs that could not give their name to the wire that they have: those that share it, and those
/// of a register with another name.
///
/// # Errors
///
/// When the library has no buffer.
pub fn separate_outputs(netlist: &mut Netlist, library: &Library) -> Result<(), MapError> {
    let buffers =
        library.gates.iter().filter(|gate| gate.inputs.len() == 1 && gate.table & 0b11 == 0b10);
    let buffer = buffers.min_by(|a, b| a.area.total_cmp(&b.area));
    let mut names: FxHashMap<Net, &str> = FxHashMap::default();
    for (name, net) in &netlist.names {
        names.entry(*net).or_insert(name);
    }
    let inputs = netlist.ports.iter().filter(|port| port.direction == Direction::Input);
    let mut taken: FxHashSet<Net> = inputs.flat_map(|port| port.bits.iter().copied()).collect();
    let mut moved = Vec::new();
    for (number, port) in netlist.ports.iter().enumerate() {
        if port.direction == Direction::Input {
            continue;
        }
        for (bit, &net) in port.bits.iter().enumerate() {
            let named = names.get(&net).is_some_and(|name| *name != port.bit_name(bit));
            if matches!(net, Net::Wire(_)) && (named || !taken.insert(net)) {
                moved.push((number, bit, net));
            }
        }
    }
    for (number, (port, bit, net)) in moved.into_iter().enumerate() {
        let buffer = buffer.ok_or(MapError::NoBuffer)?;
        let output = netlist.add_wire();
        netlist.ports[port].bits[bit] = output;
        netlist.area += buffer.area;
        netlist.cells.push(Cell {
            name: format!("_o{number}_"),
            kind: CellKind::Library {
                cell: buffer.name.as_str().into(),
                inputs: vec![(buffer.inputs[0].as_str().into(), net)],
                output: (buffer.output.as_str().into(), output),
            },
        });
    }
    Ok(())
}

/// Connects every output and pin with a constant to a cell that gives it.
///
/// # Errors
///
/// When the library has no such cell.
pub fn tie_constants(netlist: &mut Netlist, library: &Library) -> Result<(), MapError> {
    let (mut cells, mut area, mut wires) = (Vec::new(), 0.0, netlist.wires);
    let mut tie = |net: &mut Net| {
        let Net::Constant(value) = *net else { return Ok(()) };
        let ties = library.ties.iter().filter(|tie| tie.value == value);
        let tie = ties.min_by(|a, b| a.area.total_cmp(&b.area)).ok_or(MapError::NoTie)?;
        *net = Net::Wire(wires);
        wires += 1;
        area += tie.area;
        let output = (tie.output.as_str().into(), *net);
        let kind = CellKind::Library { cell: tie.name.as_str().into(), inputs: Vec::new(), output };
        cells.push(Cell { name: format!("_t{}_", cells.len()), kind });
        Ok(())
    };
    let outputs = netlist.ports.iter_mut().filter(|port| port.direction == Direction::Output);
    outputs.flat_map(|port| &mut port.bits).try_for_each(&mut tie)?;
    for cell in &mut netlist.cells {
        if let CellKind::Library { inputs, .. } = &mut cell.kind {
            inputs.iter_mut().try_for_each(|(_, net)| tie(net))?;
        }
    }
    netlist.cells.append(&mut cells);
    netlist.area += area;
    netlist.wires = wires;
    Ok(())
}
