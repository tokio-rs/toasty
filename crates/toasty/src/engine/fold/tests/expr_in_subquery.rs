use crate::engine::fold::expr_in_subquery::fold_expr_in_subquery;
use toasty_core::stmt::{Expr, ExprInSubquery, Query, Values};

fn subquery() -> Query {
    Query::values(Values::new(vec![Expr::from(1_i64)]))
}

fn in_subquery(expr: Expr) -> ExprInSubquery {
    let Expr::InSubquery(in_subquery) = Expr::in_subquery(expr, subquery()) else {
        unreachable!()
    };
    in_subquery
}

#[test]
fn null_in_subquery_becomes_null() {
    // `null IN (values(1))` → `null`
    let mut expr = in_subquery(Expr::null());
    let result = fold_expr_in_subquery(&mut expr);

    assert!(result.unwrap().is_value_null());
}

#[test]
fn null_not_in_subquery_not_folded() {
    // `null NOT IN (q)` is `true` when `q` returns no rows, so it stays.
    let Expr::InSubquery(mut expr) = Expr::not_in_subquery(Expr::null(), subquery()) else {
        unreachable!()
    };
    assert!(fold_expr_in_subquery(&mut expr).is_none());
}

#[test]
fn non_null_in_subquery_not_folded() {
    // `arg(0) IN (values(1))`, not folded
    let mut expr = in_subquery(Expr::arg(0));
    assert!(fold_expr_in_subquery(&mut expr).is_none());
}
