//! The syntax tree.

use ferrite_base::{Span, Symbol};
use ferrite_ir::Bits;

#[derive(Clone, Debug)]
pub(crate) struct Expr {
    pub(crate) kind: ExprKind,
    pub(crate) span: Span,
    /// Number of expressions on the longest way down, which bounds recursion.
    pub(crate) depth: u32,
}

#[derive(Clone, Debug)]
pub(crate) enum ExprKind {
    Number {
        bits: Bits,
        signed: bool,
    },
    Text(Vec<u8>),
    /// All bits `0`, `1`, `x` or `z`, as wide as the surroundings need.
    Fill(u8),
    Name(Symbol),
    /// A name in a package.
    Scoped(Symbol, Symbol),
    /// A type, where one may stand in place of a value.
    Type(Box<DataType>),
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
    /// The function is a [`ExprKind::Name`] or [`ExprKind::Scoped`].
    Call(Box<Expr>, Vec<Connection>),
    SystemCall(Symbol, Vec<Expr>),
    /// `type'(value)`, `width'(value)` or `signed'(value)`.
    Cast(Box<[Expr; 2]>),
    /// `'{...}`, with the type before it if there is one.
    Pattern(Option<Box<Expr>>, Vec<(PatternKey, Expr)>),
    /// `'{count{...}}`
    RepeatPattern(Box<Expr>, Vec<Expr>),
    Inside(Box<Expr>, Vec<Expr>),
    /// `[low:high]` in the list of `inside`.
    ValueRange(Box<[Expr; 2]>),
    /// `{<<slice{...}}`, which reverses the order of the slices.
    Reverse(Option<Box<Expr>>, Vec<Expr>),
}

/// What an element of an assignment pattern is for.
#[derive(Clone, Debug)]
pub(crate) enum PatternKey {
    Position,
    Default,
    /// The name of a field or an index.
    Key(Expr),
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
    /// `==?`, where unknown bits on the right match anything.
    Matches,
    Differs,
    And,
    Xor,
    Xnor,
    Or,
    LogicalAnd,
    LogicalOr,
    Implies,
    Equivalent,
}

/// `[left:right]`
pub(crate) type Range = (Expr, Expr);

#[derive(Clone, Debug, Default)]
pub(crate) struct DataType {
    pub(crate) kind: TypeKind,
    /// `signed` or `unsigned`, if given.
    pub(crate) signed: Option<bool>,
    /// Ranges before the name, the outermost first.
    pub(crate) ranges: Vec<Range>,
}

#[derive(Clone, Debug, Default)]
pub(crate) enum TypeKind {
    /// Only a sign and ranges.
    #[default]
    Implicit,
    /// `logic`, or `bit` if `two_state`.
    Vector {
        two_state: bool,
    },
    /// `int` and others with a fixed width.
    Integer {
        width: u32,
        signed: bool,
        two_state: bool,
    },
    /// The type of the value.
    String,
    /// A name, with that of its package.
    Named(Option<Symbol>, Symbol),
    Enum(Box<EnumTree>),
    Struct(Box<StructTree>),
    Union(Box<StructTree>),
}

#[derive(Clone, Debug)]
pub(crate) struct EnumTree {
    pub(crate) base: Option<DataType>,
    pub(crate) names: Vec<(Symbol, Option<Expr>, Span)>,
}

#[derive(Clone, Debug)]
pub(crate) struct StructTree {
    pub(crate) packed: bool,
    pub(crate) fields: Vec<(DataType, Vec<Declarator>)>,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub(crate) struct Declaration {
    pub(crate) direction: Option<PortDirection>,
    /// Whether procedures assign it. Unknown for a port without `wire` or `reg`.
    pub(crate) variable: Option<bool>,
    /// The value of `supply0` and `supply1`.
    pub(crate) supply: Option<bool>,
    pub(crate) data_type: DataType,
    /// Whether an attribute accepts any value from reading an element while it is written.
    pub(crate) any_on_collision: bool,
    /// Whether each run of the block around it has its own copy.
    pub(crate) automatic: bool,
    pub(crate) names: Vec<Declarator>,
}

impl Declaration {
    /// Variables of a block that each run of it has anew.
    pub(crate) fn variables(data_type: DataType, names: Vec<Declarator>) -> Self {
        Self {
            direction: None,
            variable: Some(true),
            supply: None,
            data_type,
            any_on_collision: false,
            automatic: true,
            names,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Parameter {
    pub(crate) local: bool,
    pub(crate) name: Symbol,
    pub(crate) span: Span,
    /// `None` takes the type of the value.
    pub(crate) data_type: Option<DataType>,
    pub(crate) dimensions: Vec<Range>,
    pub(crate) value: Expr,
}

#[derive(Clone, Debug)]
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
    /// As `X`, and patterns may be ranges.
    Inside,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub(crate) enum StmtKind {
    Empty,
    Block {
        name: Option<Symbol>,
        items: Vec<Item>,
        body: Vec<Stmt>,
    },
    Assign {
        target: Expr,
        value: Expr,
        blocking: bool,
    },
    If {
        condition: Expr,
        then: Box<Stmt>,
        otherwise: Option<Box<Stmt>>,
        /// Whether the source promises that one branch is always taken.
        full: bool,
    },
    Case(Box<Case>),
    For {
        init: Vec<Stmt>,
        condition: Expr,
        step: Vec<Stmt>,
        body: Box<Stmt>,
    },
    /// A loop over all indices of an array.
    Foreach {
        array: Expr,
        variables: Vec<Option<(Symbol, Span)>>,
        body: Box<Stmt>,
    },
    /// `last` if the condition stands behind the body.
    While {
        condition: Expr,
        body: Box<Stmt>,
        last: bool,
    },
    Repeat {
        count: Expr,
        body: Box<Stmt>,
    },
    /// `unused` if `void'(...)` drops the result.
    Call {
        task: Expr,
        arguments: Vec<Connection>,
        unused: bool,
    },
    Return(Option<Expr>),
    Break,
    Continue,
    SystemCall {
        task: Symbol,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Rising,
    Falling,
}

#[derive(Clone, Debug)]
pub(crate) enum Sensitivity {
    /// `@*`, or signals without an edge.
    Any,
    Edges(Vec<(Edge, Expr)>),
}

/// The name of a port or parameter, if given, and its value, if given.
pub(crate) type Connection = (Option<Symbol>, Option<Expr>, Span);

#[derive(Clone, Debug)]
pub(crate) struct Instance {
    pub(crate) module: Symbol,
    pub(crate) name: Symbol,
    pub(crate) parameters: Vec<Connection>,
    pub(crate) ports: Vec<Connection>,
    /// Whether `.*` connects the other ports to signals with their names.
    pub(crate) wildcard: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Gate {
    /// The keyword.
    pub(crate) kind: Symbol,
    pub(crate) terminals: Vec<Expr>,
}

/// A function or a task.
#[derive(Clone, Debug)]
pub(crate) struct Routine {
    pub(crate) name: Symbol,
    /// Type of the result of a function.
    pub(crate) result: Option<DataType>,
    pub(crate) items: Vec<Item>,
    pub(crate) body: Vec<Stmt>,
}

#[derive(Clone, Debug)]
pub(crate) struct GenerateBlock {
    pub(crate) name: Option<Symbol>,
    pub(crate) items: Vec<Item>,
}

#[derive(Clone, Debug)]
pub(crate) enum ItemKind {
    Parameter(Parameter),
    TypeParameter {
        local: bool,
        name: Symbol,
        value: DataType,
    },
    Typedef(DataType, Declarator),
    /// A package, and a name in it or all of them.
    Import(Symbol, Option<Symbol>),
    /// `$error` and others outside of procedures, with the text.
    Message(Symbol, String),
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

#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub(crate) kind: ItemKind,
    pub(crate) span: Span,
}

#[derive(Clone, Debug)]
pub(crate) struct ModuleTree {
    pub(crate) name: Symbol,
    pub(crate) span: Span,
    /// Names of the ports in order.
    pub(crate) ports: Vec<(Symbol, Span)>,
    /// The same as expressions, for instances that connect signals with the same names.
    pub(crate) port_names: Vec<Expr>,
    pub(crate) items: Vec<Item>,
    /// Whether undeclared names may become wires.
    pub(crate) implicit_wires: bool,
}

#[derive(Debug)]
pub(crate) struct PackageTree {
    pub(crate) name: Symbol,
    pub(crate) span: Span,
    pub(crate) items: Vec<Item>,
}

/// Everything in the sources.
#[derive(Debug, Default)]
pub(crate) struct Design {
    pub(crate) modules: Vec<ModuleTree>,
    pub(crate) packages: Vec<PackageTree>,
    /// What stands outside of modules and packages.
    pub(crate) items: Vec<Item>,
}
