//! Words with a meaning in Verilog-2005 and in SystemVerilog. Each has the symbol of its position in
//! the list.

use ferrite_base::{Interner, Symbol};

macro_rules! keywords {
    ($($name:ident = $text:literal,)* ; $($new:ident = $new_text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum Position { $($name,)* $($new,)* COUNT }
        $(pub(crate) const $name: Symbol = Symbol(Position::$name as u32);)*
        $(pub(crate) const $new: Symbol = Symbol(Position::$new as u32);)*
        const TEXTS: &[&str] = &[$($text,)* $($new_text,)*];
        /// Number of keywords of Verilog-2005, which come first.
        const VERILOG: u32 = [$($text,)*].len() as u32;
        const COUNT: u32 = Position::COUNT as u32;
    };
}

keywords! {
    ALWAYS = "always", AND = "and", ASSIGN = "assign", AUTOMATIC = "automatic", BEGIN = "begin",
    BUF = "buf", BUFIF0 = "bufif0", BUFIF1 = "bufif1", CASE = "case", CASEX = "casex",
    CASEZ = "casez", CELL = "cell", CMOS = "cmos", CONFIG = "config", DEASSIGN = "deassign",
    DEFAULT = "default", DEFPARAM = "defparam", DESIGN = "design", DISABLE = "disable",
    EDGE = "edge", ELSE = "else", END = "end", ENDCASE = "endcase", ENDCONFIG = "endconfig",
    ENDFUNCTION = "endfunction", ENDGENERATE = "endgenerate", ENDMODULE = "endmodule",
    ENDPRIMITIVE = "endprimitive", ENDSPECIFY = "endspecify", ENDTABLE = "endtable",
    ENDTASK = "endtask", EVENT = "event", FOR = "for", FORCE = "force", FOREVER = "forever",
    FORK = "fork", FUNCTION = "function", GENERATE = "generate", GENVAR = "genvar",
    HIGHZ0 = "highz0", HIGHZ1 = "highz1", IF = "if", IFNONE = "ifnone", INCDIR = "incdir",
    INCLUDE = "include", INITIAL = "initial", INOUT = "inout", INPUT = "input",
    INSTANCE = "instance", INTEGER = "integer", JOIN = "join", LARGE = "large",
    LIBLIST = "liblist", LIBRARY = "library", LOCALPARAM = "localparam",
    MACROMODULE = "macromodule", MEDIUM = "medium", MODULE = "module", NAND = "nand",
    NEGEDGE = "negedge", NMOS = "nmos", NOR = "nor", NOSHOWCANCELLED = "noshowcancelled",
    NOT = "not", NOTIF0 = "notif0", NOTIF1 = "notif1", OR = "or", OUTPUT = "output",
    PARAMETER = "parameter", PMOS = "pmos", POSEDGE = "posedge", PRIMITIVE = "primitive",
    PULL0 = "pull0", PULL1 = "pull1", PULLDOWN = "pulldown", PULLUP = "pullup",
    PULSESTYLE_ONDETECT = "pulsestyle_ondetect", PULSESTYLE_ONEVENT = "pulsestyle_onevent",
    RCMOS = "rcmos", REAL = "real", REALTIME = "realtime", REG = "reg", RELEASE = "release",
    REPEAT = "repeat", RNMOS = "rnmos", RPMOS = "rpmos", RTRAN = "rtran", RTRANIF0 = "rtranif0",
    RTRANIF1 = "rtranif1", SCALARED = "scalared", SHOWCANCELLED = "showcancelled",
    SIGNED = "signed", SMALL = "small", SPECIFY = "specify", SPECPARAM = "specparam",
    STRONG0 = "strong0", STRONG1 = "strong1", SUPPLY0 = "supply0", SUPPLY1 = "supply1",
    TABLE = "table", TASK = "task", TIME = "time", TRAN = "tran", TRANIF0 = "tranif0",
    TRANIF1 = "tranif1", TRI = "tri", TRI0 = "tri0", TRI1 = "tri1", TRIAND = "triand",
    TRIOR = "trior", TRIREG = "trireg", UNSIGNED = "unsigned", USE = "use", UWIRE = "uwire",
    VECTORED = "vectored", WAIT = "wait", WAND = "wand", WEAK0 = "weak0", WEAK1 = "weak1",
    WHILE = "while", WIRE = "wire", WOR = "wor", XNOR = "xnor", XOR = "xor",
    ;
    ACCEPT_ON = "accept_on", ALIAS = "alias", ALWAYS_COMB = "always_comb", ALWAYS_FF = "always_ff",
    ALWAYS_LATCH = "always_latch", ASSERT = "assert", ASSUME = "assume", BEFORE = "before",
    BIND = "bind", BINS = "bins", BINSOF = "binsof", BIT = "bit", BREAK = "break", BYTE = "byte",
    CHANDLE = "chandle", CHECKER = "checker", CLASS = "class", CLOCKING = "clocking",
    CONST = "const", CONSTRAINT = "constraint", CONTEXT = "context", CONTINUE = "continue",
    COVER = "cover", COVERGROUP = "covergroup", COVERPOINT = "coverpoint", CROSS = "cross",
    DIST = "dist", DO = "do", ENDCHECKER = "endchecker", ENDCLASS = "endclass",
    ENDCLOCKING = "endclocking", ENDGROUP = "endgroup", ENDINTERFACE = "endinterface",
    ENDPACKAGE = "endpackage", ENDPROGRAM = "endprogram", ENDPROPERTY = "endproperty",
    ENDSEQUENCE = "endsequence", ENUM = "enum", EVENTUALLY = "eventually", EXPECT = "expect",
    EXPORT = "export", EXTENDS = "extends", EXTERN = "extern", FINAL = "final",
    FIRST_MATCH = "first_match", FOREACH = "foreach", FORKJOIN = "forkjoin", GLOBAL = "global",
    IFF = "iff", IGNORE_BINS = "ignore_bins", ILLEGAL_BINS = "illegal_bins",
    IMPLEMENTS = "implements", IMPLIES = "implies", IMPORT = "import", INSIDE = "inside",
    INT = "int", INTERCONNECT = "interconnect", INTERFACE = "interface", INTERSECT = "intersect",
    JOIN_ANY = "join_any", JOIN_NONE = "join_none", LET = "let", LOCAL = "local", LOGIC = "logic",
    LONGINT = "longint", MATCHES = "matches", MODPORT = "modport", NETTYPE = "nettype", NEW = "new",
    NEXTTIME = "nexttime", NULL = "null", PACKAGE = "package", PACKED = "packed",
    PRIORITY = "priority", PROGRAM = "program", PROPERTY = "property", PROTECTED = "protected",
    PURE = "pure", RAND = "rand", RANDC = "randc", RANDCASE = "randcase",
    RANDSEQUENCE = "randsequence", REF = "ref", REJECT_ON = "reject_on", RESTRICT = "restrict",
    RETURN = "return", S_ALWAYS = "s_always", S_EVENTUALLY = "s_eventually",
    S_NEXTTIME = "s_nexttime", S_UNTIL = "s_until", S_UNTIL_WITH = "s_until_with",
    SEQUENCE = "sequence", SHORTINT = "shortint", SHORTREAL = "shortreal", SOFT = "soft",
    SOLVE = "solve", STATIC = "static", STRING = "string", STRONG = "strong", STRUCT = "struct",
    SUPER = "super", SYNC_ACCEPT_ON = "sync_accept_on", SYNC_REJECT_ON = "sync_reject_on",
    TAGGED = "tagged", THIS = "this", THROUGHOUT = "throughout", TIMEPRECISION = "timeprecision",
    TIMEUNIT = "timeunit", TYPE = "type", TYPEDEF = "typedef", UNION = "union", UNIQUE = "unique",
    UNIQUE0 = "unique0", UNTIL = "until", UNTIL_WITH = "until_with", UNTYPED = "untyped",
    VAR = "var", VIRTUAL = "virtual", VOID = "void", WAIT_ORDER = "wait_order", WEAK = "weak",
    WILDCARD = "wildcard", WITH = "with", WITHIN = "within",
}

/// An interner in which the keywords have their fixed symbols.
pub(crate) fn interner() -> Interner {
    let mut interner = Interner::default();
    for text in TEXTS {
        interner.intern(text);
    }
    interner
}

/// Whether a symbol is a keyword, of Verilog-2005 or also of SystemVerilog.
pub(crate) fn is_keyword(symbol: Symbol, system: bool) -> bool {
    symbol.0 < if system { COUNT } else { VERILOG }
}
