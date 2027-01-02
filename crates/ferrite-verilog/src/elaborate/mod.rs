//! From syntax trees to a flat module.
//!
//! First all names are declared, with instances and generated blocks expanded. Then assignments and
//! procedures are evaluated. A procedure is run symbolically: variables hold operations on signals
//! in place of numbers, and both branches of a condition run and meet in a multiplexer. Constant
//! expressions, loops and functions need nothing extra, as operations on constants give constants.

mod access;
mod branch;
mod declare;
mod expression;
mod finish;
mod mask;
mod process;
mod routine;
mod scope;
mod statement;

use std::collections::BTreeMap;

use ferrite_base::{Diagnostic, Diagnostics, Interner, Span, Symbol};
use ferrite_ir::{Bits, Module, Register, Value, WireId};
use rustc_hash::FxHashMap;

use crate::syntax::tree::{Expr, Gate, ModuleTree, PortDirection, Routine, Sensitivity, Stmt};
use mask::Mask;
use process::Layer;

type Result<T> = std::result::Result<T, Diagnostic>;
type ScopeId = usize;
type VariableId = usize;
type RoutineId = usize;

/// Largest number of bits of a variable, with all its elements.
const MAX_BITS: u64 = 1 << 26;

/// What a name stands for.
#[derive(Clone, Debug)]
enum Entity {
    Variable(VariableId),
    Constant {
        bits: Bits,
        signed: bool,
    },
    Routine(RoutineId),
    Scope(ScopeId),
    /// The copies of a block in a generate loop.
    Loop(BTreeMap<i64, ScopeId>),
}

#[derive(Debug)]
struct Scope {
    parent: Option<ScopeId>,
    names: FxHashMap<Symbol, Entity>,
    /// Path before the names inside, with the last point.
    path: String,
    implicit_wires: bool,
    /// Whether the variables inside live only during a call.
    temporary: bool,
}

/// What drives some bits of a variable.
#[derive(Clone, Debug)]
struct Drive {
    lo: u32,
    width: u32,
    value: Value,
    span: Span,
}

#[derive(Debug)]
struct Variable {
    name: String,
    span: Span,
    /// Width of one element.
    width: u32,
    signed: bool,
    left: i64,
    right: i64,
    /// Ranges of an array.
    dimensions: Vec<(i64, i64)>,
    /// Width of all elements.
    total: u32,
    /// Whether procedures assign it.
    variable: bool,
    temporary: bool,
    direction: Option<PortDirection>,
    drives: Vec<Drive>,
    /// Value at power-on.
    initial: Option<Bits>,
    /// Whether reading an element of an array while it is written may give any value.
    any_on_collision: bool,
    /// Whether anything depends on its value outside of the procedure that assigns it.
    read: bool,
    /// Bits that keep their value in some case, with the place of the procedure.
    latches: Vec<(Mask, Span)>,
}

struct RoutineInfo<'a> {
    tree: &'a Routine,
    scope: ScopeId,
    /// Variables of the ports, in order.
    ports: Vec<(PortDirection, VariableId)>,
    /// All variables inside.
    locals: Vec<VariableId>,
    result: Option<VariableId>,
    /// Whether the variables inside are declared, which waits for the first call.
    ready: bool,
    /// Calls that are running.
    active: u32,
}

/// Something to evaluate once all names are known.
enum Work<'a> {
    Assign { scope: ScopeId, target: &'a Expr, value: &'a Expr },
    Declared { scope: ScopeId, variable: VariableId, value: &'a Expr },
    Initialized { scope: ScopeId, variable: VariableId, value: &'a Expr },
    Input { scope: ScopeId, port: VariableId, value: &'a Expr },
    Output { scope: ScopeId, port: VariableId, target: &'a Expr },
    Gate { scope: ScopeId, gate: &'a Gate },
    Always { scope: ScopeId, sensitivity: &'a Sensitivity, body: &'a Stmt },
    Initial { scope: ScopeId, body: &'a Stmt },
}

struct Elaborator<'a> {
    names: &'a mut Interner,
    problems: &'a mut Diagnostics,
    modules: FxHashMap<Symbol, &'a ModuleTree>,
    scopes: Vec<Scope>,
    variables: Vec<Variable>,
    routines: Vec<RoutineInfo<'a>>,
    work: Vec<(Work<'a>, Span)>,
    out: Module,
    /// Values of variables in the running procedure. Each branch has a layer of its own.
    layers: Vec<Layer>,
    /// Scopes of named blocks in procedures, by statement and outer scope.
    block_scopes: FxHashMap<(*const Stmt, ScopeId), ScopeId>,
    /// Iterations of loops in the running procedure.
    iterations: u32,
    /// Functions that are running, which may only assign their own variables.
    functions: u32,
    /// Whether `z` may appear: in the patterns of case statements, and in constants for them.
    z_allowed: bool,
    /// The variable and its first bit for each register of `out`.
    register_places: Vec<(VariableId, u32)>,
}

/// Elaborates a design. Without `top`, the only module that no other one uses is taken.
pub(crate) fn elaborate(
    trees: &[ModuleTree],
    top: Option<&str>,
    names: &mut Interner,
    problems: &mut Diagnostics,
) -> Option<Module> {
    let mut modules: FxHashMap<Symbol, &ModuleTree> = FxHashMap::default();
    for tree in trees {
        if modules.insert(tree.name, tree).is_some() {
            let name = names.name(tree.name);
            problems.error(tree.span, format!("the module `{name}` is defined twice"));
        }
    }
    let top = declare::find_top(trees, top, names, problems)?;
    let mut elaborator = Elaborator {
        names,
        problems,
        modules,
        scopes: Vec::new(),
        variables: Vec::new(),
        routines: Vec::new(),
        work: Vec::new(),
        out: Module::default(),
        layers: Vec::new(),
        block_scopes: FxHashMap::default(),
        iterations: 0,
        functions: 0,
        z_allowed: false,
        register_places: Vec::new(),
    };
    elaborator.run(top);
    (!elaborator.problems.has_errors()).then_some(elaborator.out)
}

fn error<T>(span: Span, message: impl Into<String>) -> Result<T> {
    Err(Diagnostic::error(span, message))
}

impl<'a> Elaborator<'a> {
    fn run(&mut self, top: &'a ModuleTree) {
        self.out.name = self.names.name(top.name).to_owned();
        let scope = match self.declare_module(top, Vec::new(), String::new(), 0) {
            Ok(scope) => scope,
            Err(problem) => return self.problems.push(problem),
        };
        if self.problems.has_errors() {
            return;
        }
        let work = std::mem::take(&mut self.work);
        for (item, _) in &work {
            self.declare_implicit(item);
        }
        for (item, span) in work {
            self.layers.clear();
            self.iterations = 0;
            self.functions = 0;
            if let Err(problem) = self.evaluate(&item, span) {
                self.problems.push(problem);
            }
        }
        if !self.problems.has_errors() {
            self.finish(top, scope);
        }
    }

    fn evaluate(&mut self, item: &Work<'a>, span: Span) -> Result<()> {
        match *item {
            Work::Assign { scope, target, value } => self.continuous(target, value, scope, span),
            Work::Declared { scope, variable, value } => {
                let value = self.sized(value, scope, self.variables[variable].total)?;
                self.drive_all(variable, value, span);
                Ok(())
            }
            Work::Initialized { scope, variable, value } => {
                let value = self.sized(value, scope, self.variables[variable].total)?;
                self.initialize(variable, value, &Mask::All, span)
            }
            Work::Input { scope, port, value } => {
                let value = self.sized(value, scope, self.variables[port].total)?;
                self.drive_all(port, value, span);
                Ok(())
            }
            Work::Output { scope, port, target } => {
                let value = self.read(port);
                let signed = self.variables[port].signed;
                self.drive_target(target, value, signed, scope, span)
            }
            Work::Gate { scope, gate } => self.gate(gate, scope, span),
            Work::Always { scope, sensitivity: Sensitivity::Any, body } => {
                self.combinational(body, scope)
            }
            Work::Always { scope, sensitivity: Sensitivity::Edges(edges), body } => {
                self.clocked(edges, body, scope, span)
            }
            Work::Initial { scope, body } => self.initial(body, scope),
        }
    }

    fn drive_all(&mut self, variable: VariableId, value: Value, span: Span) {
        let width = self.variables[variable].total;
        self.variables[variable].drives.push(Drive { lo: 0, width, value, span });
    }

    fn wire(&mut self, variable: VariableId) -> Value {
        self.out.graph.wire(WireId(variable as u32), self.variables[variable].total)
    }

    fn add_register(&mut self, variable: VariableId, lo: u32, register: Register, span: Span) {
        let width = register.width();
        let id = ferrite_ir::RegisterId(self.out.registers.len() as u32);
        self.out.registers.push(register);
        self.register_places.push((variable, lo));
        let value = self.out.graph.register(id, width);
        self.variables[variable].drives.push(Drive { lo, width, value, span });
    }
}
