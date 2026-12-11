use crate::engine::fold::expr_starts_with::fold_expr_starts_with;
use toasty_core::stmt::{Expr, ExprStartsWith};

fn starts_with(expr: Expr, prefix: Expr) -> ExprStartsWith {
    let Expr::StartsWith(starts_with) = Expr::starts_with(expr, prefix) else {
        unreachable!()
    };
    starts_with
}

#[test]
fn starts_with_null_becomes_null() {
    // `starts_with(null, "a")` → `null`, `starts_with(arg(0), null)` → `null`
    let mut expr = starts_with(Expr::null(), Expr::from("a"));
    assert!(fold_expr_starts_with(&mut expr).unwrap().is_value_null());

    let mut expr = starts_with(Expr::arg(0), Expr::null());
    assert!(fold_expr_starts_with(&mut expr).unwrap().is_value_null());
}

#[test]
fn starts_with_non_null_not_folded() {
    // `starts_with(arg(0), "a")`, not folded
    let mut expr = starts_with(Expr::arg(0), Expr::from("a"));
    assert!(fold_expr_starts_with(&mut expr).is_none());
}
