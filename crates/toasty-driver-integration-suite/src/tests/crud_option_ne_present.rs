//! `ne` on an `Option` field follows Rust's rules: an absent value differs
//! from every present value, so `ne(x)` and `eq(x)` partition the rows.

use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::in_list_item), requires(scan))]
pub async fn filter_option_ne_present(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    toasty::create!(Item::[
        { name: "Alice", n: 1, bio: "Likes Rust" },
        { name: "Bob", n: 2 },
        { name: "Charlie", n: 3, bio: "Likes databases" },
    ])
    .exec(&mut db)
    .await?;

    let items = Item::filter(Item::fields().bio().ne("Likes Rust"))
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    let items = Item::filter(Item::fields().bio().eq("Likes Rust").not())
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    let items = Item::filter(
        Item::fields()
            .n()
            .gt(1)
            .and(Item::fields().bio().eq("Likes databases"))
            .not(),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(items, #({ name: "Alice" }, { name: "Bob" }));

    let items = toasty::query!(Item filter .bio != "Likes Rust")
        .exec(&mut db)
        .await?;
    assert_struct!(items, #({ name: "Bob" }, { name: "Charlie" }));

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn filter_option_eq_and_ne_option_field(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Pair {
        #[key]
        name: String,

        left: Option<String>,

        right: Option<String>,
    }

    let mut db = test.setup_db(models!(Pair)).await;
    toasty::create!(Pair::[
        { name: "none-none" },
        { name: "none-a", right: "a" },
        { name: "a-none", left: "a" },
        { name: "a-a", left: "a", right: "a" },
        { name: "a-b", left: "a", right: "b" },
    ])
    .exec(&mut db)
    .await?;

    let equal = || Pair::fields().left().eq(Pair::fields().right());
    let different = || Pair::fields().left().ne(Pair::fields().right());

    for filter in [equal(), different().not()] {
        let pairs = Pair::filter(filter).exec(&mut db).await?;
        assert_struct!(pairs, #({ name: "none-none" }, { name: "a-a" }));
    }

    for filter in [different(), equal().not()] {
        let pairs = Pair::filter(filter).exec(&mut db).await?;
        assert_struct!(pairs, #({ name: "none-a" }, { name: "a-none" }, { name: "a-b" }));
    }

    Ok(())
}

#[driver_test(scenario(crate::scenarios::has_many_nullable_fk), requires(scan))]
pub async fn filter_nullable_foreign_key_ne_present(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let user = User::create().exec(&mut db).await?;
    let other = User::create().exec(&mut db).await?;
    user.todos().create().title("owned").exec(&mut db).await?;
    other.todos().create().title("other").exec(&mut db).await?;
    Todo::create().title("orphan").exec(&mut db).await?;

    let todos = Todo::filter(Todo::fields().user_id().ne(user.id))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, #({ title: "other" }, { title: "orphan" }));

    let todos = Todo::filter(Todo::fields().user().ne(&user))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, #({ title: "other" }, { title: "orphan" }));

    Ok(())
}

#[driver_test(requires(scan))]
pub async fn filter_composite_optional_belongs_to_ne_present(test: &mut Test) -> Result<()> {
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

    let todos = Todo::filter(Todo::fields().user().ne(&user))
        .exec(&mut db)
        .await?;
    assert_struct!(todos, #({ title: "orphan" }, { title: "partial" }));

    Ok(())
}
