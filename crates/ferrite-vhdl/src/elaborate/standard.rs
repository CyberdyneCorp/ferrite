//! The packages that are built in: `standard`, `std_logic_1164` and `numeric_std`.

use std::rc::Rc;

use ferrite_base::{Interner, Symbol};
use rustc_hash::FxHashMap;

use super::builtin::{Builtin, LOGIC_FUNCTIONS, NUMERIC_FUNCTIONS, STANDARD_FUNCTIONS};
use super::types::{ArrayBase, ArrayKind, Encoding, Enumeration, IntegerBase, Type};
use super::{Callable, Entity, Scope, ScopeId};

/// Types with a meaning for the language, and the scopes of the packages.
pub(super) struct Standard {
    pub(super) scope: ScopeId,
    pub(super) work: Symbol,
    pub(super) packages: FxHashMap<(Symbol, Symbol), ScopeId>,
    pub(super) boolean: Type,
    pub(super) bit: Type,
    pub(super) integer: Type,
    pub(super) bit_vector: Type,
    pub(super) logic: Type,
    pub(super) logic_vector: Type,
    pub(super) unsigned: Type,
    pub(super) signed: Type,
}

/// Fills the scope of a package.
struct Builder<'a, 'b> {
    names: &'a mut Interner,
    scope: Scope<'b>,
}

fn enumeration(names: &mut Interner, name: &str, list: &[String], encoding: Encoding) -> Type {
    let literals = list.iter().map(|literal| names.intern(literal)).collect();
    Type::Enumeration(Rc::new(Enumeration { name: name.to_owned(), literals, encoding }))
}

fn characters(text: impl Iterator<Item = char>) -> Vec<String> {
    text.map(|c| format!("'{c}'")).collect()
}

fn array(name: &str, kind: ArrayKind, index: &Type, element: &Type) -> Type {
    let base = ArrayBase { name: name.to_owned(), index: index.clone(), kind };
    Type::Array { base: Rc::new(base), bounds: None, element: Rc::new(element.clone()) }
}

impl<'b> Builder<'_, 'b> {
    fn new<'a>(names: &'a mut Interner) -> Builder<'a, 'b> {
        let scope = Scope {
            parent: None,
            names: FxHashMap::default(),
            packages: Vec::new(),
            imports: FxHashMap::default(),
            path: String::new(),
        };
        Builder { names, scope }
    }

    /// Declares a type, and its values if it is an enumeration.
    fn ty(&mut self, name: &str, ty: &Type) {
        let name = self.names.intern(name);
        self.scope.names.insert(name, Entity::Type(ty.clone()));
    }

    fn literals(&mut self, ty: &Type) {
        let Type::Enumeration(info) = ty else { return };
        for (position, &literal) in info.literals.iter().enumerate() {
            self.overload(literal, Callable::Literal(info.clone(), position));
        }
    }

    fn overload(&mut self, name: Symbol, callable: Callable) {
        let entry = self.scope.names.entry(name);
        if let Entity::Overloads(list) = entry.or_insert_with(|| Entity::Overloads(Vec::new())) {
            list.push(callable);
        }
    }

    fn functions(&mut self, list: &[(&str, Builtin)]) {
        for &(name, builtin) in list {
            let name = self.names.intern(name);
            self.overload(name, Callable::Builtin(builtin));
        }
    }

    fn finish(self, scopes: &mut Vec<Scope<'b>>) -> ScopeId {
        scopes.push(self.scope);
        scopes.len() - 1
    }
}

/// The types of package `standard` that matter to others.
struct Language {
    scope: ScopeId,
    boolean: Type,
    bit: Type,
    integer: Type,
    natural: Type,
    bit_vector: Type,
}

fn language(names: &mut Interner, scopes: &mut Vec<Scope<'_>>) -> Language {
    let plain = |names: &mut Interner, name: &str, list: &[&str]| {
        let list: Vec<String> = list.iter().map(|&literal| literal.to_owned()).collect();
        enumeration(names, name, &list, Encoding::Number)
    };
    let boolean = plain(names, "boolean", &["false", "true"]);
    let bit = plain(names, "bit", &["'0'", "'1'"]);
    let severity = plain(names, "severity_level", &["note", "warning", "error", "failure"]);
    let all = characters((0..=255u8).map(char::from));
    let character = enumeration(names, "character", &all, Encoding::Number);
    let base = Some(Rc::new(IntegerBase { name: "integer".to_owned() }));
    let range =
        |low: i32| Type::Integer { base: base.clone(), low: low.into(), high: i32::MAX.into() };
    let (integer, natural, positive) = (range(i32::MIN), range(0), range(1));
    let bit_vector = array("bit_vector", ArrayKind::Other, &natural, &bit);
    let string = array("string", ArrayKind::Other, &positive, &character);

    let mut builder = Builder::new(names);
    for (name, ty) in [
        ("boolean", &boolean),
        ("bit", &bit),
        ("severity_level", &severity),
        ("character", &character),
        ("integer", &integer),
        ("natural", &natural),
        ("positive", &positive),
        ("bit_vector", &bit_vector),
        ("string", &string),
    ] {
        builder.ty(name, ty);
        builder.literals(ty);
    }
    builder.functions(STANDARD_FUNCTIONS);
    let scope = builder.finish(scopes);
    Language { scope, boolean, bit, integer, natural, bit_vector }
}

impl Standard {
    /// Adds the scopes of all packages.
    pub(super) fn new(names: &mut Interner, scopes: &mut Vec<Scope<'_>>) -> Self {
        let Language { scope, boolean, bit, integer, natural, bit_vector } =
            language(names, scopes);
        let logic =
            enumeration(names, "std_ulogic", &characters("UX01ZWLH-".chars()), Encoding::Logic);
        let logic_vector = array("std_logic_vector", ArrayKind::Logic, &natural, &logic);
        let mut builder = Builder::new(names);
        builder.literals(&logic);
        for name in ["std_ulogic", "std_logic", "x01", "x01z", "ux01", "ux01z"] {
            builder.ty(name, &logic);
        }
        for name in ["std_ulogic_vector", "std_logic_vector"] {
            builder.ty(name, &logic_vector);
        }
        builder.functions(LOGIC_FUNCTIONS);
        let logic_scope = builder.finish(scopes);

        let unsigned = array("unsigned", ArrayKind::Unsigned, &natural, &logic);
        let signed = array("signed", ArrayKind::Signed, &natural, &logic);
        let mut builder = Builder::new(names);
        for (name, ty) in [
            ("unsigned", &unsigned),
            ("unresolved_unsigned", &unsigned),
            ("u_unsigned", &unsigned),
            ("signed", &signed),
            ("unresolved_signed", &signed),
            ("u_signed", &signed),
        ] {
            builder.ty(name, ty);
        }
        builder.functions(NUMERIC_FUNCTIONS);
        let numeric_scope = builder.finish(scopes);

        let (ieee, std) = (names.intern("ieee"), names.intern("std"));
        let packages = [
            ((std, names.intern("standard")), scope),
            ((ieee, names.intern("std_logic_1164")), logic_scope),
            ((ieee, names.intern("numeric_std")), numeric_scope),
        ];
        Self {
            scope,
            work: names.intern("work"),
            packages: packages.into_iter().collect(),
            boolean,
            bit,
            integer,
            bit_vector,
            logic,
            logic_vector,
            unsigned,
            signed,
        }
    }
}
