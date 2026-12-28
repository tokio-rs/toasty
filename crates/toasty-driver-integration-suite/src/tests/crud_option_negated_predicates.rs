//! A negated `between`, `starts_with` or `like` on an `Option` field matches
//! absent values: the predicate is `false` for `None`, so its negation is
//! `true`.

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_negated_predicates(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    let items = Item::filter(Item::fields().bio().starts_with("Likes R").not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    let items = Item::filter(Item::fields().bio().between("Likes R", "Likes S").not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(sql))]
pub async fn filter_option_not_like(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    let items = Item::filter(Item::fields().bio().like("%Rust").not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    Ok(())
}
