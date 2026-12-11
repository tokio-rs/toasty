use toasty_core::stmt::{self, Expr};

/// Cheap canonicalization for `x LIKE pattern` (and `ILIKE`): null
/// propagation.
///
/// Heavyweight rewrites (match elimination) live in `simplify/expr_like.rs`
/// and run after this fold pass on canonical input.
pub(super) fn fold_expr_like(expr: &mut stmt::ExprLike) -> Option<Expr> {
    // Null propagation: `null LIKE p` → `null`, `x LIKE null` → `null`.
    if expr.expr.is_value_null() || expr.pattern.is_value_null() {
        return Some(Expr::null());
    }

    None
}
