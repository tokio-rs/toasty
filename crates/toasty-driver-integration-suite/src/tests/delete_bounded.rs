//! Bounded deletes (`.limit(n).delete()`) and counted deletes
//! (`.delete().affected_count()`).

use crate::prelude::*;
use toasty_core::{
    driver::{Dialect, Operation},
    stmt::{Expr, Statement},
};

/// A bounded delete removes at most `n` rows, and `.exec()` still returns `()`.
#[driver_test(requires(bounded_delete), scenario(crate::scenarios::user_with_age))]
pub async fn bounded_delete_unit_exec(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..10)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    let (): () = User::all().limit(3).delete().exec(&mut db).await?;

    assert_struct!(User::all().exec(&mut db).await?, [_, _, _, _, _, _, _]);
    Ok(())
}

/// A bounded delete is sent as exactly one driver statement. MySQL and MariaDB
/// render the bound natively; other backends carry it in a primary-key
/// subquery.
#[driver_test(requires(bounded_delete), scenario(crate::scenarios::user_with_age))]
pub async fn bounded_delete_is_one_statement(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..5)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    t.log().clear();
    User::filter(User::fields().age().lt(4))
        .limit(2)
        .delete()
        .exec(&mut db)
        .await?;

    let (op, _) = t.log().pop();
    assert!(t.log().is_empty(), "expected exactly one driver operation");

    if matches!(t.capability().sql, Some(Dialect::Mysql | Dialect::MariaDb)) {
        assert_struct!(op, Operation::QuerySql({
            stmt: Statement::Delete({
                limit: Some(_),
                filter.expr: Some(Expr::BinaryOp(_)),
            }),
        }));
    } else {
        assert_struct!(op, Operation::QuerySql({
            stmt: Statement::Delete({
                limit: None,
                filter.expr: Some(Expr::And({
                    operands: [Expr::BinaryOp(_), Expr::InSubquery(_)],
                })),
            }),
        }));
    }

    let users = User::all().exec(&mut db).await?;
    assert_struct!(users, #({ age: 2 }, { age: 3 }, { age: 4 }));
    Ok(())
}

/// `.affected_count()` reports the rows a bounded delete removed, and repeated
/// batches drain the eligible set.
#[driver_test(
    requires(and(bounded_delete, delete_count)),
    scenario(crate::scenarios::user_with_age)
)]
pub async fn bounded_delete_counts_batches(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..10)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    let mut batches = vec![];
    loop {
        let deleted: u64 = User::filter(User::fields().age().lt(8))
            .limit(3)
            .delete()
            .affected_count()
            .exec(&mut db)
            .await?;

        batches.push(deleted);
        if deleted == 0 {
            break;
        }
    }
    assert_struct!(batches, [3, 3, 2, 0]);

    let users = User::all().exec(&mut db).await?;
    assert_struct!(users, #({ age: 8 }, { age: 9 }));
    Ok(())
}

/// `.order_by()` chooses which matching rows a bounded delete removes.
#[driver_test(requires(bounded_delete), scenario(crate::scenarios::user_with_age))]
pub async fn bounded_delete_ordered(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..10)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    User::all()
        .order_by(User::fields().age().asc())
        .limit(3)
        .delete()
        .exec(&mut db)
        .await?;

    let users = User::all().exec(&mut db).await?;
    assert_struct!(
        users,
        #({ age: 3 }, { age: 4 }, { age: 5 }, { age: 6 }, { age: 7 }, { age: 8 }, { age: 9 })
    );

    User::filter(User::fields().age().lt(8))
        .order_by(User::fields().age().desc())
        .limit(2)
        .delete()
        .exec(&mut db)
        .await?;

    let users = User::all().exec(&mut db).await?;
    assert_struct!(users, #({ age: 3 }, { age: 4 }, { age: 5 }, { age: 8 }, { age: 9 }));
    Ok(())
}

/// A bound larger than the match set deletes only the matches.
#[driver_test(
    requires(and(bounded_delete, delete_count)),
    scenario(crate::scenarios::user_with_age)
)]
pub async fn bounded_delete_fewer_matches(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..6)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    let deleted = User::filter(User::fields().age().ge(4))
        .limit(100)
        .delete()
        .affected_count()
        .exec(&mut db)
        .await?;
    assert_eq!(deleted, 2);

    let users = User::all().exec(&mut db).await?;
    assert_struct!(users, #({ age: 0 }, { age: 1 }, { age: 2 }, { age: 3 }));
    Ok(())
}

/// `.first()` and `.one()` carry a limit of 1, so deleting through them
/// removes at most one row.
#[driver_test(
    requires(and(bounded_delete, delete_count)),
    scenario(crate::scenarios::user_with_age)
)]
pub async fn bounded_delete_first_and_one(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..5)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    // Generated query builders offer `.delete()` only on list queries; the
    // untyped `Query` offers it on single-row queries too.
    use toasty::stmt::{List, Query};

    Query::<List<User>>::all()
        .order_by(User::fields().age().asc())
        .first()
        .delete()
        .exec(&mut db)
        .await?;

    let deleted = Query::<List<User>>::all()
        .order_by(User::fields().age().desc())
        .one()
        .delete()
        .affected_count()
        .exec(&mut db)
        .await?;
    assert_eq!(deleted, 1);

    let users = User::all().exec(&mut db).await?;
    assert_struct!(users, #({ age: 1 }, { age: 2 }, { age: 3 }));
    Ok(())
}

/// `.limit(0)` succeeds without sending a data statement.
#[driver_test(
    requires(and(bounded_delete, delete_count)),
    scenario(crate::scenarios::user_with_age)
)]
pub async fn bounded_delete_limit_zero(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..3)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    t.log().clear();
    let deleted = User::all()
        .limit(0)
        .delete()
        .affected_count()
        .exec(&mut db)
        .await?;
    User::all().limit(0).delete().exec(&mut db).await?;

    assert_eq!(deleted, 0);
    assert!(t.log().is_empty(), "LIMIT 0 must not reach the driver");
    assert_struct!(User::all().exec(&mut db).await?, [_, _, _]);
    Ok(())
}

/// An unbounded counted delete reports every row it removed; no match is 0.
#[driver_test(requires(delete_count), scenario(crate::scenarios::user_with_age))]
pub async fn counted_delete_unbounded(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..5)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    let deleted = User::filter(User::fields().age().lt(3))
        .delete()
        .affected_count()
        .exec(&mut db)
        .await?;
    assert_eq!(deleted, 3);

    let deleted = User::filter(User::fields().age().lt(3))
        .delete()
        .affected_count()
        .exec(&mut db)
        .await?;
    assert_eq!(deleted, 0);

    let users = User::all().exec(&mut db).await?;
    assert_struct!(users, #({ age: 3 }, { age: 4 }));
    Ok(())
}

/// Counted deletes compose with `toasty::batch`.
#[driver_test(
    requires(and(bounded_delete, delete_count)),
    scenario(crate::scenarios::user_with_age)
)]
pub async fn counted_delete_in_batch(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..10)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    let (bounded, unbounded, ()): (u64, u64, ()) = toasty::batch((
        User::filter(User::fields().age().lt(5))
            .limit(2)
            .delete()
            .affected_count(),
        User::filter(User::fields().age().ge(8))
            .delete()
            .affected_count(),
        User::filter(User::fields().age().eq(7)).delete(),
    ))
    .exec(&mut db)
    .await?;

    assert_eq!(bounded, 2);
    assert_eq!(unbounded, 2);
    assert_struct!(User::all().exec(&mut db).await?, [_, _, _, _, _]);
    Ok(())
}

/// A bounded delete selects candidates by the complete composite key.
#[driver_test(requires(and(bounded_delete, delete_count)))]
pub async fn bounded_delete_composite_key(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[key(partition = kind, local = seq)]
    struct Event {
        kind: String,
        seq: i64,
    }

    let mut db = t.setup_db(models!(Event)).await;

    // The same `seq` values exist under both partitions, so a bound applied
    // to one key component alone would remove more than `n` rows.
    let mut create = Event::create_many();
    for kind in ["a", "b"] {
        for seq in 0..4 {
            create = create.item(Event::create().kind(kind).seq(seq));
        }
    }
    create.exec(&mut db).await?;

    let deleted = Event::all()
        .order_by((Event::fields().kind().asc(), Event::fields().seq().asc()))
        .limit(3)
        .delete()
        .affected_count()
        .exec(&mut db)
        .await?;
    assert_eq!(deleted, 3);

    let events = Event::all().exec(&mut db).await?;
    assert_struct!(
        events,
        #(
            { kind: "a", seq: 3 },
            { kind: "b", seq: 0 },
            { kind: "b", seq: 1 },
            { kind: "b", seq: 2 },
            { kind: "b", seq: 3 },
        )
    );
    Ok(())
}

/// An offset cannot be honored by a bounded delete and is rejected before
/// anything is written.
#[driver_test(requires(bounded_delete), scenario(crate::scenarios::user_with_age))]
pub async fn bounded_delete_rejects_offset(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..3)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    t.log().clear();
    let err = User::all()
        .limit(1)
        .offset(1)
        .delete()
        .exec(&mut db)
        .await
        .unwrap_err();

    assert!(err.is_unsupported_feature(), "unexpected error: {err}");
    assert!(t.log().is_empty());
    assert_struct!(User::all().exec(&mut db).await?, [_, _, _]);
    Ok(())
}

/// A delete that Toasty expands into cascading writes cannot be bounded or
/// counted: the bound and count would not describe one statement.
#[driver_test(
    id(ID),
    requires(and(bounded_delete, delete_count)),
    scenario(crate::scenarios::has_many_belongs_to)
)]
pub async fn bounded_delete_rejects_cascade(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;
    Todo::create()
        .title("one")
        .user(&user)
        .exec(&mut db)
        .await?;

    t.log().clear();
    let err = User::all()
        .limit(1)
        .delete()
        .exec(&mut db)
        .await
        .unwrap_err();
    assert!(err.is_unsupported_feature(), "unexpected error: {err}");

    let err = User::all()
        .delete()
        .affected_count()
        .exec(&mut db)
        .await
        .unwrap_err();
    assert!(err.is_unsupported_feature(), "unexpected error: {err}");

    assert!(t.log().is_empty());
    assert_struct!(User::all().exec(&mut db).await?, [{ name: "Alice" }]);
    Ok(())
}

/// A filter that traverses a relation is rejected for bounded deletes.
#[driver_test(
    id(ID),
    requires(bounded_delete),
    scenario(crate::scenarios::has_many_belongs_to)
)]
pub async fn bounded_delete_rejects_relation_filter(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;
    Todo::create()
        .title("one")
        .user(&user)
        .exec(&mut db)
        .await?;

    t.log().clear();
    let err = Todo::filter(Todo::fields().user().name().eq("Alice"))
        .limit(1)
        .delete()
        .exec(&mut db)
        .await
        .unwrap_err();

    assert!(err.is_unsupported_feature(), "unexpected error: {err}");
    assert_struct!(Todo::all().exec(&mut db).await?, [{ title: "one" }]);
    Ok(())
}

/// Drivers without bounded-delete support reject it before writing; ordinary
/// deletes keep working.
#[driver_test(
    requires(not(bounded_delete)),
    scenario(crate::scenarios::user_with_age)
)]
pub async fn bounded_delete_unsupported(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..3)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    t.log().clear();
    let err = User::all()
        .limit(1)
        .delete()
        .exec(&mut db)
        .await
        .unwrap_err();
    assert!(err.is_unsupported_feature(), "unexpected error: {err}");
    assert!(t.log().is_empty());

    User::filter(User::fields().age().eq(0))
        .delete()
        .exec(&mut db)
        .await?;
    assert_struct!(User::all().exec(&mut db).await?, [_, _]);
    assert_struct!(
        User::filter(User::fields().age().eq(0))
            .exec(&mut db)
            .await?,
        []
    );
    Ok(())
}

/// Drivers without exact delete counts reject `.affected_count()` before
/// writing.
#[driver_test(requires(not(delete_count)), scenario(crate::scenarios::user_with_age))]
pub async fn counted_delete_unsupported(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    (0..3)
        .fold(User::create_many(), |c, age| {
            c.item(User::create().name("user").age(age))
        })
        .exec(&mut db)
        .await?;

    t.log().clear();
    let err = User::filter(User::fields().age().eq(0))
        .delete()
        .affected_count()
        .exec(&mut db)
        .await
        .unwrap_err();
    assert!(err.is_unsupported_feature(), "unexpected error: {err}");
    assert!(t.log().is_empty());
    assert_struct!(User::all().exec(&mut db).await?, [_, _, _]);
    Ok(())
}
