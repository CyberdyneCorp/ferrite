//! Reserved words of VHDL-2008. Each has the symbol of its position in the list.

use ferrite_base::{Interner, Symbol};

macro_rules! keywords {
    ($($name:ident = $text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum Position { $($name,)* COUNT }
        $(#[allow(dead_code)] pub(crate) const $name: Symbol = Symbol(Position::$name as u32);)*
        const TEXTS: &[&str] = &[$($text,)*];
        const COUNT: u32 = Position::COUNT as u32;
    };
}

keywords! {
    ABS = "abs", ACCESS = "access", AFTER = "after", ALIAS = "alias", ALL = "all", AND = "and",
    ARCHITECTURE = "architecture", ARRAY = "array", ASSERT = "assert", ATTRIBUTE = "attribute",
    BEGIN = "begin", BLOCK = "block", BODY = "body", BUFFER = "buffer", BUS = "bus", CASE = "case",
    COMPONENT = "component", CONFIGURATION = "configuration", CONSTANT = "constant",
    CONTEXT = "context", DISCONNECT = "disconnect", DOWNTO = "downto", ELSE = "else",
    ELSIF = "elsif", END = "end", ENTITY = "entity", EXIT = "exit", FILE = "file", FOR = "for",
    FORCE = "force", FUNCTION = "function", GENERATE = "generate", GENERIC = "generic",
    GROUP = "group", GUARDED = "guarded", IF = "if", IMPURE = "impure", IN = "in",
    INERTIAL = "inertial", INOUT = "inout", IS = "is", LABEL = "label", LIBRARY = "library",
    LINKAGE = "linkage", LITERAL = "literal", LOOP = "loop", MAP = "map", MOD = "mod",
    NAND = "nand", NEW = "new", NEXT = "next", NOR = "nor", NOT = "not", NULL = "null", OF = "of",
    ON = "on", OPEN = "open", OR = "or", OTHERS = "others", OUT = "out", PACKAGE = "package",
    PORT = "port", POSTPONED = "postponed", PROCEDURE = "procedure", PROCESS = "process",
    PROTECTED = "protected", PURE = "pure", RANGE = "range", RECORD = "record",
    REGISTER = "register", REJECT = "reject", RELEASE = "release", REM = "rem", REPORT = "report",
    RETURN = "return", ROL = "rol", ROR = "ror", SELECT = "select", SEVERITY = "severity",
    SHARED = "shared", SIGNAL = "signal", SLA = "sla", SLL = "sll", SRA = "sra", SRL = "srl",
    SUBTYPE = "subtype", THEN = "then", TO = "to", TRANSPORT = "transport", TYPE = "type",
    UNAFFECTED = "unaffected", UNITS = "units", UNTIL = "until", USE = "use",
    VARIABLE = "variable", WAIT = "wait", WHEN = "when", WHILE = "while", WITH = "with",
    XNOR = "xnor", XOR = "xor",
}

/// An interner in which the reserved words have their fixed symbols.
pub(crate) fn interner() -> Interner {
    let mut interner = Interner::default();
    for text in TEXTS {
        interner.intern(text);
    }
    interner
}

/// Whether a symbol is a reserved word.
pub(crate) fn is_keyword(symbol: Symbol) -> bool {
    symbol.0 < COUNT
}
