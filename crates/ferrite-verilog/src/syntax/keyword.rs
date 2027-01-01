//! Words with a meaning in Verilog-2005. Each has the symbol of its position in the list.

use ferrite_base::{Interner, Symbol};

macro_rules! keywords {
    ($($name:ident = $text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum Position { $($name,)* COUNT }
        $(pub(crate) const $name: Symbol = Symbol(Position::$name as u32);)*
        const TEXTS: &[&str] = &[$($text,)*];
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
}

/// An interner in which the keywords have their fixed symbols.
pub(crate) fn interner() -> Interner {
    let mut interner = Interner::default();
    for text in TEXTS {
        interner.intern(text);
    }
    interner
}

/// Whether a symbol is a keyword.
pub(crate) fn is_keyword(symbol: Symbol) -> bool {
    symbol.0 < COUNT
}
