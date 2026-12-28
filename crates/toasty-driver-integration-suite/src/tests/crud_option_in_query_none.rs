//! An `in_query` on an `Option` field whose subquery returns `None` also
//! matches absent values, like `in_list` with a `None` candidate.

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_in_query_with_none(t: &mut Test) -> Result<()> {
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

    let items = Item::filter(Item::fields().bio().in_query(bios_of([1, 2])))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }));

    let items = Item::filter(Item::fields().bio().in_query(bios_of([1, 2])).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Charlie" }]);

    let items = Item::filter(Item::fields().bio().in_query(bios_of([2, 2])))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(Item::fields().bio().in_query(bios_of([1, 3])))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(sql))]
pub async fn filter_option_in_limited_query_with_none(t: &mut Test) -> Result<()> {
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

    let items = Item::filter(Item::fields().bio().in_query(ordered_bios().limit(1)))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Alice" }]);

    let items = Item::filter(
        Item::fields()
            .bio()
            .in_query(ordered_bios().limit(1).offset(1)),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(Item::fields().bio().in_query(ordered_bios().limit(2)).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Charlie" }]);

    Ok(())
}
