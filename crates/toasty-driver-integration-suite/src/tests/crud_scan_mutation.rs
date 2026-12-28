//! Updates and deletes whose filter no index covers, which key-value drivers
//! plan as a full-table scan for the primary keys of the matching rows.

use crate::prelude::*;

macro_rules! seed {
    ($db:expr) => {
        toasty::create!(Item::[
            { name: "a", n: 1, bio: "keep" },
            { name: "b", n: 2, bio: "drop" },
            { name: "c", n: 3 },
        ])
        .exec($db)
        .await?
    };
}

macro_rules! names_and_counters {
    ($db:expr) => {{
        let mut rows: Vec<(String, i64)> = Item::all()
            .exec($db)
            .await?
            .into_iter()
            .map(|item| (item.name, item.n))
            .collect();
        rows.sort();
        rows
    }};
}

fn rows(expected: &[(&str, i64)]) -> Vec<(String, i64)> {
    expected
        .iter()
        .map(|(name, n)| (name.to_string(), *n))
        .collect()
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn update_all_rows(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);

    Item::all().update().n(9).exec(&mut db).await?;

    assert_eq!(
        names_and_counters!(&mut db),
        rows(&[("a", 9), ("b", 9), ("c", 9)])
    );
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn delete_all_rows(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);

    Item::all().delete().exec(&mut db).await?;

    assert!(names_and_counters!(&mut db).is_empty());
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn update_by_unindexed_field(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);

    Item::filter(Item::fields().bio().eq("drop"))
        .update()
        .n(9)
        .exec(&mut db)
        .await?;

    assert_eq!(
        names_and_counters!(&mut db),
        rows(&[("a", 1), ("b", 9), ("c", 3)])
    );
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn delete_by_unindexed_field(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);

    Item::filter(Item::fields().bio().is_none())
        .delete()
        .exec(&mut db)
        .await?;

    assert_eq!(names_and_counters!(&mut db), rows(&[("a", 1), ("b", 2)]));
    Ok(())
}

#[driver_test(requires(scan))]
pub async fn update_and_delete_all_rows_with_composite_key(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Entry {
        #[key]
        one: String,

        #[key]
        two: String,

        n: i64,
    }

    let mut db = test.setup_db(models!(Entry)).await;

    toasty::create!(Entry::[
        { one: "x", two: "1", n: 0 },
        { one: "y", two: "2", n: 0 },
    ])
    .exec(&mut db)
    .await?;

    Entry::filter(Entry::fields().n().eq(0))
        .update()
        .n(5)
        .exec(&mut db)
        .await?;

    let counters: Vec<_> = Entry::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .map(|entry| entry.n)
        .collect();
    assert_eq!(counters, vec![5, 5]);

    Entry::all().delete().exec(&mut db).await?;
    assert!(Entry::all().exec(&mut db).await?.is_empty());
    Ok(())
}
