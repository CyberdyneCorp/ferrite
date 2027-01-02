//! Joins all drivers into the module and checks them.

use ferrite_ir::{Array, Direction, Driver, Port, Wire, WireId};

use super::{Drive, Elaborator, Entity, ScopeId, Variable, VariableId};
use crate::syntax::tree::{ModuleTree, PortDirection};

impl Variable {
    /// The name of a bit in the source, as `memory[3][7]`.
    pub(super) fn bit_name(&self, bit: u32) -> String {
        let mut name = self.name.clone();
        let mut element = i64::from(bit / self.width);
        let mut indices = Vec::new();
        for &(first, second) in self.dimensions.iter().rev() {
            let count = first.abs_diff(second) as i64 + 1;
            indices.push(first.min(second) + element % count);
            element /= count;
        }
        for index in indices.iter().rev() {
            name.push_str(&format!("[{index}]"));
        }
        if self.width > 1 {
            let at = i64::from(bit % self.width);
            let index = if self.left >= self.right { self.right + at } else { self.right - at };
            name.push_str(&format!("[{index}]"));
        }
        name
    }
}

impl Elaborator<'_> {
    pub(super) fn finish(&mut self, top: &ModuleTree, scope: ScopeId) {
        self.add_ports(top, scope);
        for (register, &(variable, lo)) in self.out.registers.iter_mut().zip(&self.register_places)
        {
            let initial = self.variables[variable].initial.as_ref();
            register.initial = initial.map(|bits| bits.slice(lo, register.width()));
        }
        for array in &mut self.out.arrays {
            array.initial = self.variables[array.wire.0 as usize].initial.clone();
        }
        for id in 0..self.variables.len() {
            self.check_latches(id);
            let drives = self.checked_drives(id);
            let variable = &self.variables[id];
            self.out.wires.push(Wire {
                name: variable.name.clone(),
                width: variable.total,
                drivers: drives.iter().map(|d| Driver { lo: d.lo, value: d.value }).collect(),
            });
        }
    }

    fn add_ports(&mut self, top: &ModuleTree, scope: ScopeId) {
        for (number, (name, span)) in top.ports.iter().enumerate() {
            let Some(&Entity::Variable(id)) = self.scopes[scope].names.get(name) else { continue };
            let width = self.variables[id].total;
            let input = self.variables[id].direction == Some(PortDirection::Input);
            let value = if input {
                let value = self.out.graph.input(number as u32, width);
                self.drive_all(id, value, *span);
                None
            } else {
                self.variables[id].read = true;
                Some(self.wire(id))
            };
            let variable = &self.variables[id];
            self.out.ports.push(Port {
                name: self.names.name(*name).to_owned(),
                direction: if input { Direction::Input } else { Direction::Output },
                width,
                offset: variable.left.min(variable.right),
                ascending: variable.left < variable.right,
                value,
            });
        }
    }

    /// Reports bits that a combinational procedure would have to remember.
    fn check_latches(&mut self, id: VariableId) {
        let variable = &self.variables[id];
        if !variable.read {
            return;
        }
        for (_, span) in &variable.latches {
            let message = format!(
                "`{}` is not assigned on every path, which would need a latch",
                variable.name
            );
            self.problems.error(*span, message);
        }
    }

    /// The drivers of a variable, if no two of them drive one bit.
    fn checked_drives(&mut self, id: VariableId) -> Vec<Drive> {
        let mut drives = std::mem::take(&mut self.variables[id].drives);
        drives.sort_by_key(|drive| drive.lo);
        let variable = &self.variables[id];
        if let Some(pair) = drives.windows(2).find(|pair| pair[0].lo + pair[0].width > pair[1].lo) {
            // Loop counters are often shared by procedures, and nothing reads them afterwards.
            if !variable.read {
                return Vec::new();
            }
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
            if drives.is_empty() && !variable.dimensions.is_empty() {
                self.out.arrays.push(Array {
                    wire: WireId(id as u32),
                    width: variable.width,
                    write: None,
                    initial: Some(initial.clone()),
                    any_on_collision: false,
                });
            }
            for &(lo, width) in gaps {
                let value = self.out.graph.constant(initial.slice(lo, width));
                drives.push(Drive { lo, width, value, span: variable.span });
            }
        } else if variable.read && !variable.temporary {
            let what =
                if drives.is_empty() { variable.name.clone() } else { variable.bit_name(first) };
            let message = format!("`{what}` is used but nothing drives it");
            self.problems.warn(variable.span, message);
        }
    }
}
