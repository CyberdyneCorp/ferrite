//! Names and where they are found.

use std::collections::BTreeMap;

use ferrite_base::{Span, Symbol};
use rustc_hash::FxHashMap;

use super::{Elaborator, Entity, Result, Scope, ScopeId, error};
use crate::syntax::tree::{Expr, ExprKind};

impl Elaborator<'_> {
    pub(super) fn add_scope(&mut self, parent: Option<ScopeId>, path: String) -> ScopeId {
        let outer = parent.map(|parent| &self.scopes[parent]);
        let scope = Scope {
            parent,
            names: FxHashMap::default(),
            path,
            implicit_wires: outer.is_none_or(|outer| outer.implicit_wires),
            temporary: outer.is_some_and(|outer| outer.temporary),
        };
        self.scopes.push(scope);
        self.scopes.len() - 1
    }

    /// Adds a scope with a name inside another one.
    pub(super) fn add_named_scope(
        &mut self,
        parent: ScopeId,
        name: Symbol,
        span: Span,
    ) -> Result<ScopeId> {
        let path = format!("{}{}.", self.scopes[parent].path, self.names.name(name));
        let scope = self.add_scope(Some(parent), path);
        self.declare(parent, name, Entity::Scope(scope), span)?;
        Ok(scope)
    }

    /// Adds a copy of the block of a generate loop.
    pub(super) fn add_loop_scope(
        &mut self,
        parent: ScopeId,
        name: Symbol,
        index: i64,
        span: Span,
    ) -> Result<ScopeId> {
        let path = format!("{}{}[{index}].", self.scopes[parent].path, self.names.name(name));
        let scope = self.add_scope(Some(parent), path);
        let entry = self.scopes[parent].names.entry(name);
        let Entity::Loop(copies) = entry.or_insert_with(|| Entity::Loop(BTreeMap::new())) else {
            return self.declared_twice(name, span);
        };
        if copies.insert(index, scope).is_some() {
            return self.declared_twice(name, span);
        }
        Ok(scope)
    }

    fn declared_twice<T>(&self, name: Symbol, span: Span) -> Result<T> {
        error(span, format!("`{}` is declared twice", self.names.name(name)))
    }

    pub(super) fn declare(
        &mut self,
        scope: ScopeId,
        name: Symbol,
        entity: Entity,
        span: Span,
    ) -> Result<()> {
        if self.scopes[scope].names.contains_key(&name) {
            return self.declared_twice(name, span);
        }
        self.scopes[scope].names.insert(name, entity);
        Ok(())
    }

    /// Looks a name up in a scope and those around it, up to the module.
    pub(super) fn lookup(&self, name: Symbol, mut scope: ScopeId) -> Option<&Entity> {
        loop {
            if let Some(entity) = self.scopes[scope].names.get(&name) {
                return Some(entity);
            }
            scope = self.scopes[scope].parent?;
        }
    }

    pub(super) fn find(&self, name: Symbol, scope: ScopeId, span: Span) -> Result<Entity> {
        match self.lookup(name, scope) {
            Some(entity) => Ok(entity.clone()),
            None => error(span, format!("`{}` is not declared", self.names.name(name))),
        }
    }

    /// Finds what a path such as `block[2].unit.signal` names.
    pub(super) fn find_path(&mut self, path: &Expr, scope: ScopeId) -> Result<Entity> {
        match &path.kind {
            ExprKind::Name(name) => self.find(*name, scope, path.span),
            ExprKind::Member(base, name) => {
                let Entity::Scope(inner) = self.find_path(base, scope)? else {
                    return error(base.span, "this has no names inside");
                };
                match self.scopes[inner].names.get(name) {
                    Some(entity) => Ok(entity.clone()),
                    None => {
                        let name = self.names.name(*name);
                        error(path.span, format!("`{name}` is not declared there"))
                    }
                }
            }
            ExprKind::Index(base, index) => {
                let Entity::Loop(copies) = self.find_path(base, scope)? else {
                    return error(base.span, "this is not a generate loop");
                };
                let at = self.integer(index, scope)?;
                match copies.get(&at) {
                    Some(&scope) => Ok(Entity::Scope(scope)),
                    None => error(index.span, format!("the loop has no block {at}")),
                }
            }
            _ => error(path.span, "expected a name"),
        }
    }
}
