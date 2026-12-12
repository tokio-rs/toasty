use toasty_core::stmt::{self, Expr};

/// Cheap canonicalization for `x IN (subquery)`: null propagation.
///
/// Heavyweight rewrites (empty-subquery folding, match elimination) live in
/// `simplify/expr_in_subquery.rs` and run after this fold pass on canonical
/// input.
pub(super) fn fold_expr_in_subquery(expr: &mut stmt::ExprInSubquery) -> Option<Expr> {
    // Null propagation, `null in (select ..)` → `null`. Only for `IN`: `null
    // NOT IN (select ..)` is `true` when the subquery returns no rows. A
    // `WITH` clause may carry side effects that must still run.
    if !expr.negated && expr.query.with.is_none() && expr.expr.is_value_null() {
        return Some(Expr::null());
    }

    None
}
