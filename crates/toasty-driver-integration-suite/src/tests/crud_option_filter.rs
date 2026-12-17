//! Test filtering models by Option fields using is_some() and is_none().

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_is_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    // Create items with and without bio
    Item::create()
        .name("Alice")
        .n(0)
        .bio("Likes Rust")
        .exec(&mut db)
        .await?;

    Item::create().name("Bob").n(0).exec(&mut db).await?;

    Item::create()
        .name("Charlie")
        .n(0)
        .bio("Likes databases")
        .exec(&mut db)
        .await?;

    // Filter for items with no bio (IS NULL)
    let items = Item::filter(Item::fields().bio().is_none())
        .exec(&mut db)
        .await?;

    assert_eq!(1, items.len());
    assert_eq!("Bob", items[0].name);

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_is_some(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    // Create items with and without bio
    Item::create()
        .name("Alice")
        .n(0)
        .bio("Likes Rust")
        .exec(&mut db)
        .await?;

    Item::create().name("Bob").n(0).exec(&mut db).await?;

    Item::create()
        .name("Charlie")
        .n(0)
        .bio("Likes databases")
        .exec(&mut db)
        .await?;

    // Filter for items with a bio (IS NOT NULL)
    let items = Item::filter(Item::fields().bio().is_some())
        .exec(&mut db)
        .await?;

    assert_eq!(2, items.len());
    let mut names: Vec<_> = items.iter().map(|u| u.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Alice", "Charlie"]);

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_combined_with_other_filters(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    Item::create()
        .name("Alice")
        .bio("Likes Rust")
        .n(25)
        .exec(&mut db)
        .await?;

    Item::create().name("Bob").n(30).exec(&mut db).await?;

    Item::create()
        .name("Charlie")
        .bio("Likes databases")
        .n(35)
        .exec(&mut db)
        .await?;

    Item::create().name("Diana").n(25).exec(&mut db).await?;

    // Combine is_some with an equality filter: has bio AND n > 30
    let items = Item::filter(
        Item::fields()
            .bio()
            .is_some()
            .and(Item::fields().n().gt(30)),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(1, items.len());
    assert_eq!("Charlie", items[0].name);

    // Combine is_none with an equality filter: no bio AND n = 25
    let items = Item::filter(
        Item::fields()
            .bio()
            .is_none()
            .and(Item::fields().n().eq(25)),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(1, items.len());
    assert_eq!("Diana", items[0].name);

    Ok(())
}

#[driver_test(requires(scan))]
pub async fn filter_option_multiple_nullable_fields(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Article {
        #[key]
        #[auto]
        id: uuid::Uuid,

        title: String,

        subtitle: Option<String>,

        summary: Option<String>,
    }

    let mut db = test.setup_db(models!(Article)).await;

    // Both set
    Article::create()
        .title("A")
        .subtitle("sub-A")
        .summary("sum-A")
        .exec(&mut db)
        .await?;

    // Only subtitle set
    Article::create()
        .title("B")
        .subtitle("sub-B")
        .exec(&mut db)
        .await?;

    // Only summary set
    Article::create()
        .title("C")
        .summary("sum-C")
        .exec(&mut db)
        .await?;

    // Neither set
    Article::create().title("D").exec(&mut db).await?;

    // Filter: subtitle is_some AND summary is_none
    let articles = Article::filter(
        Article::fields()
            .subtitle()
            .is_some()
            .and(Article::fields().summary().is_none()),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(1, articles.len());
    assert_eq!("B", articles[0].title);

    // Filter: both are none
    let articles = Article::filter(
        Article::fields()
            .subtitle()
            .is_none()
            .and(Article::fields().summary().is_none()),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(1, articles.len());
    assert_eq!("D", articles[0].title);

    Ok(())
}

#[driver_test]
pub async fn filter_option_with_partition_key(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[key(partition = category, local = name)]
    struct Product {
        category: String,

        name: String,

        description: Option<String>,
    }

    let mut db = test.setup_db(models!(Product)).await;

    // Create products in the "Electronics" category
    Product::create()
        .category("Electronics")
        .name("Laptop")
        .description("A powerful laptop")
        .exec(&mut db)
        .await?;

    Product::create()
        .category("Electronics")
        .name("Mouse")
        .exec(&mut db)
        .await?;

    Product::create()
        .category("Electronics")
        .name("Keyboard")
        .description("Mechanical keyboard")
        .exec(&mut db)
        .await?;

    // Create products in the "Books" category
    Product::create()
        .category("Books")
        .name("Rust Programming")
        .description("Learn Rust")
        .exec(&mut db)
        .await?;

    Product::create()
        .category("Books")
        .name("Cooking 101")
        .exec(&mut db)
        .await?;

    // Filter by partition key AND description is_none
    let products = Product::filter(
        Product::fields()
            .category()
            .eq("Electronics")
            .and(Product::fields().description().is_none()),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(1, products.len());
    assert_eq!("Mouse", products[0].name);

    // Filter by partition key AND description is_some
    let products = Product::filter(
        Product::fields()
            .category()
            .eq("Electronics")
            .and(Product::fields().description().is_some()),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(2, products.len());
    let mut names: Vec<_> = products.iter().map(|p| p.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Keyboard", "Laptop"]);

    // Filter by a different partition key AND description is_none
    let products = Product::filter(
        Product::fields()
            .category()
            .eq("Books")
            .and(Product::fields().description().is_none()),
    )
    .exec(&mut db)
    .await?;

    assert_eq!(1, products.len());
    assert_eq!("Cooking 101", products[0].name);

    Ok(())
}

/// Regression test for <https://github.com/tokio-rs/toasty/issues/581>
///
/// `is_none()` on an `Option<ID>` field panics because the lowering phase
/// does not strip the `ExprCast` wrapper from the column expression inside
/// `IsNull`. The cast leaks into the SQL serializer which does not handle it.
#[driver_test(requires(scan))]
pub async fn filter_option_id_is_none(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Player {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,

        user_id: Option<uuid::Uuid>,
    }

    let mut db = test.setup_db(models!(Player)).await;

    toasty::create!(Player::[{ name: "Alice" }, { name: "Bob" }])
        .exec(&mut db)
        .await?;

    // This panics with: "not yet implemented: expr=ExprCast { ... }"
    let players = Player::filter(Player::fields().user_id().is_none())
        .exec(&mut db)
        .await?;

    assert_eq!(2, players.len());

    let players = Player::filter(Player::fields().user_id().is_some())
        .exec(&mut db)
        .await?;

    assert_eq!(0, players.len());

    Ok(())
}

/// An index never holds a key for an absent value (DynamoDB indexes skip
/// items without the key attribute), so `is_none()` on an indexed field
/// must not be answered from the index.
#[driver_test(scenario(crate::scenarios::has_many_nullable_fk), requires(scan))]
pub async fn filter_indexed_option_is_none(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    let user = User::create().exec(&mut db).await?;
    user.todos().create().title("owned").exec(&mut db).await?;
    Todo::create().title("orphan").exec(&mut db).await?;

    let todos = Todo::filter(Todo::fields().user_id().is_none())
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "orphan" }]);

    Ok(())
}
