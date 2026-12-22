//! Option semantics for application predicates.
//!
//! An application predicate compares options the way Rust does (see
//! `docs/dev/design/option-semantics.md`): `None` equals `None`, differs
//! from every present value and orders before it, and every predicate is
//! `true` or `false`. SQL instead leaves a comparison with `NULL` unknown,
//! and a surrounding `NOT` keeps it unknown. This module holds every rule
//! that closes the gap, one entry point per construct:
//!
//! - comparisons: [`rewrite_none_comparisons`] and [`none_comparison`] for a
//!   literal `None` operand
//!
//! All rules apply during lowering. The first simplification folds
//! `x = NULL` to `NULL`, so a comparison with a literal `None` is rewritten
//! on the application statement as lowering starts. Statements the engine
//! builds while lowering keep SQL's null propagation.

use toasty_core::stmt::{self, Expr, Value, VisitMut};

/// Rewrites the comparisons against a literal `None` in an application
/// statement into presence checks:
///
/// - `x = None` becomes `x IS NULL` and `x != None` becomes `x IS NOT NULL`
/// - `x IN (None, a, ..)` becomes `x IS NULL OR x IN (a, ..)`
pub(super) fn rewrite_none_comparisons(stmt: &mut stmt::Statement) {
    NoneComparisons.visit_stmt_mut(stmt);
}

struct NoneComparisons;

impl VisitMut for NoneComparisons {
    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        stmt::visit_mut::visit_expr_mut(self, expr);

        let rewritten = match expr {
            Expr::BinaryOp(e) => none_comparison(e.op, &mut e.lhs, &mut e.rhs),
            Expr::InList(e) => in_list_none(e),
            _ => None,
        };

        if let Some(rewritten) = rewritten {
            *expr = rewritten;
        }
    }
}

/// `lhs <op> rhs` as a presence check when a side is a literal `None`, as
/// listed on [`rewrite_none_comparisons`]. `None` when neither side is, or
/// the comparison has no such form.
pub(super) fn none_comparison(op: stmt::BinaryOp, lhs: &mut Expr, rhs: &mut Expr) -> Option<Expr> {
    use stmt::BinaryOp::*;

    let (op, operand) = match (&*lhs, &*rhs) {
        (_, Expr::Value(Value::Null)) => (op, lhs),
        (Expr::Value(Value::Null), _) => (op.commute()?, rhs),
        _ => return None,
    };

    match op {
        Eq => Some(Expr::is_null(operand.take())),
        Ne => Some(Expr::not(Expr::is_null(operand.take()))),
        _ => None,
    }
}

fn in_list_none(in_list: &mut stmt::ExprInList) -> Option<Expr> {
    if !in_list.expr.is_stable() || !remove_none_items(&mut in_list.list) {
        return None;
    }

    let is_null = Expr::is_null((*in_list.expr).clone());
    if list_is_empty(&in_list.list) {
        return Some(is_null);
    }

    Some(Expr::or_from_vec(vec![
        is_null,
        Expr::InList(in_list.clone()),
    ]))
}

/// Removes the `None` items of a literal list, returning whether there were
/// any.
fn remove_none_items(list: &mut Expr) -> bool {
    match list {
        Expr::Value(Value::List(items)) => remove_matching(items, Value::is_null),
        Expr::List(list) => remove_matching(&mut list.items, Expr::is_value_null),
        _ => false,
    }
}

fn remove_matching<T>(items: &mut Vec<T>, is_none: impl Fn(&T) -> bool) -> bool {
    let len = items.len();
    items.retain(|item| !is_none(item));
    items.len() != len
}

fn list_is_empty(list: &Expr) -> bool {
    match list {
        Expr::Value(Value::List(items)) => items.is_empty(),
        Expr::List(list) => list.items.is_empty(),
        _ => false,
    }
}
