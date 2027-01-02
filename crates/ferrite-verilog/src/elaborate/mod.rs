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
mod flow;
mod mask;
mod other;
mod process;
mod routine;
mod scope;
mod statement;
mod typed;
mod types;

use std::collections::BTreeMap;
use std::rc::Rc;

use ferrite_base::{Diagnostic, Diagnostics, Interner, Span, Symbol};
use ferrite_ir::{Argument, Bits, Module, OtherLanguage, Part, Register, Value, WireId};
use rustc_hash::FxHashMap;

use crate::syntax::tree::{
    Design, Expr, Gate, Item, ModuleTree, PackageTree, PortDirection, Routine, Sensitivity, Stmt,
};
use declare::Override;
use mask::Mask;
use process::Layer;
use types::Type;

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
        data_type: Rc<Type>,
    },
    Type(Rc<Type>),
    Routine(RoutineId),
    Scope(ScopeId),
    /// The copies of a block in a generate loop.
    Loop(BTreeMap<i64, ScopeId>),
}

#[derive(Debug)]
struct Scope {
    parent: Option<ScopeId>,
    names: FxHashMap<Symbol, Entity>,
    /// Packages of which every name is visible.
    imports: Vec<ScopeId>,
    /// Names that come from a package, with its scope.
    imported: FxHashMap<Symbol, ScopeId>,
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
    data_type: Rc<Type>,
    /// Width of one element.
    width: u32,
    /// Ranges of an array.
    dimensions: Vec<(i64, i64)>,
    /// Width of all elements.
    total: u32,
    /// Whether procedures may assign it.
    variable: bool,
    /// Whether a continuous assignment or an instance may drive it.
    net: bool,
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
    /// Where it gets an initial value that is not constant.
    unknown_start: Option<Span>,
}

impl Variable {
    /// A wire without drivers.
    fn new(name: String, span: Span, data_type: Rc<Type>) -> Self {
        let mut dimensions = Vec::new();
        let mut element = &data_type;
        while let Some((left, right, inner)) = element.unpacked() {
            dimensions.push((left, right));
            element = inner;
        }
        Self {
            name,
            span,
            width: element.width,
            dimensions,
            total: data_type.width,
            data_type,
            variable: false,
            net: true,
            temporary: false,
            direction: None,
            drives: Vec::new(),
            initial: None,
            any_on_collision: false,
            read: false,
            latches: Vec::new(),
            unknown_start: None,
        }
    }
}

/// A port of a routine.
#[derive(Clone, Copy)]
struct RoutinePort<'a> {
    direction: PortDirection,
    name: Symbol,
    variable: VariableId,
    /// The value without an argument.
    default: Option<&'a Expr>,
}

struct RoutineInfo<'a> {
    tree: &'a Routine,
    scope: ScopeId,
    /// Variables of the ports, in order.
    ports: Vec<RoutinePort<'a>>,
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

/// A package, whose names are declared when something first needs one.
struct Package<'a> {
    tree: &'a PackageTree,
    scope: Option<ScopeId>,
    /// Whether its names are all declared.
    ready: bool,
}

struct Elaborator<'a> {
    names: &'a mut Interner,
    problems: &'a mut Diagnostics,
    modules: FxHashMap<Symbol, &'a ModuleTree>,
    packages: FxHashMap<Symbol, Package<'a>>,
    /// The scope of what stands outside of modules and packages.
    unit: ScopeId,
    /// Values of input ports that an instance leaves out.
    defaults: FxHashMap<VariableId, &'a Expr>,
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
    /// Loops that are running in the procedure or routine.
    loops: u32,
    /// Conditions around the running statement that come from leaving early.
    guards: u32,
    /// Variables that tell whether a statement left, by [`flow::Exit`].
    exits: [Option<VariableId>; 3],
    /// Results of the routines that are running.
    results: Vec<Option<VariableId>>,
    /// Functions that are running, which may only assign their own variables.
    functions: u32,
    /// Whether `z` may appear: in the patterns of case statements, and in constants for them.
    z_allowed: bool,
    /// The variable and its first bit for each register of `out`.
    register_places: Vec<(VariableId, u32)>,
    others: &'a dyn OtherLanguage,
    /// Instances of modules in another language.
    parts: Vec<Part>,
}

/// The modules that instances name.
pub(crate) fn used_modules(design: &Design) -> Vec<Symbol> {
    declare::used_modules(&design.modules)
}

/// Elaborates a design. Without `top`, the only module that no other one uses is taken. The
/// `arguments` are for its parameters.
pub(crate) fn elaborate(
    design: &Design,
    top: Option<&str>,
    arguments: &[Argument],
    others: &dyn OtherLanguage,
    names: &mut Interner,
    problems: &mut Diagnostics,
) -> Option<Module> {
    let mut modules: FxHashMap<Symbol, &ModuleTree> = FxHashMap::default();
    for tree in &design.modules {
        if modules.insert(tree.name, tree).is_some() {
            let name = names.name(tree.name);
            problems.error(tree.span, format!("the module `{name}` is defined twice"));
        }
    }
    let mut packages: FxHashMap<Symbol, Package<'_>> = FxHashMap::default();
    for tree in &design.packages {
        if packages.insert(tree.name, Package { tree, scope: None, ready: false }).is_some() {
            let name = names.name(tree.name);
            problems.error(tree.span, format!("the package `{name}` is defined twice"));
        }
    }
    let top = declare::find_top(&design.modules, top, names, problems)?;
    let arguments = other::overrides(top, arguments, names);
    let mut elaborator = Elaborator {
        names,
        problems,
        modules,
        packages,
        unit: 0,
        defaults: FxHashMap::default(),
        scopes: Vec::new(),
        variables: Vec::new(),
        routines: Vec::new(),
        work: Vec::new(),
        out: Module::default(),
        layers: Vec::new(),
        block_scopes: FxHashMap::default(),
        iterations: 0,
        loops: 0,
        guards: 0,
        exits: [None; 3],
        results: Vec::new(),
        functions: 0,
        z_allowed: false,
        register_places: Vec::new(),
        others,
        parts: Vec::new(),
    };
    elaborator.run(&design.items, top, &arguments);
    (!elaborator.problems.has_errors()).then_some(elaborator.out)
}

fn error<T>(span: Span, message: impl Into<String>) -> Result<T> {
    Err(Diagnostic::error(span, message))
}

impl<'a> Elaborator<'a> {
    fn run(
        &mut self,
        items: &'a [Item],
        top: &'a ModuleTree,
        arguments: &'a [(Option<Symbol>, Expr)],
    ) {
        self.out.name = self.names.name(top.name).to_owned();
        self.unit = self.add_scope(None, String::new());
        self.declare_items(items, self.unit, &mut Vec::new(), 0);
        let scope = self.unit;
        let overrides = arguments.iter().map(|(name, value)| Override {
            name: *name,
            value,
            scope,
            span: top.span,
        });
        let scope = match self.declare_module(top, overrides.collect(), String::new(), 0) {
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
            (self.loops, self.guards) = (0, 0);
            self.results.clear();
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
                let data_type = self.variables[variable].data_type.clone();
                let value = self.typed(value, scope, &data_type)?;
                self.drive_all(variable, value, span);
                Ok(())
            }
            Work::Initialized { scope, variable, value } => {
                let data_type = self.variables[variable].data_type.clone();
                let value = self.typed(value, scope, &data_type)?;
                self.initialize(variable, value, &Mask::All, span)
            }
            Work::Input { scope, port, value } => {
                let data_type = self.variables[port].data_type.clone();
                let value = self.typed(value, scope, &data_type)?;
                self.drive_all(port, value, span);
                Ok(())
            }
            Work::Output { scope, port, target } => {
                let value = self.read(port);
                let data_type = self.variables[port].data_type.clone();
                let value = self.convert_for(target, value, &data_type, scope)?;
                self.drive_target(target, value, scope, span)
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
