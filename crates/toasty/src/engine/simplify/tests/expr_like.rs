use super::test_schema;
use crate::engine::simplify::Simplify;
use toasty_core::stmt::{Expr, MatchArm, Projection, Value, VisitMut};

/// The presence `Match` an `Option<Embed>` decodes through, projected to its
/// first field: `match is_null(arg(0)) { false => project(record([arg(0)]), 0),
/// _ => project(null, 0) }`.
fn optional_embed_field() -> Expr {
    Expr::match_expr(
        Expr::is_null(Expr::arg(0)),
        vec![MatchArm {
            pattern: Value::Bool(false),
            expr: Expr::project(Expr::record([Expr::arg(0)]), Projection::from(0)),
        }],
        Expr::project(Expr::null(), Projection::from(0)),
    )
}

/// Asserts `expr` is `not(is_null(arg(0))) AND <test on arg(0)>`, the `None`
/// else branch pruned.
fn assert_present_and(expr: &Expr, is_test: impl Fn(&Expr) -> bool) {
    let Expr::And(and) = expr else {
        panic!("expected And, got {expr:?}");
    };
    assert_eq!(and.len(), 2, "{expr:?}");
    assert!(
        matches!(&and.operands[0], Expr::Not(not)
            if matches!(&*not.expr, Expr::IsNull(is_null)
                if !is_null.negated && matches!(*is_null.expr, Expr::Arg(_)))),
        "{expr:?}"
    );
    assert!(is_test(&and.operands[1]), "{expr:?}");
}

#[test]
fn like_over_presence_match_is_eliminated() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // match(...) LIKE "%x%" → not(is_null(arg(0))) AND arg(0) LIKE "%x%"
    let mut expr = Expr::like(optional_embed_field(), Expr::from("%x%"));
    simplify.visit_expr_mut(&mut expr);

    assert_present_and(&expr, |test| {
        matches!(test, Expr::Like(like)
            if matches!(*like.expr, Expr::Arg(_))
                && matches!(&*like.pattern, Expr::Value(Value::String(p)) if p == "%x%")
                && like.escape.is_none()
                && !like.case_insensitive)
    });
}

#[test]
fn ilike_with_escape_keeps_its_flags() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    let mut expr = Expr::ilike_with_escape(optional_embed_field(), Expr::from("x\\%"), '\\');
    simplify.visit_expr_mut(&mut expr);

    assert_present_and(&expr, |test| {
        matches!(test, Expr::Like(like)
            if matches!(*like.expr, Expr::Arg(_))
                && like.escape == Some('\\')
                && like.case_insensitive)
    });
}

#[test]
fn starts_with_over_presence_match_is_eliminated() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // starts_with(match(...), "x") → not(is_null(arg(0))) AND starts_with(arg(0), "x")
    let mut expr = Expr::starts_with(optional_embed_field(), Expr::from("x"));
    simplify.visit_expr_mut(&mut expr);

    assert_present_and(&expr, |test| {
        matches!(test, Expr::StartsWith(starts_with)
            if matches!(*starts_with.expr, Expr::Arg(_))
                && matches!(&*starts_with.prefix, Expr::Value(Value::String(p)) if p == "x"))
    });
}
