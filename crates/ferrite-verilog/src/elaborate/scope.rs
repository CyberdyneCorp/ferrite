//! Names and where they are found.

use std::collections::BTreeMap;

use ferrite_base::{Span, Symbol};
use rustc_hash::FxHashMap;

use super::{Elaborator, Entity, Result, Scope, ScopeId, error};
use crate::syntax::tree::{Expr, ExprKind, ItemKind};

impl<'a> Elaborator<'a> {
    pub(super) fn add_scope(&mut self, parent: Option<ScopeId>, path: String) -> ScopeId {
        let outer = parent.map(|parent| &self.scopes[parent]);
        let scope = Scope {
            parent,
            names: FxHashMap::default(),
            imports: Vec::new(),
            imported: FxHashMap::default(),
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
            let mut imports = self.scopes[scope].imports.iter();
            if let Some(entity) = imports.find_map(|&package| self.scopes[package].names.get(&name))
            {
                return Some(entity);
            }
            scope = self.scopes[scope].parent?;
        }
    }

    /// Whether the nearest scope with a name has it from several packages.
    fn is_ambiguous(&self, name: Symbol, mut scope: ScopeId) -> bool {
        loop {
            let here = &self.scopes[scope];
            if here.names.contains_key(&name) {
                return false;
            }
            let found =
                here.imports.iter().filter(|&&p| self.scopes[p].names.contains_key(&name)).count();
            match here.parent {
                Some(parent) if found == 0 => scope = parent,
                _ => return found > 1,
            }
        }
    }

    /// The scope of a package, in which everything is declared.
    fn package(&mut self, name: Symbol, span: Span) -> Result<ScopeId> {
        let Some(package) = self.packages.get(&name) else {
            return error(span, format!("there is no package `{}`", self.names.name(name)));
        };
        let tree = package.tree;
        match package.scope {
            Some(scope) if package.ready => return Ok(scope),
            Some(_) => {
                let name = self.names.name(name);
                return error(span, format!("the package `{name}` needs itself"));
            }
            None => {}
        }
        let path = format!("{}::", self.names.name(name));
        // What stands outside of modules is not visible in packages.
        let scope = self.add_scope(None, path);
        if let Some(package) = self.packages.get_mut(&name) {
            package.scope = Some(scope);
        }
        for item in &tree.items {
            if !matches!(
                item.kind,
                ItemKind::Parameter(_)
                    | ItemKind::TypeParameter { .. }
                    | ItemKind::Typedef(..)
                    | ItemKind::Import(..)
                    | ItemKind::Routine(_)
            ) {
                return error(item.span, "this is not supported in a package");
            }
        }
        self.declare_items(&tree.items, scope, &mut Vec::new(), 0);
        if let Some(package) = self.packages.get_mut(&name) {
            package.ready = true;
        }
        Ok(scope)
    }

    pub(super) fn import(
        &mut self,
        package: Symbol,
        name: Option<Symbol>,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let from = self.package(package, span)?;
        let Some(name) = name else {
            if !self.scopes[scope].imports.contains(&from) {
                self.scopes[scope].imports.push(from);
            }
            return Ok(());
        };
        let entity = self.find_scoped(package, name, span)?;
        if self.scopes[scope].imported.insert(name, from) == Some(from) {
            return Ok(());
        }
        self.declare(scope, name, entity, span)
    }

    /// Finds `package::name`.
    pub(super) fn find_scoped(
        &mut self,
        package: Symbol,
        name: Symbol,
        span: Span,
    ) -> Result<Entity> {
        let scope = self.package(package, span)?;
        match self.scopes[scope].names.get(&name) {
            Some(entity) => Ok(entity.clone()),
            None => {
                let (package, name) = (self.names.name(package), self.names.name(name));
                error(span, format!("the package `{package}` has no `{name}`"))
            }
        }
    }

    pub(super) fn find(&self, name: Symbol, scope: ScopeId, span: Span) -> Result<Entity> {
        if self.is_ambiguous(name, scope) {
            let name = self.names.name(name);
            return error(span, format!("`{name}` is in several imported packages"));
        }
        match self.lookup(name, scope) {
            Some(entity) => Ok(entity.clone()),
            None => error(span, format!("`{}` is not declared", self.names.name(name))),
        }
    }

    /// Finds what a path such as `block[2].unit.signal` names.
    pub(super) fn find_path(&mut self, path: &Expr, scope: ScopeId) -> Result<Entity> {
        match &path.kind {
            ExprKind::Name(name) => self.find(*name, scope, path.span),
            ExprKind::Scoped(package, name) => self.find_scoped(*package, *name, path.span),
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
