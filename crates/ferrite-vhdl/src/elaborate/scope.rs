//! Names and where they are found.

use ferrite_base::{Span, Symbol};
use rustc_hash::FxHashMap;

use super::{Elaborator, Entity, Result, Scope, ScopeId, error};
use crate::syntax::keyword as kw;
use crate::syntax::tree::{Expr, ExprKind};

impl<'a> Elaborator<'a> {
    pub(super) fn add_scope(&mut self, parent: Option<ScopeId>, path: String) -> ScopeId {
        self.scopes.push(Scope {
            parent,
            names: FxHashMap::default(),
            packages: Vec::new(),
            imports: FxHashMap::default(),
            path,
        });
        self.scopes.len() - 1
    }

    /// Adds a scope inside another one, whose path has one more label.
    pub(super) fn add_labelled_scope(&mut self, parent: ScopeId, label: &str) -> ScopeId {
        let path = format!("{}{label}.", self.scopes[parent].path);
        self.add_scope(Some(parent), path)
    }

    pub(super) fn declare(
        &mut self,
        scope: ScopeId,
        name: Symbol,
        entity: Entity<'a>,
        span: Span,
    ) -> Result<()> {
        let names = &mut self.scopes[scope].names;
        match (names.get_mut(&name), entity) {
            (None, entity) => {
                names.insert(name, entity);
            }
            (Some(Entity::Overloads(list)), Entity::Overloads(more)) => list.extend(more),
            _ => {
                return error(span, format!("`{}` is declared twice", self.names.name(name)));
            }
        }
        Ok(())
    }

    /// Looks a name up in a scope, in those around it, and in the packages that they use.
    pub(super) fn lookup(
        &self,
        name: Symbol,
        scope: ScopeId,
        span: Span,
    ) -> Result<Option<Entity<'a>>> {
        let mut overloads = Vec::new();
        let chain = || std::iter::successors(Some(scope), |&at| self.scopes[at].parent);
        for at in chain() {
            match self.scopes[at].names.get(&name) {
                Some(Entity::Overloads(list)) => overloads.extend(list.iter().cloned()),
                Some(entity) if overloads.is_empty() => return Ok(Some(entity.clone())),
                Some(_) => return Ok(Some(Entity::Overloads(overloads))),
                None => {}
            }
        }
        let mut seen = Vec::new();
        let mut single: Option<Entity<'a>> = None;
        let mut packages = vec![self.standard.scope];
        for at in chain() {
            packages.extend(&self.scopes[at].packages);
        }
        let imported = chain().filter_map(|at| self.scopes[at].imports.get(&name));
        let shared = packages.iter().filter_map(|&package| {
            if seen.contains(&package) {
                return None;
            }
            seen.push(package);
            self.scopes[package].names.get(&name)
        });
        for entity in imported.chain(shared) {
            match entity {
                Entity::Overloads(list) => overloads.extend(list.iter().cloned()),
                _ if single.is_some() => {
                    let name = self.names.name(name);
                    return error(span, format!("several packages declare `{name}`"));
                }
                entity => single = Some(entity.clone()),
            }
        }
        Ok(if overloads.is_empty() { single } else { Some(Entity::Overloads(overloads)) })
    }

    pub(super) fn find(&self, name: Symbol, scope: ScopeId, span: Span) -> Result<Entity<'a>> {
        match self.lookup(name, scope, span)? {
            Some(entity) => Ok(entity),
            None => error(span, format!("`{}` is not declared", self.names.name(name))),
        }
    }

    /// The path of names joined by points, as `ieee.numeric_std.all`.
    pub(super) fn path_of(expr: &Expr) -> Option<Vec<Symbol>> {
        match &expr.kind {
            ExprKind::Name(name) => Some(vec![*name]),
            ExprKind::Member(base, name) => {
                let mut path = Self::path_of(base)?;
                path.push(*name);
                Some(path)
            }
            _ => None,
        }
    }

    /// Makes names of a package visible in a scope.
    pub(super) fn use_names(&mut self, scope: ScopeId, list: &'a [Expr]) -> Result<()> {
        for expr in list {
            let path = Self::path_of(expr).unwrap_or_default();
            let (library, package, name) = match path[..] {
                [library, package, name] => (library, package, name),
                // A package that is visible already.
                [package, name] => (self.standard.work, package, name),
                _ => return error(expr.span, "expected `library.package.all` or a name there"),
            };
            let package = self.package(library, package, expr.span)?;
            if name == kw::ALL {
                self.scopes[scope].packages.push(package);
                continue;
            }
            let Some(entity) = self.scopes[package].names.get(&name).cloned() else {
                let name = self.names.name(name);
                return error(expr.span, format!("the package has no `{name}`"));
            };
            // The same name may be listed twice, for an entity and for its architecture.
            self.scopes[scope].imports.insert(name, entity);
        }
        Ok(())
    }

    /// Finds a package, and reads it when it is used for the first time.
    pub(super) fn package(&mut self, library: Symbol, name: Symbol, span: Span) -> Result<ScopeId> {
        if library != self.standard.work {
            return match self.standard.packages.get(&(library, name)) {
                Some(&scope) => Ok(scope),
                None => {
                    let (library, name) = (self.names.name(library), self.names.name(name));
                    error(span, format!("the package `{library}.{name}` is not supported"))
                }
            };
        }
        match self.packages.get(&name) {
            Some(Some(scope)) => Ok(*scope),
            Some(None) => error(span, "packages use each other in a circle"),
            None => self.read_package(name, span),
        }
    }
}
