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
pub(super) fn rewrite_none_comparisons(stmt: &mut stmt::Statement) {
    NoneComparisons.visit_stmt_mut(stmt);
}

struct NoneComparisons;

impl VisitMut for NoneComparisons {
    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        stmt::visit_mut::visit_expr_mut(self, expr);

        let rewritten = match expr {
            Expr::BinaryOp(e) => none_comparison(e.op, &mut e.lhs, &mut e.rhs),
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
