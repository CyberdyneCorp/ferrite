//! The syntax tree.

use ferrite_base::{Span, Symbol};
use ferrite_ir::Bits;

#[derive(Debug)]
pub(crate) struct Expr {
    pub(crate) kind: ExprKind,
    pub(crate) span: Span,
    /// Number of expressions on the longest way down, which bounds recursion.
    pub(crate) depth: u32,
}

#[derive(Debug)]
pub(crate) enum ExprKind {
    Number {
        bits: Bits,
        signed: bool,
    },
    Text(Vec<u8>),
    Name(Symbol),
    /// A name inside an instance or a named block.
    Member(Box<Expr>, Symbol),
    Index(Box<Expr>, Box<Expr>),
    /// `[high:low]`
    Range(Box<[Expr; 3]>),
    /// `[start +: width]`, or with `-:` if `down`.
    Part {
        parts: Box<[Expr; 3]>,
        down: bool,
    },
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<[Expr; 2]>),
    Conditional(Box<[Expr; 3]>),
    Concat(Vec<Expr>),
    Repeat(Box<Expr>, Vec<Expr>),
    Call(Symbol, Vec<Expr>),
    SystemCall(Symbol, Vec<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unary {
    Plus,
    Minus,
    Not,
    LogicalNot,
    And,
    Nand,
    Or,
    Nor,
    Xor,
    Xnor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binary {
    Power,
    Mul,
    Div,
    Rem,
    Add,
    Sub,
    ShiftLeft,
    ShiftRight,
    ShiftRightSigned,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    And,
    Xor,
    Xnor,
    Or,
    LogicalAnd,
    LogicalOr,
}

/// `[left:right]`
pub(crate) type Range = (Expr, Expr);

#[derive(Debug, Default)]
pub(crate) struct DataType {
    pub(crate) signed: bool,
    pub(crate) range: Option<Range>,
    /// Whether `integer` or `time` gave the width.
    pub(crate) integer: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct Declarator {
    pub(crate) name: Symbol,
    pub(crate) span: Span,
    /// Ranges after the name, which make an array.
    pub(crate) dimensions: Vec<Range>,
    pub(crate) value: Option<Expr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PortDirection {
    Input,
    Output,
    Inout,
}

#[derive(Debug)]
pub(crate) struct Declaration {
    pub(crate) direction: Option<PortDirection>,
    /// Whether procedures assign it. Unknown for a port without `wire` or `reg`.
    pub(crate) variable: Option<bool>,
    /// The value of `supply0` and `supply1`.
    pub(crate) supply: Option<bool>,
    pub(crate) data_type: DataType,
    /// Whether an attribute accepts any value from reading an element while it is written.
    pub(crate) any_on_collision: bool,
    pub(crate) names: Vec<Declarator>,
}

#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) local: bool,
    pub(crate) name: Symbol,
    pub(crate) span: Span,
    /// `None` takes the type of the value.
    pub(crate) data_type: Option<DataType>,
    pub(crate) value: Expr,
}

#[derive(Debug)]
pub(crate) struct Stmt {
    pub(crate) kind: StmtKind,
    pub(crate) span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaseKind {
    Plain,
    /// `?` and `z` match anything.
    Z,
    /// Also `x` matches anything.
    X,
}

#[derive(Debug)]
pub(crate) struct Case {
    pub(crate) kind: CaseKind,
    pub(crate) subject: Expr,
    /// Patterns and what they start. The default has no patterns.
    pub(crate) arms: Vec<(Vec<Expr>, Stmt)>,
    /// Whether an attribute promises that one arm always matches.
    pub(crate) full: bool,
    /// Whether an attribute promises that at most one arm matches.
    pub(crate) parallel: bool,
}

#[derive(Debug)]
pub(crate) enum StmtKind {
    Empty,
    Block { name: Option<Symbol>, items: Vec<Item>, body: Vec<Stmt> },
    Assign { target: Expr, value: Expr, blocking: bool },
    If { condition: Expr, then: Box<Stmt>, otherwise: Option<Box<Stmt>> },
    Case(Box<Case>),
    For { init: Box<Stmt>, condition: Expr, step: Box<Stmt>, body: Box<Stmt> },
    While { condition: Expr, body: Box<Stmt> },
    Repeat { count: Expr, body: Box<Stmt> },
    Call { task: Symbol, arguments: Vec<Expr> },
    SystemCall { task: Symbol },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Rising,
    Falling,
}

#[derive(Debug)]
pub(crate) enum Sensitivity {
    /// `@*`, or signals without an edge.
    Any,
    Edges(Vec<(Edge, Expr)>),
}

/// The name of a port or parameter, if given, and its value, if given.
pub(crate) type Connection = (Option<Symbol>, Option<Expr>, Span);

#[derive(Debug)]
pub(crate) struct Instance {
    pub(crate) module: Symbol,
    pub(crate) name: Symbol,
    pub(crate) parameters: Vec<Connection>,
    pub(crate) ports: Vec<Connection>,
}

#[derive(Debug)]
pub(crate) struct Gate {
    /// The keyword.
    pub(crate) kind: Symbol,
    pub(crate) terminals: Vec<Expr>,
}

/// A function or a task.
#[derive(Debug)]
pub(crate) struct Routine {
    pub(crate) name: Symbol,
    /// Type of the result of a function.
    pub(crate) result: Option<DataType>,
    pub(crate) items: Vec<Item>,
    pub(crate) body: Vec<Stmt>,
}

#[derive(Debug)]
pub(crate) struct GenerateBlock {
    pub(crate) name: Option<Symbol>,
    pub(crate) items: Vec<Item>,
}

#[derive(Debug)]
pub(crate) enum ItemKind {
    Parameter(Parameter),
    Declaration(Declaration),
    /// Loops declare their variable themselves.
    Genvar,
    Assign(Expr, Expr),
    Always(Sensitivity, Stmt),
    Initial(Stmt),
    Instance(Instance),
    Gate(Gate),
    Routine(Routine),
    GenerateFor {
        variable: Symbol,
        init: Expr,
        condition: Expr,
        step: Expr,
        body: GenerateBlock,
    },
    GenerateIf {
        condition: Expr,
        then: GenerateBlock,
        otherwise: Option<GenerateBlock>,
    },
    GenerateCase {
        subject: Expr,
        arms: Vec<(Vec<Expr>, GenerateBlock)>,
    },
    GenerateBlock(GenerateBlock),
}

#[derive(Debug)]
pub(crate) struct Item {
    pub(crate) kind: ItemKind,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) struct ModuleTree {
    pub(crate) name: Symbol,
    pub(crate) span: Span,
    /// Names of the ports in order.
    pub(crate) ports: Vec<(Symbol, Span)>,
    pub(crate) items: Vec<Item>,
    /// Whether undeclared names may become wires.
    pub(crate) implicit_wires: bool,
}
