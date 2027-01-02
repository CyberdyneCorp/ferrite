//! From syntax trees to a flat module.
//!
//! Entities are expanded where they are used, in the order of the source, as VHDL declares
//! everything before its use. A process is run symbolically: variables hold operations on signals in
//! place of numbers, and both branches of a condition run and meet in a multiplexer. Constant
//! expressions, loops and functions need nothing extra, as operations on constants give constants.

mod aggregate;
mod attribute;
mod branch;
mod builtin;
mod call;
mod clock;
mod convert;
mod declare;
mod expression;
mod finish;
mod flow;
mod generate;
mod instance;
mod integer;
mod mask;
mod moving;
mod name;
mod operator;
mod other;
mod place;
mod process;
mod scope;
mod standard;
mod statement;
mod types;

use std::collections::BTreeSet;
use std::rc::Rc;

use ferrite_base::{Diagnostic, Diagnostics, Interner, SourceMap, Span, Symbol};
use ferrite_ir::{Argument, Bits, Module, OtherLanguage, Part, Value, WireId};
use rustc_hash::FxHashMap;

use crate::syntax::tree::{Component, Mode, Unit};
use builtin::Builtin;
use call::RoutineInfo;
use flow::{Frame, Jump};
use place::Place;
use process::Layer;
use types::{Enumeration, Type};

type Result<T> = std::result::Result<T, Diagnostic>;
type ScopeId = usize;
type VariableId = usize;
type RoutineId = usize;

/// Largest number of bits of a signal, with all its elements.
const MAX_BITS: u64 = 1 << 26;

/// Expressions and statements inside each other, through all calls. The parser allows fewer.
const MAX_DEPTH: u32 = 4000;

/// A value with its type. The bounds of arrays are always known.
#[derive(Clone, Debug)]
struct Typed {
    value: Value,
    ty: Type,
}

/// Something that several declarations may give the same name.
#[derive(Clone, Debug)]
enum Callable {
    Literal(Rc<Enumeration>, usize),
    Routine(RoutineId),
    Builtin(Builtin),
}

/// What a name stands for.
#[derive(Clone, Debug)]
enum Entity<'a> {
    /// A signal or variable.
    Object(VariableId),
    /// A constant, a generic or a parameter of a function.
    Value(Typed),
    /// An alias or a parameter that a procedure assigns.
    Place(Rc<Place>),
    Type(Type),
    Overloads(Vec<Callable>),
    Component(&'a Component),
    /// The label of something, or a constant whose value comes later.
    Label,
}

#[derive(Debug)]
struct Scope<'a> {
    parent: Option<ScopeId>,
    names: FxHashMap<Symbol, Entity<'a>>,
    /// Packages whose names are all visible.
    packages: Vec<ScopeId>,
    /// Single names that `use` makes visible.
    imports: FxHashMap<Symbol, Entity<'a>>,
    /// Path before the names inside, with the last point.
    path: String,
}

/// What drives some bits of a signal or variable.
#[derive(Clone, Debug)]
struct Drive {
    lo: u32,
    width: u32,
    value: Value,
    span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectClass {
    Signal,
    /// A variable of a process, which keeps its value.
    Variable,
    /// Something that lives only during a call.
    Temporary,
}

#[derive(Debug)]
struct Variable {
    name: String,
    span: Span,
    ty: Type,
    /// Number of bits.
    total: u32,
    class: ObjectClass,
    /// Of a port.
    mode: Option<Mode>,
    /// Its name in the module, unless it is temporary.
    wire: Option<WireId>,
    drives: Vec<Drive>,
    /// Value at power-on.
    initial: Option<Bits>,
    /// Whether anything reads it.
    read: bool,
}

struct Elaborator<'a> {
    names: &'a mut Interner,
    sources: &'a SourceMap,
    problems: &'a mut Diagnostics,
    units: &'a [Unit],
    scopes: Vec<Scope<'a>>,
    variables: Vec<Variable>,
    routines: Vec<RoutineInfo<'a>>,
    standard: standard::Standard,
    /// Packages that have been read, and `None` for those that are being read.
    packages: FxHashMap<Symbol, Option<ScopeId>>,
    out: Module,
    /// Values of variables in the running process. Each branch has a layer of its own.
    layers: Vec<Layer>,
    /// Calls that are running.
    frames: Vec<Frame>,
    /// Loops that are running.
    jumps: Vec<Jump>,
    /// Signals that the running process has read.
    reads: BTreeSet<VariableId>,
    /// Expressions and statements around the one that is being run, through all calls.
    depth: u32,
    /// Iterations and calls in the running process.
    steps: u32,
    /// Entities around the one that is being expanded.
    hierarchy: Vec<Symbol>,
    /// Copies that `generate` and instances made.
    copies: u32,
    /// The variable and its first bit for each register of `out`.
    register_places: Vec<(VariableId, u32)>,
    others: &'a dyn OtherLanguage,
    /// Instances of modules in another language.
    parts: Vec<Part>,
}

/// Names of all entities.
pub(crate) fn entities(units: &[Unit]) -> impl Iterator<Item = Symbol> + Clone {
    instance::entities(units).map(|unit| unit.name)
}

/// The units that instances name.
pub(crate) fn used_units(units: &[Unit]) -> Vec<Symbol> {
    instance::used_units(units)
}

/// Elaborates a design. Without `top`, the only entity that no other one uses is taken. The
/// `arguments` are for its generics.
pub(crate) fn elaborate(
    units: &[Unit],
    top: Option<&str>,
    arguments: &[Argument],
    others: &dyn OtherLanguage,
    names: &mut Interner,
    sources: &SourceMap,
    problems: &mut Diagnostics,
) -> Option<Module> {
    instance::check_units(units, names, problems);
    let top = instance::find_top(units, top, names, problems)?;
    let mut scopes = Vec::new();
    let standard = standard::Standard::new(names, &mut scopes);
    let mut elaborator = Elaborator {
        names,
        sources,
        problems,
        units,
        scopes,
        variables: Vec::new(),
        routines: Vec::new(),
        standard,
        packages: FxHashMap::default(),
        out: Module::default(),
        layers: Vec::new(),
        frames: Vec::new(),
        jumps: Vec::new(),
        reads: BTreeSet::new(),
        depth: 0,
        steps: 0,
        hierarchy: Vec::new(),
        copies: 0,
        register_places: Vec::new(),
        others,
        parts: Vec::new(),
    };
    elaborator.run(top, arguments);
    (!elaborator.problems.has_errors()).then_some(elaborator.out)
}

fn error<T>(span: Span, message: impl Into<String>) -> Result<T> {
    Err(Diagnostic::error(span, message))
}

impl Elaborator<'_> {
    fn report(&mut self, result: Result<()>) {
        if let Err(problem) = result {
            self.problems.push(problem);
        }
    }

    /// The bits of a value, if it is constant.
    fn constant_of(&self, value: &Typed) -> Option<&Bits> {
        self.out.graph.constant_of(value.value)
    }

    /// The number that an integer or enumeration has, if it is constant.
    fn number_of(&self, value: &Typed) -> Option<i64> {
        self.constant_of(value)?.to_i64(value.ty.is_signed())
    }

    /// Runs `f` one level deeper, which calls make possible without limit.
    fn nested<T>(&mut self, span: Span, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth >= MAX_DEPTH {
            return error(span, "this is nested too deeply");
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn typed_bit(&self, value: Value, ty: &Type) -> Typed {
        Typed { value, ty: ty.clone() }
    }

    fn boolean(&self, value: Value) -> Typed {
        self.typed_bit(value, &self.standard.boolean)
    }
}
