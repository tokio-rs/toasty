//! Tuple ordering comparisons (`<`, `<=`, `>`, `>=`) used by cursor and
//! keyset filters. SQL backends serialize these as row-value comparisons.

use crate::prelude::*;

fn sorted<T: Ord>(mut items: Vec<T>) -> Vec<T> {
    items.sort();
    items
}

#[driver_test(requires(sql))]
pub async fn tuple_ordering_timestamp_uuid(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;
    use toasty::stmt::IntoExpr;
    use uuid::Uuid;

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        id: Uuid,
        created_at: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let t1 = Timestamp::from_second(1_000)?;
    let t2 = Timestamp::from_second(2_000)?;
    let id_a = Uuid::from_u128(1);
    let id_b = Uuid::from_u128(2);
    let id_c = Uuid::from_u128(3);
    let id_d = Uuid::from_u128(4);

    // Lexicographic order on `(created_at, id)`:
    // (t1, id_a) < (t1, id_b) < (t2, id_c) < (t2, id_d)
    Item::create().id(id_a).created_at(t1).exec(&mut db).await?;
    Item::create().id(id_b).created_at(t1).exec(&mut db).await?;
    Item::create().id(id_c).created_at(t2).exec(&mut db).await?;
    Item::create().id(id_d).created_at(t2).exec(&mut db).await?;

    let fields = Item::fields();
    let key = (fields.created_at(), fields.id()).into_expr();
    let cursor = (t1, id_a);

    let gt: Vec<_> = Item::filter(key.clone().gt(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(gt.iter().map(|item| (item.created_at, item.id)).collect()),
        vec![(t1, id_b), (t2, id_c), (t2, id_d)]
    );

    let ge: Vec<_> = Item::filter(key.clone().ge(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(ge.iter().map(|item| (item.created_at, item.id)).collect()),
        vec![(t1, id_a), (t1, id_b), (t2, id_c), (t2, id_d)]
    );

    let lt: Vec<_> = Item::filter(key.clone().lt(cursor)).exec(&mut db).await?;
    assert!(lt.is_empty());

    let le: Vec<_> = Item::filter(key.clone().le(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(le.iter().map(|item| (item.created_at, item.id)).collect()),
        vec![(t1, id_a)]
    );

    // Literal tuple on the left: `(t1, id_a) < key` is `key > (t1, id_a)`.
    let reversed: Vec<_> = Item::filter(cursor.into_expr().lt(key))
        .exec(&mut db)
        .await?;
    assert_eq!(
        sorted(
            reversed
                .iter()
                .map(|item| (item.created_at, item.id))
                .collect()
        ),
        vec![(t1, id_b), (t2, id_c), (t2, id_d)]
    );

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn tuple_ordering_timestamp_i64(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;
    use toasty::stmt::IntoExpr;

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[auto]
        id: i64,
        created_at: Timestamp,
        seq: i64,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let t1 = Timestamp::from_second(1_000)?;
    let t2 = Timestamp::from_second(2_000)?;

    Item::create().created_at(t1).seq(1).exec(&mut db).await?;
    Item::create().created_at(t1).seq(2).exec(&mut db).await?;
    Item::create().created_at(t2).seq(1).exec(&mut db).await?;

    let fields = Item::fields();
    let key = (fields.created_at(), fields.seq()).into_expr();
    let cursor = (t1, 1_i64);

    let gt: Vec<_> = Item::filter(key.clone().gt(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(
            gt.iter()
                .map(|item| (item.created_at, item.seq, item.id))
                .collect()
        ),
        vec![(t1, 2, 2), (t2, 1, 3)]
    );

    let lt: Vec<_> = Item::filter(key.lt(cursor)).exec(&mut db).await?;
    assert!(lt.is_empty());

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn tuple_ordering_i64_uuid(test: &mut Test) -> Result<()> {
    use toasty::stmt::IntoExpr;
    use uuid::Uuid;

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        id: Uuid,
        seq: i64,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let id_a = Uuid::from_u128(1);
    let id_b = Uuid::from_u128(2);
    let id_c = Uuid::from_u128(3);

    Item::create().id(id_a).seq(1).exec(&mut db).await?;
    Item::create().id(id_b).seq(1).exec(&mut db).await?;
    Item::create().id(id_c).seq(2).exec(&mut db).await?;

    let fields = Item::fields();
    let key = (fields.seq(), fields.id()).into_expr();
    let cursor = (1_i64, id_a);

    let gt: Vec<_> = Item::filter(key.clone().gt(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(gt.iter().map(|item| (item.seq, item.id)).collect()),
        vec![(1, id_b), (2, id_c)]
    );

    let ge: Vec<_> = Item::filter(key.clone().ge(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(ge.iter().map(|item| (item.seq, item.id)).collect()),
        vec![(1, id_a), (1, id_b), (2, id_c)]
    );

    let le: Vec<_> = Item::filter(key.le(cursor)).exec(&mut db).await?;
    assert_eq!(
        sorted(le.iter().map(|item| (item.seq, item.id)).collect()),
        vec![(1, id_a)]
    );

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn tuple_ordering_empty_table(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;
    use toasty::stmt::IntoExpr;
    use uuid::Uuid;

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        id: Uuid,
        created_at: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let fields = Item::fields();
    let cursor = (Timestamp::UNIX_EPOCH, Uuid::nil());
    let key = (fields.created_at(), fields.id()).into_expr();
    let items = Item::filter(key.gt(cursor)).exec(&mut db).await?;
    assert!(items.is_empty());

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn tuple_ordering_null_element(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;
    use toasty::stmt::IntoExpr;

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[auto]
        id: i64,
        created_at: Timestamp,
        seq: Option<i64>,
        at: Option<Timestamp>,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let t1 = Timestamp::from_second(1_000)?;
    Item::create()
        .created_at(t1)
        .seq(1)
        .at(t1)
        .exec(&mut db)
        .await?;
    Item::create().created_at(t1).exec(&mut db).await?;

    let fields = Item::fields();

    // `None` stays a SQL NULL inside the row-value comparison. The query
    // must not panic; WHERE treats an UNKNOWN row comparison as false.
    let i64_null: Vec<_> = Item::filter(
        (fields.created_at(), fields.seq())
            .into_expr()
            .gt((t1, None::<i64>)),
    )
    .exec(&mut db)
    .await?;
    assert!(i64_null.is_empty());

    // `Option<Timestamp>` lowers through a decode cast. Pairing that cast
    // with NULL must strip the cast instead of rewriting `> NULL`.
    let ts_null: Vec<_> = Item::filter(
        (fields.created_at(), fields.at())
            .into_expr()
            .gt((t1, None::<Timestamp>)),
    )
    .exec(&mut db)
    .await?;
    assert!(ts_null.is_empty());

    let stored: Vec<_> = Item::filter(fields.created_at().eq(t1))
        .exec(&mut db)
        .await?;
    assert_eq!(stored.len(), 2);
    assert!(stored.iter().all(|item| item.id > 0));

    Ok(())
}
