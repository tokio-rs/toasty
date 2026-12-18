//! An empty `IN ()` list matches no rows in every statement kind, alone or
//! combined with other predicates, without sending the database an empty
//! list.

use crate::prelude::*;

macro_rules! seed {
    ($db:expr) => {
        toasty::create!(Item::[
            { name: "a", n: 1 },
            { name: "b", n: 2 },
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

fn untouched() -> Vec<(String, i64)> {
    vec![("a".to_string(), 1), ("b".to_string(), 2)]
}

fn no_names() -> Vec<String> {
    vec![]
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn update_empty_in_list_changes_nothing(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);
    t.log().clear();

    Item::filter(Item::fields().name().in_list(no_names()))
        .update()
        .n(9)
        .exec(&mut db)
        .await?;

    assert!(
        t.log().is_empty(),
        "an empty IN () must not reach the driver"
    );
    assert_eq!(names_and_counters!(&mut db), untouched());
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn delete_empty_in_list_removes_nothing(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);
    t.log().clear();

    Item::filter(Item::fields().name().in_list(no_names()))
        .delete()
        .exec(&mut db)
        .await?;

    assert!(
        t.log().is_empty(),
        "an empty IN () must not reach the driver"
    );
    assert_eq!(names_and_counters!(&mut db), untouched());
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn key_update_and_empty_in_list_changes_nothing(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let items = seed!(&mut db);
    t.log().clear();

    Item::filter_by_id(items[0].id)
        .filter(Item::fields().name().in_list(no_names()))
        .update()
        .n(9)
        .exec(&mut db)
        .await?;

    assert!(
        t.log().is_empty(),
        "an empty IN () must not reach the driver"
    );
    assert_eq!(names_and_counters!(&mut db), untouched());
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn key_delete_and_empty_in_list_removes_nothing(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let items = seed!(&mut db);
    t.log().clear();

    Item::filter_by_id(items[0].id)
        .filter(Item::fields().name().in_list(no_names()))
        .delete()
        .exec(&mut db)
        .await?;

    assert!(
        t.log().is_empty(),
        "an empty IN () must not reach the driver"
    );
    assert_eq!(names_and_counters!(&mut db), untouched());
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item))]
pub async fn key_in_empty_list_matches_nothing(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);
    t.log().clear();

    let no_ids: Vec<uuid::Uuid> = vec![];
    let found = Item::filter(Item::fields().id().in_list(no_ids.clone()))
        .exec(&mut db)
        .await?;
    assert!(found.is_empty());

    Item::filter(Item::fields().id().in_list(no_ids.clone()))
        .update()
        .n(9)
        .exec(&mut db)
        .await?;
    Item::filter(Item::fields().id().in_list(no_ids))
        .delete()
        .exec(&mut db)
        .await?;

    assert!(
        t.log().is_empty(),
        "an empty IN () must not reach the driver"
    );
    assert_eq!(names_and_counters!(&mut db), untouched());
    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn empty_in_list_combined_in_query(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);

    let empty = || Item::fields().name().in_list(no_names());

    let and = Item::filter(Item::fields().name().eq("a").and(empty()))
        .exec(&mut db)
        .await?;
    assert!(and.is_empty());

    let or = Item::filter(Item::fields().name().eq("a").or(empty()))
        .exec(&mut db)
        .await?;
    assert_eq!(or.len(), 1);
    assert_eq!(or[0].name, "a");

    let not = Item::filter(empty().not()).exec(&mut db).await?;
    assert_eq!(not.len(), 2);

    if t.capability().sql() {
        let count = Item::filter(empty()).count().exec(&mut db).await?;
        assert_eq!(count, 0);
    }

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn empty_in_list_combined_in_mutation(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    seed!(&mut db);

    let empty = || Item::fields().name().in_list(no_names());

    Item::filter(Item::fields().name().eq("a").or(empty()))
        .update()
        .n(7)
        .exec(&mut db)
        .await?;
    assert_eq!(
        names_and_counters!(&mut db),
        vec![("a".to_string(), 7), ("b".to_string(), 2)]
    );

    Item::filter(Item::fields().name().eq("a").and(empty()))
        .delete()
        .exec(&mut db)
        .await?;
    assert_eq!(names_and_counters!(&mut db).len(), 2);

    if t.capability().sql() {
        Item::filter(empty().not())
            .update()
            .n(8)
            .exec(&mut db)
            .await?;
        assert_eq!(
            names_and_counters!(&mut db),
            vec![("a".to_string(), 8), ("b".to_string(), 8)]
        );

        Item::filter(empty().not()).delete().exec(&mut db).await?;
        assert!(names_and_counters!(&mut db).is_empty());
    }

    Ok(())
}
