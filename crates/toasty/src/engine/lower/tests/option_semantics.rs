use toasty_core::stmt::{BinaryOp, Expr, Query, Statement};

use crate as toasty;
use crate::{engine::lower::option_semantics::rewrite_none_comparisons, schema::Model};

#[derive(Debug, toasty::Model)]
struct Item {
    #[key]
    id: i64,
    bio: Option<String>,
}

fn rewrite(filter: Expr) -> Expr {
    let mut stmt = Statement::Query(Query::new_select(Item::id(), filter));
    rewrite_none_comparisons(&mut stmt);

    let select = stmt.as_query().unwrap().body.as_select_unwrap();
    select.filter.expr.clone().unwrap()
}

fn bio() -> Expr {
    Expr::ref_self_field(Item::id().field(1))
}

#[test]
fn none_orders_before_present_values() {
    let cases = [
        (BinaryOp::Gt, Expr::not(Expr::is_null(bio()))),
        (BinaryOp::Le, Expr::is_null(bio())),
        (BinaryOp::Lt, false.into()),
        (BinaryOp::Ge, true.into()),
    ];

    for (op, expected) in cases {
        assert_eq!(
            rewrite(Expr::binary_op(bio(), op, Expr::null())),
            expected,
            "{op}"
        );
        let commuted = op.commute().unwrap();
        assert_eq!(
            rewrite(Expr::binary_op(Expr::null(), commuted, bio())),
            expected,
            "{commuted} commuted"
        );
    }
}

#[test]
fn between_with_none_bound_splits_into_comparisons() {
    let upper = || Expr::from("m");

    assert_eq!(
        rewrite(Expr::between(bio(), Expr::null(), Expr::null())),
        Expr::and(true, Expr::is_null(bio()))
    );
    assert_eq!(
        rewrite(Expr::between(bio(), Expr::null(), upper())),
        Expr::and(true, Expr::le(bio(), upper()))
    );
    assert_eq!(
        rewrite(Expr::between(bio(), upper(), Expr::null())),
        Expr::and(Expr::ge(bio(), upper()), Expr::is_null(bio()))
    );
}
