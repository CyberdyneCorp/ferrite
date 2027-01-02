//! Declarations: types, constants, signals and variables.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};
use ferrite_ir::{Wire, WireId};

use super::name::Denoted;
use super::place::Place;
use super::types::{ArrayBase, ArrayKind, Encoding, Enumeration, Field, IntegerBase, Record, Type};
use super::{
    Callable, Elaborator, Entity, MAX_BITS, ObjectClass, Result, ScopeId, Variable, VariableId,
    error,
};
use crate::syntax::tree::{
    ArrayIndex, Class, Declaration, DeclarationKind, Expr, Mode, Subtype, TypeKind,
};

/// Where declarations stand, which decides what may be declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Region {
    /// An entity, an architecture or a block in it.
    Concurrent,
    Package,
    Process,
    Routine,
}

impl<'a> Elaborator<'a> {
    pub(super) fn declarations(
        &mut self,
        list: &'a [Declaration],
        scope: ScopeId,
        region: Region,
    ) -> Result<()> {
        for declaration in list {
            if region != Region::Routine {
                self.steps = 0;
            }
            self.declaration(declaration, scope, region)?;
        }
        Ok(())
    }

    fn declaration(
        &mut self,
        declaration: &'a Declaration,
        scope: ScopeId,
        region: Region,
    ) -> Result<()> {
        let span = declaration.span;
        match &declaration.kind {
            DeclarationKind::Type(name, kind) => self.declare_type(*name, kind, scope, span),
            DeclarationKind::Subtype(name, subtype) => {
                let ty = self.subtype(subtype, scope)?;
                self.declare(scope, *name, Entity::Type(ty), span)
            }
            DeclarationKind::Object { class: Class::Constant, names, subtype, value } => {
                self.declare_constants(names, subtype, value.as_ref(), scope, region)
            }
            DeclarationKind::Object { class, names, subtype, value } => {
                let class = match (class, region) {
                    (Class::Signal, Region::Concurrent) => ObjectClass::Signal,
                    (Class::Variable, Region::Process) => ObjectClass::Variable,
                    (Class::Variable, Region::Routine) => ObjectClass::Temporary,
                    (Class::Signal, _) => return error(span, "a signal cannot be declared here"),
                    _ => return error(span, "a variable cannot be declared here"),
                };
                self.declare_objects(class, names, subtype, value.as_ref(), scope)
            }
            DeclarationKind::Alias { name, subtype, value } => {
                let entity = self.alias(subtype.as_ref(), value, scope)?;
                self.declare(scope, *name, entity, span)
            }
            DeclarationKind::Routine(routine) => self.declare_routine(routine, scope, span),
            DeclarationKind::Component(component) => {
                self.declare(scope, component.name, Entity::Component(component), span)
            }
            DeclarationKind::Use(list) => self.use_names(scope, list),
        }
    }

    fn declare_constants(
        &mut self,
        names: &[(Symbol, Span)],
        subtype: &Subtype,
        value: Option<&Expr>,
        scope: ScopeId,
        region: Region,
    ) -> Result<()> {
        let ty = self.subtype(subtype, scope)?;
        let Some(expr) = value else {
            if region != Region::Package {
                return error(subtype.span, "a constant needs a value here");
            }
            // The body of the package gives the value, and until then it cannot be used.
            return names
                .iter()
                .try_for_each(|&(name, span)| self.declare(scope, name, Entity::Label, span));
        };
        let value = self.eval_as(expr, scope, &ty)?;
        let fixed = matches!(region, Region::Concurrent | Region::Package);
        if fixed && self.constant_of(&value).is_none() {
            return error(expr.span, "this must be constant");
        }
        for &(name, span) in names {
            let entity = Entity::Value(value.clone());
            if let Some(package) = self.scopes[scope].parent.filter(|_| region == Region::Package)
                && let Some(shown @ Entity::Label) = self.scopes[package].names.get_mut(&name)
            {
                *shown = entity.clone();
            }
            self.declare(scope, name, entity, span)?;
        }
        Ok(())
    }

    fn declare_objects(
        &mut self,
        class: ObjectClass,
        names: &[(Symbol, Span)],
        subtype: &Subtype,
        value: Option<&Expr>,
        scope: ScopeId,
    ) -> Result<()> {
        let ty = self.subtype(subtype, scope)?;
        let (value, ty) = match value {
            Some(expr) => {
                let value = self.eval_as(expr, scope, &ty)?;
                (Some((value.value, expr.span)), value.ty)
            }
            None => (None, ty),
        };
        for &(name, span) in names {
            let id = if class == ObjectClass::Temporary {
                let total = self.width_of(&ty, span)?;
                let id = self.temporary(ty.clone(), total, span);
                let value = value.map_or_else(|| self.out.graph.unknown(total), |(value, _)| value);
                self.start(id, value);
                id
            } else {
                let plain = self.plain_name(name).to_owned();
                let id = self.object(&plain, ty.clone(), class, None, scope, span)?;
                if let Some((value, span)) = value {
                    self.variables[id].initial = Some(self.initial_bits(value, span)?);
                }
                id
            };
            self.declare(scope, name, Entity::Object(id), span)?;
        }
        Ok(())
    }

    /// Adds a signal or a variable of a process.
    pub(super) fn object(
        &mut self,
        name: &str,
        ty: Type,
        class: ObjectClass,
        mode: Option<Mode>,
        scope: ScopeId,
        span: Span,
    ) -> Result<VariableId> {
        let total = self.width_of(&ty, span)?;
        let name = format!("{}{name}", self.scopes[scope].path);
        let wire = WireId(self.out.wires.len() as u32);
        self.out.wires.push(Wire { name: name.clone(), width: total, drivers: Vec::new() });
        self.variables.push(Variable {
            name,
            span,
            ty,
            total,
            class,
            mode,
            wire: Some(wire),
            drives: Vec::new(),
            initial: None,
            read: false,
        });
        Ok(self.variables.len() - 1)
    }

    /// A name without the backslashes that allow any character in it.
    pub(super) fn plain_name(&self, name: Symbol) -> &str {
        self.names.name(name).trim_matches('\\')
    }

    /// A name in the case of the source, which names have outside of the design.
    pub(super) fn spelled(&self, name: Symbol, span: Span) -> String {
        let plain = self.plain_name(name);
        let place = self.sources.locate(span.lo);
        let text = place.map(|at| at.text.chars().skip(at.column - 1).collect::<String>());
        let found = text.as_deref().map(|text| text.trim_start_matches('\\'));
        match found.and_then(|text| text.get(..plain.len())) {
            Some(text) if text.eq_ignore_ascii_case(plain) => text.to_owned(),
            _ => plain.to_owned(),
        }
    }

    fn alias(
        &mut self,
        subtype: Option<&Subtype>,
        value: &Expr,
        scope: ScopeId,
    ) -> Result<Entity<'a>> {
        let wanted = match subtype {
            Some(subtype) => Some(self.subtype(subtype, scope)?),
            None => None,
        };
        Ok(match (self.denote(value, scope, None)?, wanted) {
            (Denoted::Place(place), None) => Entity::Place(Rc::new(place)),
            (Denoted::Place(place), Some(ty)) => {
                let place: Place = self.fit_place(place, &ty, value.span)?;
                Entity::Place(Rc::new(place))
            }
            (Denoted::Value(found), None) => Entity::Value(found),
            (Denoted::Value(found), Some(ty)) => Entity::Value(self.fit(found, &ty, value.span)?),
            (Denoted::Type(ty), None) => Entity::Type(ty),
            (Denoted::Overloads(list), None) => Entity::Overloads(list),
            _ => return error(value.span, "this alias is not supported"),
        })
    }

    fn declare_type(
        &mut self,
        name: Symbol,
        kind: &TypeKind,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let text = self.names.name(name).to_owned();
        let ty = match kind {
            TypeKind::Enumeration(list) => return self.enumeration(name, text, list, scope, span),
            TypeKind::Integer(range) => {
                let (bounds, ty) = self.range(range, scope)?;
                if !ty.is_integer() || bounds.count() == 0 {
                    return error(range.span, "expected a range of integers");
                }
                let base = Some(Rc::new(IntegerBase { name: text }));
                let ty = Type::Integer { base, low: bounds.low(), high: bounds.high() };
                let limits = i64::from(i32::MIN)..=i64::from(i32::MAX);
                if !limits.contains(&bounds.low()) || !limits.contains(&bounds.high()) {
                    return error(range.span, "integers have at most 32 bits");
                }
                ty
            }
            TypeKind::Array { index, element } => self.array_type(text, index, element, scope)?,
            TypeKind::Record(list) => self.record_type(text, list, scope, span)?,
        };
        self.declare(scope, name, Entity::Type(ty), span)
    }

    fn enumeration(
        &mut self,
        name: Symbol,
        text: String,
        list: &[(Symbol, Span)],
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let literals: Vec<Symbol> = list.iter().map(|(literal, _)| *literal).collect();
        let info = Rc::new(Enumeration { name: text, literals, encoding: Encoding::Number });
        self.declare(scope, name, Entity::Type(Type::Enumeration(info.clone())), span)?;
        for (position, &(literal, span)) in list.iter().enumerate() {
            if info.literals[..position].contains(&literal) {
                return error(span, "this value is listed twice");
            }
            let callable = Callable::Literal(info.clone(), position);
            self.declare(scope, literal, Entity::Overloads(vec![callable]), span)?;
        }
        Ok(())
    }

    fn array_type(
        &mut self,
        name: String,
        index: &ArrayIndex,
        element: &Subtype,
        scope: ScopeId,
    ) -> Result<Type> {
        let (bounds, index) = match index {
            ArrayIndex::Range(range) => {
                let (bounds, ty) = self.range(range, scope)?;
                let ty = if ty.is_integer() { self.standard.integer.clone() } else { ty };
                (Some(bounds), ty)
            }
            ArrayIndex::Free(mark) => match self.denote(mark, scope, None)? {
                Denoted::Type(ty) if !ty.is_logic() && ty.array_kind().is_none() => (None, ty),
                _ => return error(mark.span, "expected the type of an index"),
            },
        };
        let ty = self.subtype(element, scope)?;
        if self.width_of(&ty, element.span)? == 0 {
            return error(element.span, "the elements have no bits");
        }
        let base = Rc::new(ArrayBase { name, index, kind: ArrayKind::Other });
        Ok(Type::Array { base, bounds, element: Rc::new(ty) })
    }

    fn record_type(
        &mut self,
        name: String,
        list: &[(Vec<(Symbol, Span)>, Subtype)],
        scope: ScopeId,
        span: Span,
    ) -> Result<Type> {
        let (mut fields, mut lo): (Vec<Field>, u64) = (Vec::new(), 0);
        for (names, subtype) in list {
            let ty = self.subtype(subtype, scope)?;
            let width = self.width_of(&ty, subtype.span)?;
            for &(name, span) in names {
                if fields.iter().any(|field| field.name == name) {
                    return error(span, "this field is declared twice");
                }
                fields.push(Field { name, ty: ty.clone(), lo: lo as u32 });
                lo += u64::from(width);
                if lo > MAX_BITS {
                    return error(span, "this record has too many bits");
                }
            }
        }
        if fields.is_empty() {
            return error(span, "a record needs a field");
        }
        Ok(Type::Record(Rc::new(Record { name, fields, width: lo as u32 })))
    }

    /// The type that a mark with constraints names.
    pub(super) fn subtype(&mut self, subtype: &Subtype, scope: ScopeId) -> Result<Type> {
        let Denoted::Type(ty) = self.denote(&subtype.mark, scope, None)? else {
            return error(subtype.mark.span, "expected a type");
        };
        if let Some(range) = &subtype.range {
            let (bounds, found) = self.range(range, scope)?;
            let Type::Integer { base, low, high } = ty else {
                return error(range.span, "only integers can have a range");
            };
            let inside = bounds.low() >= low && bounds.high() <= high;
            if !found.is_integer() || bounds.count() == 0 || !inside {
                return error(range.span, format!("this is not a range inside of {low} to {high}"));
            }
            return Ok(Type::Integer { base, low: bounds.low(), high: bounds.high() });
        }
        match &subtype.indices[..] {
            [] => Ok(ty),
            [list] => self.constrain(ty, list, scope, subtype.span),
            _ => error(subtype.span, "bounds for elements are not supported"),
        }
    }

    fn constrain(&mut self, ty: Type, list: &[Expr], scope: ScopeId, span: Span) -> Result<Type> {
        let Type::Array { base, bounds: None, .. } = &ty else {
            return error(span, format!("`{}` cannot have bounds here", ty.name()));
        };
        let [range] = list else {
            return error(span, "arrays with several dimensions are not supported");
        };
        let (bounds, found) = self.range(range, scope)?;
        let allowed = match base.index {
            Type::Integer { low, high, .. } => bounds.low() >= low && bounds.high() <= high,
            _ => true,
        };
        if !found.has_same_base(&base.index) || !allowed && bounds.count() > 0 {
            return error(range.span, format!("`{}` cannot have these indices", ty.name()));
        }
        let ty = ty.with_bounds(Some(bounds));
        self.width_of(&ty, span)?;
        Ok(ty)
    }
}
