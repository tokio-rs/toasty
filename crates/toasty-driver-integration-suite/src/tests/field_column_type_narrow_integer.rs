//! A value compared against an integer column narrower than its field type
//! (`#[column(type = int(3))]` on an `i64`) is converted to the column's
//! type. No stored value equals a value out of that range, and every stored
//! value lies on the same side of it, so the comparison matches the same rows
//! on every backend.

use crate::prelude::*;
use toasty::{
    Db,
    stmt::{Expr, IntoExpr, Path},
};

#[derive(Debug, toasty::Model)]
struct Item {
    #[key]
    #[auto]
    id: uuid::Uuid,

    #[column(type = int(3))]
    n: i64,
}

async fn setup(test: &mut Test) -> Db {
    let mut db = test.setup_db(models!(Item)).await;
    for n in 0..3 {
        Item::create().n(n).exec(&mut db).await.unwrap();
    }
    db
}

async fn count(db: &mut Db, filter: Expr<bool>) -> Result<usize> {
    Ok(Item::filter(filter).exec(db).await?.len())
}

#[driver_test]
pub async fn in_list_with_values_out_of_column_range(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;
    let n = || Item::fields().n();

    let read = Item::filter(n().in_list([1, i64::MAX, i64::MIN]))
        .exec(&mut db)
        .await?;
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].n, 1);

    assert_eq!(count(&mut db, n().in_list([i64::MAX, i64::MIN])).await?, 0);
    Ok(())
}

#[derive(Debug, toasty::Model)]
struct Reading {
    #[key]
    #[auto]
    id: uuid::Uuid,

    #[column(type = int(3))]
    required: i64,

    #[column(type = int(3))]
    optional: Option<i64>,
}

/// Whether a predicate holds for a present and for an absent value.
#[derive(Clone, Copy)]
struct Holds {
    present: bool,
    absent: bool,
}

const ALWAYS: Holds = Holds {
    present: true,
    absent: true,
};
const NEVER: Holds = Holds {
    present: false,
    absent: false,
};
const IF_PRESENT: Holds = Holds {
    present: true,
    absent: false,
};
const IF_ABSENT: Holds = Holds {
    present: false,
    absent: true,
};

fn out_of_range_cases<T>(n: Path<Reading, T>, above: T, below: T) -> Vec<(Expr<bool>, Holds)>
where
    T: IntoExpr<T> + Clone,
{
    let n = || n.clone();
    let above = || above.clone();
    let below = || below.clone();

    vec![
        (n().lt(above()), ALWAYS),
        (n().le(above()), ALWAYS),
        (n().ne(above()), ALWAYS),
        (n().eq(above()), NEVER),
        (n().gt(above()), NEVER),
        (n().ge(above()), NEVER),
        (n().lt(below()), IF_ABSENT),
        (n().le(below()), IF_ABSENT),
        (n().ne(below()), ALWAYS),
        (n().eq(below()), NEVER),
        (n().gt(below()), IF_PRESENT),
        (n().ge(below()), IF_PRESENT),
        (above().into_expr().gt(n()), ALWAYS),
        (below().into_expr().ge(n()), IF_ABSENT),
        (below().into_expr().lt(n()), IF_PRESENT),
        (n().in_list([above()]), NEVER),
        (n().in_list([above(), below()]), NEVER),
    ]
}

/// `None` differs from a value out of the column range and orders before it,
/// and a predicate and its negation partition the rows.
#[driver_test(requires(scan))]
pub async fn compare_option_column_with_value_out_of_range(test: &mut Test) -> Result<()> {
    let mut db = test.setup_db(models!(Reading)).await;
    Reading::create()
        .required(1)
        .optional(1)
        .exec(&mut db)
        .await?;
    Reading::create().required(1).exec(&mut db).await?;

    let cases = out_of_range_cases(Reading::fields().optional(), Some(i64::MAX), Some(i64::MIN));

    for (case, (filter, holds)) in cases.into_iter().enumerate() {
        for (filter, holds_for_present, holds_for_absent) in [
            (filter.clone(), holds.present, holds.absent),
            (filter.not(), !holds.present, !holds.absent),
        ] {
            let read = Reading::filter(filter).exec(&mut db).await?;
            let matched = |value| read.iter().any(|reading| reading.optional == value);
            assert_eq!(matched(Some(1)), holds_for_present, "case {case}: present");
            assert_eq!(matched(None), holds_for_absent, "case {case}: absent");
        }
    }
    Ok(())
}

#[driver_test(requires(scan))]
pub async fn compare_required_column_with_value_out_of_range(test: &mut Test) -> Result<()> {
    let mut db = test.setup_db(models!(Reading)).await;
    Reading::create().required(1).exec(&mut db).await?;

    let cases = out_of_range_cases(Reading::fields().required(), i64::MAX, i64::MIN);

    for (case, (filter, holds)) in cases.into_iter().enumerate() {
        let read = Reading::filter(filter.clone()).exec(&mut db).await?;
        assert_eq!(!read.is_empty(), holds.present, "case {case}");
        let read = Reading::filter(filter.not()).exec(&mut db).await?;
        assert_eq!(read.is_empty(), holds.present, "case {case} negated");
    }

    let wraps_to_one = i64::from(u32::MAX) + 2;
    let read = Reading::filter(Reading::fields().required().eq(wraps_to_one))
        .exec(&mut db)
        .await?;
    assert!(read.is_empty());
    Ok(())
}

#[driver_test(requires(scan))]
pub async fn between_with_bounds_out_of_column_range(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    for (low, high) in [
        (1, 2),
        (1, i64::MAX),
        (i64::MIN, 1),
        (i64::MIN, i64::MAX),
        (i64::MAX, i64::MAX),
        (i64::MIN, i64::MIN),
    ] {
        let filter = Item::fields().n().between(low, high);
        let within = (0..3).filter(|n| (low..=high).contains(n)).count();

        assert_eq!(count(&mut db, filter.clone()).await?, within);
        assert_eq!(count(&mut db, filter.not()).await?, 3 - within);
    }
    Ok(())
}

/// `None` orders before every bound, so it lies in no range between present
/// values.
#[driver_test(requires(scan))]
pub async fn between_never_matches_none_in_narrow_column(test: &mut Test) -> Result<()> {
    let mut db = test.setup_db(models!(Reading)).await;
    Reading::create()
        .required(1)
        .optional(1)
        .exec(&mut db)
        .await?;
    Reading::create().required(1).exec(&mut db).await?;

    for low in [1, i64::MIN] {
        for high in [1, i64::MAX] {
            let filter = Reading::fields().optional().between(Some(low), Some(high));
            let read = Reading::filter(filter).exec(&mut db).await?;
            assert_struct!(read, [{ optional: Some(1) }]);
        }
    }
    Ok(())
}

#[driver_test]
pub async fn between_on_narrow_sort_key(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[key(partition = group, local = n)]
    struct Entry {
        group: String,

        #[column(type = int(3))]
        n: i64,
    }

    let mut db = test.setup_db(models!(Entry)).await;
    for n in 0..4 {
        Entry::create().group("a").n(n).exec(&mut db).await?;
    }

    for (low, high, expected) in [(1, 2, 2), (1, i64::MAX, 3), (i64::MIN, 1, 2)] {
        let filter = Entry::fields()
            .group()
            .eq("a")
            .and(Entry::fields().n().between(low, high));
        assert_eq!(Entry::filter(filter).exec(&mut db).await?.len(), expected);
    }
    Ok(())
}

#[driver_test]
pub async fn compare_enum_with_variant_field_out_of_column_range(test: &mut Test) -> Result<()> {
    #[derive(Debug, PartialEq, toasty::Embed)]
    enum Info {
        #[column(variant = 1)]
        Count {
            #[column(type = int(3))]
            n: i64,
        },
        #[column(variant = 2)]
        Label { text: String },
    }

    #[derive(Debug, toasty::Model)]
    struct Tagged {
        #[key]
        #[auto]
        id: uuid::Uuid,

        info: Info,
    }

    let mut db = test.setup_db(models!(Tagged)).await;
    Tagged::create()
        .info(Info::Count { n: 1 })
        .exec(&mut db)
        .await?;
    Tagged::create()
        .info(Info::Label {
            text: "a".to_string(),
        })
        .exec(&mut db)
        .await?;

    let read = Tagged::filter(Tagged::fields().info().eq(Info::Count { n: i64::MAX }))
        .exec(&mut db)
        .await?;
    assert!(read.is_empty());
    Ok(())
}

#[driver_test(requires(scan))]
pub async fn order_enum_variant_field_against_column_range(test: &mut Test) -> Result<()> {
    #[derive(Debug, PartialEq, toasty::Embed)]
    enum Info {
        #[column(variant = 1)]
        Count {
            #[column(type = int(3))]
            n: i64,
        },
        #[column(variant = 2)]
        Label { text: String },
    }

    #[derive(Debug, toasty::Model)]
    struct Tagged {
        #[key]
        #[auto]
        id: uuid::Uuid,

        info: Info,
    }

    let mut db = test.setup_db(models!(Tagged)).await;
    for n in 0..3 {
        Tagged::create()
            .info(Info::Count { n })
            .exec(&mut db)
            .await?;
    }

    Tagged::create()
        .info(Info::Label {
            text: "a".to_string(),
        })
        .exec(&mut db)
        .await?;

    let info = || Tagged::fields().info().count();
    let read = Tagged::filter(info().matches(|c| c.n().gt(0)))
        .exec(&mut db)
        .await?;
    assert_eq!(read.len(), 2);

    for (filter, expected) in [
        (info().matches(|c| c.n().lt(i64::MAX)), 3),
        (info().matches(|c| c.n().gt(i64::MAX)), 0),
        (info().matches(|c| c.n().lt(i64::MIN)), 0),
        (info().matches(|c| c.n().gt(i64::MIN)), 3),
        (info().matches(|c| c.n().ne(i64::MIN)), 3),
        (info().matches(|c| c.n().between(1, 2)), 2),
        (info().matches(|c| c.n().between(1, i64::MAX)), 2),
    ] {
        let read = Tagged::filter(filter.clone()).exec(&mut db).await?;
        assert_eq!(read.len(), expected);
        let read = Tagged::filter(filter.not()).exec(&mut db).await?;
        assert_eq!(read.len(), 4 - expected);
    }
    Ok(())
}

#[driver_test]
pub async fn key_lookup_out_of_column_range(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Keyed {
        #[key]
        #[column(type = int(3))]
        id: i64,

        val: String,
    }

    let mut db = test.setup_db(models!(Keyed)).await;
    Keyed::create().id(1).val("a").exec(&mut db).await?;

    assert_eq!(Keyed::get_by_id(&mut db, 1).await?.val, "a");
    assert!(Keyed::get_by_id(&mut db, i64::MAX).await.is_err());
    assert!(
        Keyed::filter_by_id(i64::MAX)
            .exec(&mut db)
            .await?
            .is_empty()
    );

    Keyed::filter_by_id(i64::MAX)
        .update()
        .val("b")
        .exec(&mut db)
        .await?;
    Keyed::filter_by_id(i64::MAX).delete().exec(&mut db).await?;
    assert_eq!(Keyed::get_by_id(&mut db, 1).await?.val, "a");
    Ok(())
}

/// Writing a value the column cannot hold is an error, not a panic or a
/// silently wrapped value.
#[driver_test]
pub async fn write_value_out_of_column_range_is_error(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    assert_err!(Item::create().n(i64::MAX).exec(&mut db).await);

    let mut item = Item::create().n(1).exec(&mut db).await?;
    assert_err!(item.update().n(i64::MIN).exec(&mut db).await);
    assert_eq!(Item::get_by_id(&mut db, &item.id).await?.n, 1);
    Ok(())
}

#[driver_test(requires(sql))]
pub async fn update_query_out_of_column_range_is_error(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    assert_err!(
        Item::filter(Item::fields().n().eq(1))
            .update()
            .n(i64::MAX)
            .exec(&mut db)
            .await
    );
    assert_eq!(count(&mut db, Item::fields().n().eq(1)).await?, 1);
    Ok(())
}
