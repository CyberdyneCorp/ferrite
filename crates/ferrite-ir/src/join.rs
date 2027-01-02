//! Puts a finished module into another one. So a design can have modules in several languages, whose
//! front ends know nothing of each other.

use std::rc::Rc;

use ferrite_base::Diagnostics;

use crate::{Bits, Module, Op, RegisterId, Value, WireId};

/// What an instance gives to a parameter of a module in another language.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Argument {
    /// Name of the parameter. Without it, the order counts.
    pub name: Option<String>,
    /// The value.
    pub value: Bits,
    /// Whether the value is signed.
    pub signed: bool,
}

/// The modules of a design that are not in the language of the one who asks.
pub trait OtherLanguage {
    /// Whether there is a module with this name.
    fn has(&self, name: &str) -> bool;

    /// Elaborates a module. `None` after an error, which is among the problems then.
    fn elaborate(
        &self,
        name: &str,
        arguments: &[Argument],
        problems: &mut Diagnostics,
    ) -> Option<Rc<Module>>;
}

/// Finds the only name that is the same as `wanted`, or else the only one that differs just in case, which VHDL ignores.
pub fn same_name<'a>(
    names: impl Iterator<Item = &'a str> + Clone,
    wanted: &str,
) -> Option<&'a str> {
    if let Some(name) = names.clone().find(|name| *name == wanted) {
        return Some(name);
    }
    let mut similar = names.filter(|name| name.eq_ignore_ascii_case(wanted));
    similar.next().filter(|_| similar.next().is_none())
}

/// An instance of a finished module. Until [`Module::join`], its outputs are [`Op::Output`] with
/// its number in place of that of a block.
#[derive(Clone, Debug)]
pub struct Part {
    /// The module. It has no blocks.
    pub module: Rc<Module>,
    /// The path of the instance, with the last point.
    pub path: String,
    /// A value for each input, by the number of the port.
    pub inputs: Vec<(u32, Value)>,
}

impl Module {
    /// Copies all parts into the module, and connects them.
    pub fn join(&mut self, parts: &[Part]) {
        for (number, part) in parts.iter().enumerate() {
            let outputs = self.copy_part(part);
            for (port, value) in outputs {
                let name = format!("{}{}$value", part.path, part.module.ports[port as usize].name);
                let output = self.graph.output(number as u32, port, self.graph.width(value));
                self.replace(output, value, name);
            }
        }
    }

    /// Copies a part, and returns what its outputs are.
    fn copy_part(&mut self, part: &Part) -> Vec<(u32, Value)> {
        let Part { module, path, inputs } = part;
        let (wires, registers) = (self.wires.len() as u32, self.registers.len() as u32);
        let mut values: Vec<Value> = Vec::with_capacity(module.graph.nodes().len());
        for &node in module.graph.nodes() {
            let value = match node.op {
                Op::Wire(wire) => self.graph.wire(WireId(wire.0 + wires), node.width),
                Op::Register(id) => self.graph.register(RegisterId(id.0 + registers), node.width),
                Op::Input(port) => match inputs.iter().find(|input| input.0 == port) {
                    Some(&(_, value)) => value,
                    None => self.graph.unknown(node.width),
                },
                _ => self.graph.copy(&module.graph, node, |value| values[value.0 as usize]),
            };
            values.push(value);
        }
        let map = |value: &mut Value| *value = values[value.0 as usize];
        for wire in &module.wires {
            let mut wire = wire.clone();
            wire.name.insert_str(0, path);
            wire.drivers.iter_mut().for_each(|driver| map(&mut driver.value));
            self.wires.push(wire);
        }
        for register in &module.registers {
            let mut register = register.clone();
            register.names.iter_mut().for_each(|name| name.insert_str(0, path));
            map(&mut register.clock);
            map(&mut register.next);
            map(&mut register.hold);
            register.enable.iter_mut().for_each(map);
            register.async_reset.iter_mut().for_each(|reset| map(&mut reset.active));
            register.sync_reset.iter_mut().for_each(|reset| map(&mut reset.active));
            self.registers.push(register);
        }
        for array in &module.arrays {
            let mut array = array.clone();
            array.wire.0 += wires;
            if let Some((clock, next)) = &mut array.write {
                map(clock);
                map(next);
            }
            self.arrays.push(array);
        }
        let ports = module.ports.iter().zip(0..);
        ports.filter_map(|(port, at)| Some((at, values[port.value?.0 as usize]))).collect()
    }
}
