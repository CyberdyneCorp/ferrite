//! What stands side by side in an architecture, and blocks that are there several times or not.

use ferrite_base::{Span, Symbol};

use super::declare::Region;
use super::{Elaborator, Entity, Result, ScopeId, error};
use crate::syntax::tree::{Body, Expr, ExprKind, Item, ItemKind};

/// Copies that all generate loops and instances of a design make.
const MAX_COPIES: u32 = 1 << 16;

impl<'a> Elaborator<'a> {
    pub(super) fn body(&mut self, body: &'a Body, scope: ScopeId) {
        let result = self.declarations(&body.declarations, scope, Region::Concurrent);
        if result.is_err() {
            // Without its declarations, the rest would only give errors that mislead.
            return self.report(result);
        }
        let mut unnamed = 0;
        for item in &body.items {
            let result = self.item(item, scope, &mut unnamed);
            self.report(result);
        }
    }

    fn item(&mut self, item: &'a Item, scope: ScopeId, unnamed: &mut u32) -> Result<()> {
        let label = match item.label {
            Some(label) => {
                self.declare(scope, label, Entity::Label, item.span)?;
                self.plain_name(label).to_owned()
            }
            None => {
                *unnamed += 1;
                format!("$process{unnamed}")
            }
        };
        match &item.kind {
            ItemKind::Process { sensitivity, declarations, body } => {
                let inner = self.add_labelled_scope(scope, &label);
                self.process(sensitivity, declarations, body, inner, item.span)
            }
            ItemKind::Instance(instance) => self.instance(instance, &label, scope, item.span),
            ItemKind::GenerateFor { name, range, body } => {
                self.generate_for(*name, range, body, &label, scope, item.span)
            }
            ItemKind::GenerateIf(arms) => {
                for (condition, arm) in arms {
                    let holds = match condition {
                        Some(condition) => self.holds(condition, scope)?,
                        None => true,
                    };
                    if holds {
                        self.generate(arm, &label, scope);
                        break;
                    }
                }
                Ok(())
            }
            ItemKind::GenerateCase { subject, arms } => {
                self.generate_case(subject, arms, &label, scope, item.span)
            }
            ItemKind::Block(body) => {
                let inner = self.add_labelled_scope(scope, &label);
                self.body(body, inner);
                Ok(())
            }
        }
    }

    fn holds(&mut self, condition: &Expr, scope: ScopeId) -> Result<bool> {
        let value = self.condition(condition, scope)?;
        match self.out.graph.constant_of(value).map(|bits| bits.get(0)) {
            Some(bit) => Ok(bit == Some(true)),
            None => error(condition.span, "this condition must be constant"),
        }
    }

    fn generate(&mut self, arm: &'a Body, label: &str, scope: ScopeId) {
        let inner = self.add_labelled_scope(scope, label);
        self.body(arm, inner);
    }

    pub(super) fn count_copy(&mut self, span: Span) -> Result<()> {
        self.copies += 1;
        if self.copies > MAX_COPIES {
            return error(span, "the design has too many copies of blocks and entities");
        }
        Ok(())
    }

    fn generate_for(
        &mut self,
        name: Symbol,
        range: &'a Expr,
        body: &'a Body,
        label: &str,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let (bounds, ty) = self.range(range, scope)?;
        let before = self.problems.error_count();
        for number in bounds.indices() {
            self.count_copy(span)?;
            let value = self.nth_value(&ty, number, span)?;
            let inner = self.add_labelled_scope(scope, &format!("{label}[{number}]"));
            self.declare(inner, name, Entity::Value(value), span)?;
            self.body(body, inner);
            // The other copies would repeat the same errors.
            if self.problems.error_count() > before {
                break;
            }
        }
        Ok(())
    }

    fn generate_case(
        &mut self,
        subject: &Expr,
        arms: &'a [(Vec<Expr>, Body)],
        label: &str,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let value = self.eval(subject, scope, None)?;
        if self.constant_of(&value).is_none_or(|bits| !bits.is_known()) {
            return error(subject.span, "this must be constant");
        }
        for (choices, arm) in arms {
            for choice in choices {
                let fits = matches!(choice.kind, ExprKind::Others)
                    || self.choice_values(choice, &value, scope)?.iter().any(|bits| {
                        self.out.graph.constant_of(value.value).is_some_and(|found| found == bits)
                    });
                if fits {
                    self.generate(arm, label, scope);
                    return Ok(());
                }
            }
        }
        error(span, "no choice has this value")
    }
}
