//! Tests for `IN`/`NOT IN` list filters.
//!
//! On PostgreSQL the engine rewrites `expr IN (...)` to `expr = ANY($1)` and
//! `expr NOT IN (...)` to `expr <> ALL($1)`, binding the list as a single
//! array parameter. Other SQL drivers continue to expand the list into one
//! parameter per item. These tests cover both code paths via a single
//! `Item` scenario, with each test exercising a different element type or
//! list shape.
//!
//! Assertions on the issued driver op are gated on `bind_list_param +
//! predicate_match_any`: when both are on (PostgreSQL) a single
//! `Value::List` param typed `List(elem)` is expected; otherwise N scalar
//! params each typed `elem`.

use crate::prelude::*;
use toasty::stmt::IntoExpr;

use toasty_core::{
    driver::{Capability, Operation, operation::QuerySql},
    schema::db,
    stmt,
};

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn in_list_string(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    toasty::create!(Item::[
        { name: "a", n: 1 },
        { name: "b", n: 2 },
        { name: "c", n: 3 },
        { name: "d", n: 4 },
    ])
    .exec(&mut db)
    .await?;

    t.log().clear();

    let items = Item::filter(Item::fields().name().in_list(["a", "c"]))
        .exec(&mut db)
        .await?;

    assert_eq!(items.len(), 2);
    let mut names: Vec<_> = items.iter().map(|i| i.name.clone()).collect();
    names.sort();
    assert_eq!(names, vec!["a".to_string(), "c".to_string()]);

    if t.capability().sql() {
        let elem = column_storage_ty(&db, "items", "name");
        assert_in_list_bind(&pop_select(t), t.capability(), &elem, Some(2));
    }

    Ok(())
}

/// A list may hold other fields, alone or next to constants. Each item is
/// compared like `eq`, including for a type stored in another form.
#[driver_test(requires(scan))]
pub async fn in_list_with_fields(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        id: i64,

        n: i64,
        low: i64,
        high: i64,

        owner: uuid::Uuid,
        editor: uuid::Uuid,
        reviewer: uuid::Uuid,
    }

    let mut db = test.setup_db(models!(Item)).await;
    let user = uuid::Uuid::from_u128;
    toasty::create!(Item::[
        { id: 1, n: 1, low: 1, high: 9, owner: user(1), editor: user(1), reviewer: user(9) },
        { id: 2, n: 9, low: 1, high: 9, owner: user(9), editor: user(1), reviewer: user(9) },
        { id: 3, n: 5, low: 1, high: 9, owner: user(5), editor: user(1), reviewer: user(9) },
        { id: 4, n: 7, low: 1, high: 9, owner: user(7), editor: user(1), reviewer: user(9) },
    ])
    .exec(&mut db)
    .await?;

    let item = Item::fields();
    for (filter, inside, outside) in [
        (
            item.n().in_list([item.low(), item.high()]),
            vec![1, 2],
            vec![3, 4],
        ),
        (
            item.n().in_list([
                IntoExpr::<i64>::into_expr(item.low()),
                5_i64.into_expr(),
                7_i64.into_expr(),
            ]),
            vec![1, 3, 4],
            vec![2],
        ),
        (
            item.owner().in_list([item.editor(), item.reviewer()]),
            vec![1, 2],
            vec![3, 4],
        ),
    ] {
        for (filter, expected) in [(filter.clone(), inside), (filter.not(), outside)] {
            let items = Item::filter(filter).exec(&mut db).await?;
            let mut ids: Vec<_> = items.iter().map(|item| item.id).collect();
            ids.sort();
            assert_eq!(ids, expected);
        }
    }

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn not_in_list_string(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    toasty::create!(Item::[
        { name: "a", n: 1 },
        { name: "b", n: 2 },
        { name: "c", n: 3 },
        { name: "d", n: 4 },
    ])
    .exec(&mut db)
    .await?;

    t.log().clear();

    // `NOT IN [a, c]` → on PG this lowers to `name <> ALL($1)`.
    let items = Item::filter(Item::fields().name().in_list(["a", "c"]).not())
        .exec(&mut db)
        .await?;

    assert_eq!(items.len(), 2);
    let mut names: Vec<_> = items.iter().map(|i| i.name.clone()).collect();
    names.sort();
    assert_eq!(names, vec!["b".to_string(), "d".to_string()]);

    if t.capability().sql() {
        let elem = column_storage_ty(&db, "items", "name");
        assert_in_list_bind(&pop_select(t), t.capability(), &elem, Some(2));
    }

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn in_list_empty(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    toasty::create!(Item::[
        { name: "a", n: 1 },
        { name: "b", n: 2 },
    ])
    .exec(&mut db)
    .await?;

    t.log().clear();

    // Empty list — `IN ()` is unsatisfiable; the simplifier folds the
    // predicate to `false` and the engine short-circuits before issuing
    // any driver op. If this regresses and an empty list reached
    // extract_params, `finalize_ty` would panic on `List(Unknown)` (no
    // column refinement runs on a folded branch).
    let empty: Vec<String> = vec![];
    let items = Item::filter(Item::fields().name().in_list(empty))
        .exec(&mut db)
        .await?;

    assert!(items.is_empty(), "IN () must match nothing, got {items:?}");
    assert!(
        t.log().is_empty(),
        "empty IN () should short-circuit before issuing any driver op",
    );

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn in_list_i64_large(t: &mut Test) -> Result<()> {
    // Regression guard: with PG's gate on, the engine must bind the whole
    // list as a single `Value::List` param. With the gate off (SQLite,
    // MySQL), the engine must still emit one bind per item.

    let mut db = setup(t).await;

    for n in 0..200_i64 {
        Item::create()
            .name(format!("item-{n}"))
            .n(n)
            .exec(&mut db)
            .await?;
    }

    let needles: Vec<i64> = (0..200_i64).step_by(2).collect();
    let expected = needles.len();

    t.log().clear();

    let items = Item::filter(Item::fields().n().in_list(needles))
        .exec(&mut db)
        .await?;

    assert_eq!(items.len(), expected);

    if t.capability().sql() {
        let elem = column_storage_ty(&db, "items", "n");
        assert_in_list_bind(&pop_select(t), t.capability(), &elem, Some(expected));
    }

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn in_list_id(t: &mut Test) -> Result<()> {
    // Filter by the auto-generated id. Runs once per ID variant, so this
    // exercises the PG driver's per-element-type dispatch for both `u64`
    // (INT8) and `uuid::Uuid` (UUID) bind paths.

    let mut db = setup(t).await;

    let items = toasty::create!(Item::[
        { name: "a", n: 1 },
        { name: "b", n: 2 },
        { name: "c", n: 3 },
        { name: "d", n: 4 },
    ])
    .exec(&mut db)
    .await?;

    let needles = vec![items[0].id, items[2].id];

    t.log().clear();

    let found = Item::filter(Item::fields().id().in_list(needles))
        .exec(&mut db)
        .await?;

    assert_eq!(found.len(), 2);
    let mut names: Vec<_> = found.iter().map(|i| i.name.clone()).collect();
    names.sort();
    assert_eq!(names, vec!["a".to_string(), "c".to_string()]);

    if t.capability().sql() {
        let elem = column_storage_ty(&db, "items", "id");
        assert_in_list_bind(&pop_select(t), t.capability(), &elem, Some(2));
    }

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn in_list_with_null(t: &mut Test) -> Result<()> {
    // Exercises the PG driver's `Vec<Option<T>>` bind path: a `None` in the
    // list maps to a SQL NULL inside the bound array.
    //
    // SQL semantics: `bio IN ('rusty', NULL)` is true when `bio = 'rusty'`
    // and unknown (treated as false in WHERE) when `bio` is NULL or differs
    // — the NULL in the list never matches anything.

    let mut db = setup(t).await;

    toasty::create!(Item::[
        { name: "a", n: 1, bio: "rusty" },
        { name: "b", n: 2 },
        { name: "c", n: 3, bio: "databases" },
    ])
    .exec(&mut db)
    .await?;

    t.log().clear();

    let needles: Vec<Option<String>> = vec![Some("rusty".to_string()), None];
    let items = Item::filter(Item::fields().bio().in_list(needles))
        .exec(&mut db)
        .await?;

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "a");

    if t.capability().sql() {
        // The per-item path's scalar count is implementation-defined here
        // (the engine may drop the null operand at extract time), so pass
        // `None` to skip the count check; element-type assertions still run.
        let elem = column_storage_ty(&db, "items", "bio");
        assert_in_list_bind(&pop_select(t), t.capability(), &elem, None);
    }

    Ok(())
}

// ============================================================================
// Helpers
// ============================================================================

/// Pop ops from the log until the SELECT `QuerySql` is found.
#[track_caller]
fn pop_select(t: &mut Test) -> QuerySql {
    while !t.log().is_empty() {
        if let Operation::QuerySql(q) = t.log().pop_op()
            && matches!(q.stmt, stmt::Statement::Query(_))
        {
            return q;
        }
    }
    panic!("expected a SELECT QuerySql op in the log");
}

/// Assert that an `IN`-list query was bound according to the driver's
/// capabilities. With both `bind_list_param` and `predicate_match_any` on
/// (PostgreSQL), expects a single `Value::List` param typed
/// `List(elem)`. Otherwise expects `expected_scalars` scalar params, each
/// typed `elem`.
#[track_caller]
fn assert_in_list_bind(
    query: &QuerySql,
    cap: &Capability,
    elem: &db::Type,
    expected_scalars: Option<usize>,
) {
    if cap.bind_list_param && cap.predicate_match_any {
        let expected_ty = db::Type::List(Box::new(elem.clone()));
        assert_struct!(query, {
            params: [{
                value: stmt::Value::List(_),
                ty: == expected_ty,
            }],
        });
    } else {
        if let Some(n) = expected_scalars {
            assert_eq!(query.params.len(), n);
        }
        for (i, p) in query.params.iter().enumerate() {
            assert_eq!(
                &p.ty, elem,
                "params[{i}].ty should be the column storage type"
            );
        }
    }
}
