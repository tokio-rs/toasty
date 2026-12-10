use super::test_schema;
use crate::engine::simplify::Simplify;
use toasty_core::stmt::{Expr, ExprAny, ExprMap, ExprOr, Value};

/// Helper to construct an "any of" expression.
fn any_of(expr: Expr) -> ExprAny {
    ExprAny {
        expr: Box::new(expr),
    }
}

/// Helper for making a map expression.
fn map_expr(base: Expr, map: Expr) -> Expr {
    Expr::Map(ExprMap {
        base: Box::new(base),
        map: Box::new(map),
    })
}

/// Helper for making a value list.
fn value_list(values: Vec<Value>) -> Expr {
    Expr::Value(Value::List(values))
}

#[test]
fn non_map_returns_none() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    let expr = any_of(Expr::arg(0));
    let result = simplify.simplify_expr_any(&expr);

    assert!(result.is_none());
}

#[test]
fn non_const_base_returns_none() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // Map with non-constant base (arg(0))
    let expr = any_of(map_expr(Expr::arg(0), Expr::arg(0)));
    let result = simplify.simplify_expr_any(&expr);

    assert!(result.is_none());
}

#[test]
fn empty_const_list_becomes_false() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // `any(map([], x => x)) → false`
    let expr = any_of(map_expr(value_list(vec![]), Expr::arg(0)));
    let result = simplify.simplify_expr_any(&expr);

    assert!(result.is_some());
    assert!(result.unwrap().is_false());
}

#[test]
fn single_item_unwrapped() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // `any(map([42], x => x)) → 42`
    let expr = any_of(map_expr(value_list(vec![Value::from(42i64)]), Expr::arg(0)));
    let result = simplify.simplify_expr_any(&expr);

    assert!(matches!(result, Some(Expr::Value(Value::I64(42)))));
}

#[test]
fn multiple_items_become_or() {
    let schema = test_schema();
    let mut simplify = Simplify::new(&schema, &toasty_core::driver::Capability::SQLITE);

    // `any(map([1, 2], x => x)) → or(1, 2)`
    let expr = any_of(map_expr(
        value_list(vec![Value::from(1i64), Value::from(2i64)]),
        Expr::arg(0),
    ));
    let result = simplify.simplify_expr_any(&expr);

    assert!(matches!(
        result,
        Some(Expr::Or(ExprOr { operands }))
            if operands.len() == 2
                && operands[0] == Expr::Value(Value::from(1i64))
                && operands[1] == Expr::Value(Value::from(2i64))
    ));
}

#[test]
fn simplifies_expanded_operands() {
    use crate as toasty;
    use crate::schema::Model;

    #[allow(dead_code)]
    #[derive(toasty::Model)]
    struct Item {
        #[key]
        id: i64,
    }

    let schema = super::test_schema_with(&[Item::schema()]);
    let model = schema.app.model(Item::id());
    let simplify = Simplify::new(&schema, &toasty_core::driver::Capability::DYNAMODB);
    let mut simplify = simplify.scope(model.as_root_unwrap());

    // `any(map([1, null], x => x IS NOT NULL AND id == x))` expands and simplifies
    // to `id == 1`.
    let id_field = Expr::Reference(toasty_core::stmt::ExprReference::Field {
        nesting: 0,
        index: 0,
    });
    let expr = any_of(map_expr(
        value_list(vec![Value::from(1i64), Value::Null]),
        Expr::and(
            Expr::is_not_null(Expr::arg(0)),
            Expr::eq(id_field.clone(), Expr::arg(0)),
        ),
    ));
    let result = simplify.simplify_expr_any(&expr);

    assert_eq!(result, Some(Expr::eq(id_field, 1i64)));
}
