//! Tests for filtering models by conditions on associated (HasOne, BelongsTo) fields.

use crate::prelude::*;

/// Filter a parent by a HasOne field, with eq and a non-commutative op.
#[driver_test(requires(sql))]
pub async fn filter_by_has_one_field(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,

        #[has_one]
        profile: toasty::Deferred<Option<Profile>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Profile {
        #[key]
        #[auto]
        id: uuid::Uuid,

        score: i64,

        #[unique]
        user_id: Option<uuid::Uuid>,

        #[belongs_to(key = user_id, references = id)]
        user: toasty::Deferred<Option<User>>,
    }

    let mut db = t.setup_db(models!(User, Profile)).await;

    toasty::create!(User::[
        { name: "alice", profile: { score: 80 } },
        { name: "bob",   profile: { score: 30 } },
    ])
    .exec(&mut db)
    .await?;

    let users: Vec<User> = User::filter(User::fields().profile().score().eq(80))
        .exec(&mut db)
        .await?;
    assert_eq!(
        users.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(),
        ["alice"]
    );

    let users: Vec<User> = User::filter(User::fields().profile().score().gt(50))
        .exec(&mut db)
        .await?;
    assert_eq!(
        users.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(),
        ["alice"]
    );

    Ok(())
}

/// Filter a child by a BelongsTo field.
#[driver_test(
    requires(sql),
    scenario(crate::scenarios::has_one_optional_belongs_to::id_uuid)
)]
pub async fn filter_by_belongs_to_field(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    toasty::create!(User::[
        { name: "alice", profile: { bio: "alice's bio" } },
        { name: "bob",   profile: { bio: "bob's bio" } },
    ])
    .exec(&mut db)
    .await?;

    let profiles: Vec<Profile> = Profile::filter(Profile::fields().user().name().eq("alice"))
        .exec(&mut db)
        .await?;
    assert_eq!(
        profiles.iter().map(|p| p.bio.as_str()).collect::<Vec<_>>(),
        ["alice's bio"]
    );

    Ok(())
}

/// Ordering comparisons through a `belongs_to` path.
///
/// `Post.author.name > "m"` lowers to a predicate on `Author`, then
/// `lift_belongs_to_in_subquery` tries to rewrite that predicate as a
/// comparison on `Post.author_id`. Only `=` and `!=` against the foreign key
/// can move onto the parent row. An ordering comparison on any other column
/// stays inside `author_id IN (SELECT id FROM author WHERE name > ...)`.
/// Dropping the predicate matches every post.
#[driver_test(requires(sql))]
pub async fn filter_by_belongs_to_ordering(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Author {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,
    }

    #[derive(Debug, toasty::Model)]
    struct Post {
        #[key]
        #[auto]
        id: uuid::Uuid,

        title: String,

        #[index]
        author_id: uuid::Uuid,

        #[belongs_to]
        author: toasty::Deferred<Author>,
    }

    let mut db = t.setup_db(models!(Author, Post)).await;

    let ann = toasty::create!(Author { name: "ann" })
        .exec(&mut db)
        .await?;
    let mia = toasty::create!(Author { name: "mia" })
        .exec(&mut db)
        .await?;
    let zoe = toasty::create!(Author { name: "zoe" })
        .exec(&mut db)
        .await?;

    toasty::create!(Post::[
        { title: "ann-1", author: &ann },
        { title: "mia-1", author: &mia },
        { title: "mia-2", author: &mia },
        { title: "zoe-1", author: &zoe },
    ])
    .exec(&mut db)
    .await?;

    let posts = Post::filter(Post::fields().author().name().gt("m"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, #({ title: "mia-1" }, { title: "mia-2" }, { title: "zoe-1" }));

    let posts = Post::filter(Post::fields().author().name().gt("mia"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, #({ title: "zoe-1" }));

    let posts = Post::filter(Post::fields().author().name().ge("mia"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, #({ title: "mia-1" }, { title: "mia-2" }, { title: "zoe-1" }));

    let posts = Post::filter(Post::fields().author().name().lt("mia"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, #({ title: "ann-1" }));

    let posts = Post::filter(Post::fields().author().name().le("mia"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, #({ title: "ann-1" }, { title: "mia-1" }, { title: "mia-2" }));

    // A bound past every name matches nothing. An empty lifted filter would
    // return every post.
    let posts = Post::filter(Post::fields().author().name().gt("zoe"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, []);

    let posts = Post::filter(Post::fields().author().name().eq("mia"))
        .exec(&mut db)
        .await?;
    assert_struct!(posts, #({ title: "mia-1" }, { title: "mia-2" }));

    Ok(())
}

/// A `belongs_to` subquery filter is lifted onto the foreign key only when it
/// is an AND of `=`/`!=` comparisons. Any other node (`LIKE`, `NOT`, `OR`)
/// must keep the whole filter in the subquery rather than be skipped.
#[driver_test(requires(sql))]
pub async fn filter_by_belongs_to_unliftable_predicate(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Author {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,
    }

    #[derive(Debug, toasty::Model)]
    struct Post {
        #[key]
        #[auto]
        id: uuid::Uuid,

        title: String,

        #[index]
        author_id: uuid::Uuid,

        #[belongs_to]
        author: toasty::Deferred<Author>,
    }

    let mut db = t.setup_db(models!(Author, Post)).await;

    let ann = toasty::create!(Author { name: "ann" })
        .exec(&mut db)
        .await?;
    let mia = toasty::create!(Author { name: "mia" })
        .exec(&mut db)
        .await?;

    toasty::create!(Post::[
        { title: "ann-1", author: &ann },
        { title: "mia-1", author: &mia },
    ])
    .exec(&mut db)
    .await?;

    // `LIKE` next to a key equality: skipping the `LIKE` would return ann-1.
    let posts = Post::filter(
        Post::fields().author().in_query(Author::filter(
            Author::fields()
                .id()
                .eq(ann.id)
                .and(Author::fields().name().like("z%")),
        )),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(posts, []);

    // `NOT` around a key equality: lifting the inner `=` would return ann-1.
    let posts = Post::filter(
        Post::fields()
            .author()
            .in_query(Author::filter(Author::fields().id().eq(ann.id).not())),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(posts, #({ title: "mia-1" }));

    // `OR` of key equalities: must not be treated as an AND.
    let posts = Post::filter(
        Post::fields().author().in_query(Author::filter(
            Author::fields()
                .id()
                .eq(ann.id)
                .or(Author::fields().id().eq(mia.id)),
        )),
    )
    .exec(&mut db)
    .await?;
    assert_struct!(posts, #({ title: "ann-1" }, { title: "mia-1" }));

    Ok(())
}

/// Filters through a relation field with `.like()`, e.g. finding profiles
/// whose user's name starts with "al". `LIKE` lowers to `Expr::Like`, not
/// `Expr::BinaryOp`, so the rewrite that turns a relation-path comparison into
/// a foreign-key subquery has to handle it explicitly; without that the query
/// panics.
///
/// Covers both relation directions: `BelongsTo` (child filtered by parent)
/// and `Has` (parent filtered by child).
#[driver_test(
    requires(sql),
    scenario(crate::scenarios::has_one_optional_belongs_to::id_uuid)
)]
pub async fn filter_by_relation_field_like(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    toasty::create!(User::[
        { name: "alice", profile: { bio: "alice's bio" } },
        { name: "bob",   profile: { bio: "bob's bio" } },
    ])
    .exec(&mut db)
    .await?;

    // BelongsTo: filter children by a LIKE on the parent's field.
    let profiles: Vec<Profile> = Profile::filter(Profile::fields().user().name().like("al%"))
        .exec(&mut db)
        .await?;
    assert_eq!(
        profiles.iter().map(|p| p.bio.as_str()).collect::<Vec<_>>(),
        ["alice's bio"]
    );

    // Has: filter parents by a LIKE on the child's field.
    let users: Vec<User> = User::filter(User::fields().profile().bio().like("%'s bio"))
        .exec(&mut db)
        .await?;
    let mut names: Vec<_> = users.iter().map(|u| u.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["alice", "bob"]);

    Ok(())
}

/// Filter through three chained HasOne associations: `A.b.c.name == ...`.
#[driver_test(id(ID), requires(sql))]
pub async fn filter_by_nested_has_one_chain(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct A {
        #[key]
        #[auto]
        id: ID,

        label: String,

        #[has_one]
        b: toasty::Deferred<Option<B>>,
    }

    #[derive(Debug, toasty::Model)]
    struct B {
        #[key]
        #[auto]
        id: ID,

        #[unique]
        a_id: Option<ID>,

        #[belongs_to(key = a_id, references = id)]
        a: toasty::Deferred<Option<A>>,

        #[has_one]
        c: toasty::Deferred<Option<C>>,
    }

    #[derive(Debug, toasty::Model)]
    struct C {
        #[key]
        #[auto]
        id: ID,

        name: String,

        #[unique]
        b_id: Option<ID>,

        #[belongs_to(key = b_id, references = id)]
        b: toasty::Deferred<Option<B>>,
    }

    let mut db = t.setup_db(models!(A, B, C)).await;

    toasty::create!(A::[
        { label: "match",    b: { c: { name: "target" } } },
        { label: "no-match", b: { c: { name: "other" } } },
    ])
    .exec(&mut db)
    .await?;

    let results: Vec<A> = A::filter(A::fields().b().c().name().eq("target"))
        .exec(&mut db)
        .await?;
    assert_eq!(
        results.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(),
        ["match"]
    );

    Ok(())
}

/// Filter through `BelongsTo → HasMany` with `.any()` — the queried model's
/// parent owns a collection, and the filter is a quantifier over that
/// collection (here, "sibling" todos sharing the same category).
///
/// Path `todo.category.todos.any(title == "salad")` lowers to an
/// `Expr::InSubquery` whose LHS is an `Expr::Project` through the
/// `BelongsTo`. Single-hop `parent.children.any(...)` already lifts (see
/// `relation_has_many_filter::filter_parent_by_child_field`); previously the
/// `BelongsTo`-then-`HasMany` chain hit a `todo!()` in
/// `LiftInSubquery::lift_in_subquery`.
#[driver_test(requires(sql), scenario(crate::scenarios::has_many_multi_relation))]
pub async fn filter_by_belongs_to_has_many_any(test: &mut Test) -> Result<()> {
    let mut db = setup(test).await;

    let food = toasty::create!(Category { name: "food" })
        .exec(&mut db)
        .await?;
    let drink = toasty::create!(Category { name: "drink" })
        .exec(&mut db)
        .await?;
    let user = toasty::create!(User { name: "Anchovy" })
        .exec(&mut db)
        .await?;

    toasty::create!(Todo::[
        { title: "salad", user: &user, category: &food  },
        { title: "sushi", user: &user, category: &food  },
        { title: "tea",   user: &user, category: &drink },
    ])
    .exec(&mut db)
    .await?;

    // Todos whose category has at least one todo titled "salad" — i.e.,
    // every todo in the "food" category.
    let todos: Vec<Todo> = Todo::filter(
        Todo::fields()
            .category()
            .todos()
            .any(Todo::fields().title().eq("salad")),
    )
    .exec(&mut db)
    .await?;

    assert_eq_unordered!(todos.iter().map(|t| &t.title[..]), ["salad", "sushi"]);

    Ok(())
}
