//! The syntax tree.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};

#[derive(Debug)]
pub(crate) struct Expr {
    pub(crate) kind: ExprKind,
    pub(crate) span: Span,
    /// Number of expressions on the longest way down, which bounds recursion.
    pub(crate) depth: u32,
}

#[derive(Debug)]
pub(crate) enum ExprKind {
    Integer(i64),
    Real,
    Text(Symbol),
    /// A name, or a character with its quotes.
    Name(Symbol),
    /// `unit.name`, a field of a record, or something in a package.
    Member(Box<Expr>, Symbol),
    /// A call, an element, a part or a conversion, which all look alike.
    Apply(Box<Expr>, Vec<Association>),
    Attribute(Box<Expr>, Symbol),
    /// `mark'(value)`
    Qualified(Box<Expr>, Box<Expr>),
    Aggregate(Vec<Association>),
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<[Expr; 2]>),
    /// `left to right` or `left downto right`.
    Range {
        bounds: Box<[Expr; 2]>,
        descending: bool,
    },
    /// The other indices of an aggregate or case.
    Others,
    Open,
}

/// `choice | choice => value`, or only a value.
#[derive(Debug)]
pub(crate) struct Association {
    pub(crate) choices: Vec<Expr>,
    pub(crate) value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unary {
    Plus,
    Minus,
    Not,
    Abs,
    /// `??`, which makes a condition of a bit.
    Condition,
    Reduce(Logic),
}

/// A bitwise operation, with its result inverted if `invert`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Logic {
    pub(crate) kind: LogicKind,
    pub(crate) invert: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LogicKind {
    And,
    Or,
    Xor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shift {
    Left,
    Right,
    /// Right, with copies of the highest bit.
    RightSigned,
    RotateLeft,
    RotateRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binary {
    Logic(Logic),
    Compare(Comparison),
    /// `?=` and the like, whose result is a bit.
    Match(Comparison),
    Shift(Shift),
    Add,
    Sub,
    Concat,
    Mul,
    Div,
    Mod,
    Rem,
    Power,
}

/// A type mark with constraints.
#[derive(Debug)]
pub(crate) struct Subtype {
    pub(crate) mark: Expr,
    /// `range ...`
    pub(crate) range: Option<Expr>,
    /// Index ranges, first those of the array and then those of its elements.
    pub(crate) indices: Vec<Vec<Expr>>,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) enum TypeKind {
    Enumeration(Vec<(Symbol, Span)>),
    Integer(Expr),
    Array { index: ArrayIndex, element: Subtype },
    Record(Vec<(Vec<(Symbol, Span)>, Subtype)>),
}

#[derive(Debug)]
pub(crate) enum ArrayIndex {
    /// `range <>`, with the type of the index.
    Free(Expr),
    Range(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Constant,
    Signal,
    Variable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    In,
    Out,
    Inout,
}

/// Generics, ports or parameters.
#[derive(Debug)]
pub(crate) struct Interface {
    pub(crate) class: Option<Class>,
    pub(crate) name: Symbol,
    pub(crate) mode: Option<Mode>,
    pub(crate) subtype: Rc<Subtype>,
    pub(crate) default: Option<Rc<Expr>>,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) struct Routine {
    pub(crate) name: Symbol,
    pub(crate) parameters: Vec<Interface>,
    /// What a function returns.
    pub(crate) result: Option<Subtype>,
    pub(crate) body: Option<RoutineBody>,
}

#[derive(Debug)]
pub(crate) struct RoutineBody {
    pub(crate) declarations: Vec<Declaration>,
    pub(crate) statements: Vec<Stmt>,
}

#[derive(Debug)]
pub(crate) struct Declaration {
    pub(crate) kind: DeclarationKind,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) enum DeclarationKind {
    Type(Symbol, TypeKind),
    Subtype(Symbol, Subtype),
    Object { class: Class, names: Vec<(Symbol, Span)>, subtype: Subtype, value: Option<Expr> },
    Alias { name: Symbol, subtype: Option<Subtype>, value: Expr },
    Routine(Routine),
    Component(Component),
    Use(Vec<Expr>),
}

#[derive(Debug)]
pub(crate) struct Component {
    pub(crate) name: Symbol,
    pub(crate) generics: Vec<Interface>,
    pub(crate) ports: Vec<Interface>,
}

#[derive(Debug)]
pub(crate) struct Stmt {
    pub(crate) kind: StmtKind,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) enum StmtKind {
    /// Also what has no effect on hardware, such as `assert`.
    Null,
    Assign {
        /// Shared by all choices of a conditional assignment.
        target: Rc<Expr>,
        value: Expr,
        /// Whether it is `<=`.
        signal: bool,
    },
    If {
        arms: Vec<(Expr, Vec<Stmt>)>,
        otherwise: Option<Vec<Stmt>>,
    },
    Case(Case),
    Loop {
        label: Option<Symbol>,
        scheme: LoopScheme,
        body: Vec<Stmt>,
    },
    /// `exit`, or `next` if not `exit`.
    Jump {
        exit: bool,
        label: Option<Symbol>,
        condition: Option<Expr>,
    },
    Return(Option<Expr>),
    Call(Expr),
    /// `wait until`
    /// Until a condition holds, or forever.
    Wait(Option<Expr>),
}

#[derive(Debug)]
pub(crate) struct Case {
    pub(crate) subject: Expr,
    pub(crate) arms: Vec<(Vec<Expr>, Vec<Stmt>)>,
    /// Whether it is `case?`, where `-` in a choice matches anything.
    pub(crate) matching: bool,
}

#[derive(Debug)]
pub(crate) enum LoopScheme {
    For(Symbol, Expr),
    While(Expr),
    Forever,
}

#[derive(Debug)]
pub(crate) enum Sensitivity {
    All,
    List(Vec<Expr>),
    /// The process waits by itself.
    None,
}

/// Declarations and what runs side by side.
#[derive(Debug, Default)]
pub(crate) struct Body {
    pub(crate) declarations: Vec<Declaration>,
    pub(crate) items: Vec<Item>,
}

#[derive(Debug)]
pub(crate) struct Item {
    pub(crate) label: Option<Symbol>,
    pub(crate) kind: ItemKind,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) enum ItemKind {
    Process {
        sensitivity: Sensitivity,
        declarations: Vec<Declaration>,
        body: Vec<Stmt>,
    },
    Instance(Instance),
    GenerateFor {
        name: Symbol,
        range: Expr,
        body: Body,
    },
    /// The last arm has no condition if it is `else`.
    GenerateIf(Vec<(Option<Expr>, Body)>),
    GenerateCase {
        subject: Expr,
        arms: Vec<(Vec<Expr>, Body)>,
    },
    Block(Body),
}

#[derive(Debug)]
pub(crate) struct Instance {
    pub(crate) unit: Expr,
    /// Whether the unit is given as `entity`, and not as a component.
    pub(crate) direct: bool,
    pub(crate) architecture: Option<Symbol>,
    pub(crate) generics: Vec<Association>,
    pub(crate) ports: Vec<Association>,
}

/// Something that a file has at its outermost level, with the packages that it uses.
#[derive(Debug)]
pub(crate) struct Unit {
    pub(crate) kind: UnitKind,
    pub(crate) name: Symbol,
    pub(crate) uses: Vec<Expr>,
    pub(crate) span: Span,
}

#[derive(Debug)]
pub(crate) enum UnitKind {
    Entity { generics: Vec<Interface>, ports: Vec<Interface>, declarations: Vec<Declaration> },
    Architecture { entity: Symbol, body: Body },
    Package(Vec<Declaration>),
    PackageBody(Vec<Declaration>),
}
