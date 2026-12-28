//! `in_query` on an embedded struct compares its fields together, and an
//! absent optional field matches an absent one, as in Rust.

use crate::prelude::*;

#[driver_test(requires(sql))]
pub async fn filter_embed_in_query_with_absent_field(test: &mut Test) -> Result<()> {
    #[derive(Debug, Clone, PartialEq, toasty::Embed)]
    struct Address {
        city: String,

        zip: Option<String>,
    }

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        name: String,

        address: Address,
    }

    let mut db = test.setup_db(models!(Item)).await;
    toasty::create!(Item::[
        { name: "no-zip", address: Address { city: "x".into(), zip: None } },
        { name: "zip", address: Address { city: "x".into(), zip: Some("1".into()) } },
        { name: "other", address: Address { city: "y".into(), zip: Some("1".into()) } },
    ])
    .exec(&mut db)
    .await?;
    let address_of = |name: &'static str| {
        Item::filter(Item::fields().name().eq(name)).select(Item::fields().address())
    };

    let items = Item::filter(Item::fields().address().in_query(address_of("no-zip")))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "no-zip" }]);

    let items = Item::filter(
        Item::fields()
            .address()
            .in_query(address_of("no-zip"))
            .not(),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, #({ name: "zip" }, { name: "other" }));

    let items = Item::filter(Item::fields().address().in_query(address_of("zip")).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "no-zip" }, { name: "other" }));

    let items = Item::filter(
        Item::fields()
            .address()
            .in_query(address_of("no-zip").limit(1)),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, [{ name: "no-zip" }]);

    Ok(())
}
