//! Joins all drivers into the module and checks them.

use ferrite_ir::{Array, Direction, Driver, Port};

use super::{Drive, Elaborator, Entity, ObjectClass, ScopeId, Variable, VariableId};
use crate::syntax::tree::{Mode, Unit, UnitKind};

impl Variable {
    /// The name of a bit as GHDL gives it. Memories have the number of the word first, which counts
    /// from the lowest index.
    pub(super) fn bit_name(&self, bit: u32) -> String {
        let name = &self.name;
        if self.total == 1 && !self.ty.is_memory() {
            return name.clone();
        }
        let element = self.ty.element().filter(|_| self.ty.is_memory());
        let Some((element, width)) = element.and_then(|ty| Some((ty, ty.width()? as u32))) else {
            return format!("{name}[{}]", self.ty.place_in_ghdl(bit));
        };
        let word = bit / width;
        if width == 1 {
            return format!("{name}[{word}]");
        }
        format!("{name}[{word}][{}]", element.place_in_ghdl(bit % width))
    }
}

impl Elaborator<'_> {
    pub(super) fn finish(&mut self, top: &Unit, scope: ScopeId) {
        self.add_ports(top, scope);
        for (register, &(variable, lo)) in self.out.registers.iter_mut().zip(&self.register_places)
        {
            let initial = self.variables[variable].initial.as_ref();
            register.initial = initial.map(|bits| bits.slice(lo, register.width()));
        }
        for variable in &self.variables {
            let arrays = self.out.arrays.iter_mut();
            if let Some(wire) = variable.wire.filter(|_| variable.initial.is_some()) {
                arrays
                    .filter(|array| array.wire == wire)
                    .for_each(|array| array.initial.clone_from(&variable.initial));
            }
        }
        for id in 0..self.variables.len() {
            let Some(wire) = self.variables[id].wire else { continue };
            let drives = self.checked_drives(id);
            self.out.wires[wire.0 as usize].drivers =
                drives.iter().map(|drive| Driver { lo: drive.lo, value: drive.value }).collect();
        }
        let parts = std::mem::take(&mut self.parts);
        self.out.join(&parts);
    }

    fn add_ports(&mut self, top: &Unit, scope: ScopeId) {
        let UnitKind::Entity { ports, .. } = &top.kind else { return };
        for (number, port) in ports.iter().enumerate() {
            let Some(&Entity::Object(id)) = self.scopes[scope].names.get(&port.name) else {
                continue;
            };
            let width = self.variables[id].total;
            let input = self.variables[id].mode == Some(Mode::In);
            let value = if input {
                let value = self.out.graph.input(number as u32, width);
                self.variables[id].drives.push(Drive { lo: 0, width, value, span: port.span });
                None
            } else {
                Some(self.read_variable(id))
            };
            self.out.ports.push(Port {
                name: self.variables[id].name.clone(),
                direction: if input { Direction::Input } else { Direction::Output },
                width,
                offset: 0,
                ascending: false,
                value,
            });
        }
    }

    /// The drivers of a signal, if no two of them drive one bit.
    fn checked_drives(&mut self, id: VariableId) -> Vec<Drive> {
        let mut drives = std::mem::take(&mut self.variables[id].drives);
        drives.sort_by_key(|drive| drive.lo);
        let variable = &self.variables[id];
        if let Some(pair) = drives.windows(2).find(|pair| pair[0].lo + pair[0].width > pair[1].lo) {
            let name = variable.bit_name(pair[1].lo);
            let span = if pair[0].span.lo > pair[1].span.lo { pair[0].span } else { pair[1].span };
            self.problems.error(span, format!("`{name}` has more than one driver"));
            return Vec::new();
        }
        let mut gaps = Vec::new();
        let mut end = 0;
        for drive in &drives {
            if drive.lo > end {
                gaps.push((end, drive.lo - end));
            }
            end = drive.lo + drive.width;
        }
        if end < variable.total {
            gaps.push((end, variable.total - end));
        }
        self.fill_gaps(id, &gaps, &mut drives);
        drives
    }

    /// Bits that nothing drives keep their initial value, if they have one.
    fn fill_gaps(&mut self, id: VariableId, gaps: &[(u32, u32)], drives: &mut Vec<Drive>) {
        let variable = &self.variables[id];
        let Some(&(first, _)) = gaps.first() else { return };
        if let Some(initial) = &variable.initial {
            let element = variable.ty.element().and_then(super::types::Type::width);
            if let (true, true, Some(width), Some(wire)) =
                (drives.is_empty(), variable.ty.is_memory(), element, variable.wire)
            {
                self.out.arrays.push(Array {
                    wire,
                    width: width as u32,
                    write: None,
                    initial: Some(initial.clone()),
                    any_on_collision: false,
                });
            }
            for &(lo, width) in gaps {
                let value = self.out.graph.constant(initial.slice(lo, width));
                drives.push(Drive { lo, width, value, span: variable.span });
            }
        } else if variable.read && variable.class == ObjectClass::Signal {
            let what =
                if drives.is_empty() { variable.name.clone() } else { variable.bit_name(first) };
            let message = format!("`{what}` is used but nothing drives it");
            self.problems.warn(variable.span, message);
        }
    }
}
