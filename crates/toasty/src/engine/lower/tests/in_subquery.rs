//! Tests for `lower::in_subquery::finish_in_subquery`.

use crate::engine::lower::in_subquery::finish_in_subquery;
use crate::engine::test_util::test_schema;
use toasty_core::{
    schema::db::TableId,
    stmt::{
        self, Expr, ExprColumn, ExprContext, MatchArm, Projection, Query, Returning, Select, Value,
    },
};

fn column(column: usize) -> Expr {
    Expr::column(ExprColumn {
        nesting: 0,
        table: 0,
        column,
    })
}

/// The decoded value of an `Option<Newtype>` over column 1, as lowering
/// leaves it: `match is_null(col1) { false => record([col1]), _ => null }`.
fn presence_match() -> Expr {
    Expr::match_expr(
        Expr::is_null(column(1)),
        vec![MatchArm {
            pattern: Value::Bool(false),
            expr: Expr::record([column(1)]),
        }],
        Expr::null(),
    )
}

fn present_guard() -> Expr {
    Expr::eq(Expr::is_null(column(1)), Value::Bool(false))
}

/// A `SELECT` from table 0 returning `record([returned])`.
fn select_query(returned: Expr) -> Query {
    let mut select = Select::new(TableId(0), true);
    select.returning = Returning::Project(Expr::record([returned]));
    Query::new(select)
}

fn returned(query: &Query) -> &[Expr] {
    &query
        .body
        .as_select_unwrap()
        .returning
        .as_project_unwrap()
        .as_record_unwrap()
        .fields
}

#[test]
fn projected_presence_match_moves_its_guard_to_the_filter() {
    let schema = test_schema();
    let cx = ExprContext::new(&schema);

    // select project(match(..), [0]) from t
    //   → select project(record([col1]), [0]) from t where is_null(col1) == false
    // (post-lower simplification reduces the projection to `col1`)
    let mut query = select_query(Expr::project(presence_match(), Projection::from(0)));
    finish_in_subquery(&cx, &mut query, false);

    assert_eq!(
        returned(&query),
        [Expr::project(
            Expr::record([column(1)]),
            Projection::from(0)
        )]
    );
    let filter = query.body.as_select_unwrap().filter.as_expr();
    assert_eq!(*filter, present_guard());
}

#[test]
fn limited_presence_match_filters_after_the_limit() {
    let schema = test_schema();
    let cx = ExprContext::new(&schema);

    // select match(..) from t limit 1
    //   → select tbl.column0 from (select record([col1]), is_null(col1) == false
    //                              from t limit 1) as tbl
    //     where tbl.column1 == true
    let mut query = select_query(presence_match());
    query.limit = Some(stmt::Limit::Offset(stmt::LimitOffset {
        limit: Expr::from(1_i64),
        offset: None,
    }));
    finish_in_subquery(&cx, &mut query, false);

    let outer = query.body.as_select_unwrap();
    assert_eq!(returned(&query), [column(0)]);
    assert_eq!(*outer.filter.as_expr(), Expr::eq(column(1), true));

    let stmt::Source::Table(source) = &outer.source else {
        panic!("expected a table source, got {:?}", outer.source);
    };
    let [stmt::TableRef::Derived(derived)] = &source.tables[..] else {
        panic!("expected one derived table, got {:?}", source.tables);
    };
    let inner = &derived.subquery;
    assert!(inner.limit.is_some());
    assert_eq!(
        returned(inner),
        [Expr::record([column(1)]), present_guard()]
    );
    assert!(inner.body.as_select_unwrap().filter.as_expr().is_true());
}

#[test]
fn match_with_several_values_is_left_in_place() {
    let schema = test_schema();
    let cx = ExprContext::new(&schema);

    // Both branches produce a value, so neither can be dropped.
    let two_valued = Expr::match_expr(
        column(0),
        vec![MatchArm {
            pattern: Value::from(1_i64),
            expr: column(1),
        }],
        column(2),
    );
    let mut query = select_query(two_valued.clone());
    finish_in_subquery(&cx, &mut query, false);

    assert_eq!(returned(&query), [two_valued]);
    assert!(query.body.as_select_unwrap().filter.as_expr().is_true());
}
