use toasty_core::stmt::{self, Expr};

/// Cheap canonicalization for `starts_with(x, prefix)`: null propagation.
///
/// Heavyweight rewrites (match elimination) live in
/// `simplify/expr_starts_with.rs` and run after this fold pass on canonical
/// input.
pub(super) fn fold_expr_starts_with(expr: &mut stmt::ExprStartsWith) -> Option<Expr> {
    // Null propagation: `starts_with(null, p)` → `null`,
    // `starts_with(x, null)` → `null`.
    if expr.expr.is_value_null() || expr.prefix.is_value_null() {
        return Some(Expr::null());
    }

    None
}
