//! A negated `in_list` or `in_query` on an `Option` field is the complement
//! of the membership: an absent value is outside every candidate set that
//! holds no `None`, including an empty one.

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_not_in_list(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;
    let present = |bios: &[&str]| {
        bios.iter()
            .map(|bio| Some(bio.to_string()))
            .collect::<Vec<_>>()
    };

    let items = Item::filter(
        Item::fields()
            .bio()
            .in_list(present(&["Likes Rust", "Likes databases"]))
            .not(),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(Item::fields().bio().in_list(present(&["Likes Rust"])).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    let items = Item::filter(Item::fields().bio().in_list(present(&[])))
        .exec(&mut db)
        .await?;
    assert!(items.is_empty());

    let items = Item::filter(Item::fields().bio().in_list(present(&[])).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_not_in_query(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;
    let bios_of = |numbers: [i64; 2]| {
        Item::filter(Item::fields().n().in_list(numbers)).select(Item::fields().bio())
    };

    let items = Item::filter(Item::fields().bio().in_query(bios_of([1, 3])).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(Item::fields().bio().in_query(bios_of([8, 9])))
        .exec(&mut db)
        .await?;
    assert!(items.is_empty());

    let items = Item::filter(Item::fields().bio().in_query(bios_of([8, 9])).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }, { name: "Charlie" }));

    let items = Item::filter(
        Item::fields()
            .n()
            .eq(2)
            .and(Item::fields().bio().in_query(bios_of([1, 3])))
            .not(),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(sql))]
pub async fn filter_option_not_in_limited_query(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;
    let ordered_bios = || {
        Item::all()
            .order_by(Item::fields().n().asc())
            .select(Item::fields().bio())
    };

    let items = Item::filter(Item::fields().bio().in_query(ordered_bios().limit(1)).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    Ok(())
}
