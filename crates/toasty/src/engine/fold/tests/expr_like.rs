use crate::engine::fold::expr_like::fold_expr_like;
use toasty_core::stmt::{Expr, ExprLike};

fn like(expr: Expr, pattern: Expr) -> ExprLike {
    let Expr::Like(like) = Expr::like(expr, pattern) else {
        unreachable!()
    };
    like
}

#[test]
fn null_like_pattern_becomes_null() {
    // `null LIKE "a%"` → `null`
    let mut expr = like(Expr::null(), Expr::from("a%"));
    let result = fold_expr_like(&mut expr);

    assert!(result.unwrap().is_value_null());
}

#[test]
fn like_null_pattern_becomes_null() {
    // `arg(0) LIKE null` → `null`
    let mut expr = like(Expr::arg(0), Expr::null());
    let result = fold_expr_like(&mut expr);

    assert!(result.unwrap().is_value_null());
}

#[test]
fn like_non_null_not_folded() {
    // `arg(0) LIKE "a%"`, not folded
    let mut expr = like(Expr::arg(0), Expr::from("a%"));
    assert!(fold_expr_like(&mut expr).is_none());
}
