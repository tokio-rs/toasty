//! An `in_list` on an `Option` field whose candidates include `None` also
//! matches absent values, like `eq(None)`.

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_in_list_with_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    let choices = [None, Some("Likes Rust".to_string())];

    let items = Item::filter(Item::fields().bio().in_list(choices.clone()))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }));

    let items = Item::filter(Item::fields().bio().in_list(choices).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Charlie" }]);

    let items = Item::filter(Item::fields().bio().in_list([None::<String>]))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = toasty::query!(Item filter .bio IN [#(None::<String>), #(Some("Likes databases".to_string()))])
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(sql))]
pub async fn delete_filtered_by_in_list_with_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    Item::filter(
        Item::fields()
            .bio()
            .in_list([None, Some("Likes Rust".to_string())]),
    )
    .delete()
    .exec(&mut db)
    .await?;
    let items = Item::all().exec(&mut db).await?;
    assert_struct!(items, [{ name: "Charlie" }]);

    Ok(())
}
