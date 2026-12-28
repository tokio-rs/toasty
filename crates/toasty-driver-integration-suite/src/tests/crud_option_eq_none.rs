//! Comparing an `Option` field with `None` follows Rust's rules: `eq(None)`
//! matches absent values like `is_none()`, `ne(None)` matches present
//! values like `is_some()`, and `None` orders before every present value.

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_eq_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    let items = Item::filter(Item::fields().bio().eq(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(Item::fields().bio().ne(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Charlie" }));

    let items = Item::filter(Item::fields().bio().eq(None::<String>).not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Charlie" }));

    let items = Item::filter(
        Item::fields()
            .bio()
            .eq(None::<String>)
            .and(Item::fields().n().gt(1)),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_eq_none_query_macro(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    let items = toasty::query!(Item filter .bio == #(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = toasty::query!(Item filter .bio != #(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Charlie" }));

    Ok(())
}

/// `None` orders before every present value, as in Rust.
#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_ordered_against_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
    ])
    .exec(&mut db)
    .await?;

    let items = Item::filter(Item::fields().bio().gt(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Alice" }]);

    let items = Item::filter(Item::fields().bio().le(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(Item::fields().bio().ge(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }));

    let items = Item::filter(Item::fields().bio().lt(None::<String>))
        .exec(&mut db)
        .await?;
    assert!(items.is_empty());

    let items = toasty::query!(Item filter .bio > #(None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Alice" }]);

    let items = Item::filter(Item::fields().bio().between(None::<String>, None::<String>))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    let items = Item::filter(
        Item::fields()
            .bio()
            .between(Some("A".to_string()), None::<String>),
    )
    .exec(&mut db)
    .await?;
    assert!(items.is_empty());

    Ok(())
}

#[driver_test(scenario(crate::scenarios::in_list_item), requires(sql))]
pub async fn update_and_delete_filtered_by_eq_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    Item::filter(Item::fields().bio().eq(None::<String>))
        .update()
        .n(20)
        .exec(&mut db)
        .await?;
    let items = Item::filter(Item::fields().n().eq(20))
        .exec(&mut db)
        .await?;
    assert_struct!(items, [{ name: "Bob" }]);

    Item::filter(Item::fields().bio().eq(None::<String>))
        .delete()
        .exec(&mut db)
        .await?;
    let items = Item::all().exec(&mut db).await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test]
pub async fn filter_option_eq_none_with_partition_key(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[key(partition = category, local = name)]
    struct Product {
        category: String,

        name: String,

        description: Option<String>,
    }

    let mut db = test.setup_db(models!(Product)).await;

    toasty::create!(Product::[
        { category: "Electronics", name: "Laptop", description: "A laptop" },
        { category: "Electronics", name: "Mouse" },
        { category: "Books", name: "Cooking 101" },
    ])
    .exec(&mut db)
    .await?;

    let products = Product::filter(
        Product::fields()
            .category()
            .eq("Electronics")
            .and(Product::fields().description().eq(None::<String>)),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(products, [{ name: "Mouse" }]);

    let products = Product::filter(
        Product::fields()
            .category()
            .eq("Electronics")
            .and(Product::fields().description().ne(None::<String>)),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(products, [{ name: "Laptop" }]);

    Ok(())
}

#[driver_test(scenario(crate::scenarios::has_many_nullable_fk), requires(scan))]
pub async fn filter_nullable_foreign_key_eq_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let user = User::create().exec(&mut db).await?;
    user.todos().create().title("owned").exec(&mut db).await?;
    Todo::create().title("orphan").exec(&mut db).await?;

    let todos = Todo::filter(Todo::fields().user_id().eq(None::<uuid::Uuid>))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "orphan" }]);

    let todos = Todo::filter_by_user_id(None::<uuid::Uuid>)
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "orphan" }]);

    let todos = Todo::filter(Todo::fields().user_id().ne(None::<uuid::Uuid>))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "owned" }]);

    let todos = Todo::filter(Todo::fields().user().eq(None::<User>))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "orphan" }]);

    let todos = Todo::filter(Todo::fields().user().ne(None::<User>))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "owned" }]);

    Ok(())
}

#[driver_test(scenario(crate::scenarios::document_optional_metadata), requires(scan))]
pub async fn filter_optional_embed_eq_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    toasty::create!(Document {
        id: "with",
        metadata: Some(Metadata {
            author: "alice".to_string(),
            note: "hi".to_string(),
        }),
    })
    .exec(&mut db)
    .await?;
    toasty::create!(Document {
        id: "without",
        metadata: None,
    })
    .exec(&mut db)
    .await?;

    let documents = Document::filter(Document::fields().metadata().eq(None::<Metadata>))
        .exec(&mut db)
        .await?;
    assert_struct!(documents, [{ id: "without" }]);

    let documents = Document::filter(Document::fields().metadata().ne(None::<Metadata>))
        .exec(&mut db)
        .await?;
    assert_struct!(documents, [{ id: "with" }]);

    Ok(())
}

#[driver_test(requires(scan))]
pub async fn filter_composite_optional_belongs_to_eq_none(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[key(id, revision)]
    struct User {
        id: i64,

        revision: i64,

        #[has_many]
        todos: toasty::Deferred<Vec<Todo>>,
    }

    #[derive(Debug, toasty::Model)]
    #[index(user_id, user_revision)]
    struct Todo {
        #[key]
        #[auto]
        id: uuid::Uuid,

        user_id: Option<i64>,

        user_revision: Option<i64>,

        #[belongs_to(key = [user_id, user_revision], references = [id, revision])]
        user: toasty::Deferred<Option<User>>,

        title: String,
    }

    let mut db = test.setup_db(models!(User, Todo)).await;

    let user = User::create().id(1).revision(1).exec(&mut db).await?;
    user.todos().create().title("owned").exec(&mut db).await?;
    Todo::create().title("orphan").exec(&mut db).await?;
    Todo::create()
        .user_id(1)
        .title("partial")
        .exec(&mut db)
        .await?;

    let todos = Todo::filter(Todo::fields().user().eq(None::<User>))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, #({ title: "orphan" }, { title: "partial" }));

    let todos = Todo::filter(Todo::fields().user().ne(None::<User>))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, [{ title: "owned" }]);

    Ok(())
}

#[driver_test(requires(scan))]
pub async fn filter_embedded_optional_belongs_to_eq_none(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Person {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,
    }

    #[derive(Debug, toasty::Embed)]
    struct Attribution {
        author_id: Option<uuid::Uuid>,

        #[belongs_to(key = author_id)]
        author: Option<Person>,

        label: String,
    }

    #[derive(Debug, toasty::Model)]
    struct Article {
        #[key]
        #[auto]
        id: uuid::Uuid,

        attribution: Attribution,
    }

    let mut db = test.setup_db(models!(Article, Person)).await;

    let alice = toasty::create!(Person { name: "Alice" })
        .exec(&mut db)
        .await?;
    toasty::create!(Article::[
        { attribution: Attribution { author_id: Some(alice.id), author: Some(alice), label: "credited".into() } },
        { attribution: Attribution { author_id: None, author: None, label: "anonymous".into() } },
    ])
    .exec(&mut db)
    .await?;

    let articles = Article::filter(Article::fields().attribution().author().eq(None::<Person>))
        .exec(&mut db)
        .await?;
    assert_struct!(articles, [{ attribution: { label: "anonymous" } }]);

    let articles = Article::filter(Article::fields().attribution().author().ne(None::<Person>))
        .exec(&mut db)
        .await?;
    assert_struct!(articles, [{ attribution: { label: "credited" } }]);

    Ok(())
}
