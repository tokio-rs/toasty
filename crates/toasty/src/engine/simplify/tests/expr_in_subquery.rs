use super::test_schema;
use crate::engine::simplify::Simplify;
use toasty_core::stmt::{Expr, MatchArm, Projection, Query, Value, Values, VisitMut};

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

fn subquery() -> Query {
    Query::values(Values::new(vec![Expr::from("x")]))
}

fn is_present_check(expr: &Expr) -> bool {
    matches!(expr, Expr::Not(not)
        if matches!(&*not.expr, Expr::IsNull(is_null)
            if !is_null.negated && matches!(*is_null.expr, Expr::Arg(_))))
}

#[test]
fn in_subquery_over_presence_match_is_eliminated() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // match(...) IN (q) → not(is_null(arg(0))) AND arg(0) IN (q)
    let mut expr = Expr::in_subquery(optional_embed_field(), subquery());
    simplify.visit_expr_mut(&mut expr);

    let Expr::And(and) = &expr else {
        panic!("expected And, got {expr:?}");
    };
    assert_eq!(and.len(), 2, "{expr:?}");
    assert!(is_present_check(&and.operands[0]), "{expr:?}");
    assert!(
        matches!(&and.operands[1], Expr::InSubquery(in_subquery)
            if matches!(*in_subquery.expr, Expr::Arg(_))
                && *in_subquery.query == subquery()
                && !in_subquery.negated),
        "{expr:?}"
    );
}

#[test]
fn not_in_subquery_over_presence_match_keeps_its_flag() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // A `None` row keeps `null NOT IN (q)`: it is `true` for an empty `q`.
    let mut expr = Expr::not_in_subquery(optional_embed_field(), subquery());
    simplify.visit_expr_mut(&mut expr);

    let Expr::Or(or) = &expr else {
        panic!("expected Or, got {expr:?}");
    };
    assert_eq!(or.len(), 2, "{expr:?}");
    assert!(
        matches!(&or.operands[0], Expr::And(and)
            if is_present_check(&and.operands[0])
                && matches!(&and.operands[1], Expr::InSubquery(in_subquery)
                    if matches!(*in_subquery.expr, Expr::Arg(_)) && in_subquery.negated)),
        "{expr:?}"
    );
}
