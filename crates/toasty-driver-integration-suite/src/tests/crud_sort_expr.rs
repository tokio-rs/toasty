//! Ordering by expressions other than a plain column of the queried model:
//! a field reached through a relation, and an `IS NULL` test.

use crate::prelude::*;
use toasty::stmt::{OrderBy, OrderByExpr};
use toasty_core::{
    driver::Operation,
    stmt::{Direction, Expr, Statement},
};

#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: i64,

    name: String,

    #[has_many]
    posts: toasty::Deferred<Vec<Post>>,

    #[has_one]
    profile: toasty::Deferred<Option<Profile>>,
}

#[derive(Debug, toasty::Model)]
struct Profile {
    #[key]
    #[auto]
    id: i64,

    rank: i64,

    #[unique]
    user_id: Option<i64>,

    #[belongs_to(key = user_id, references = id)]
    user: toasty::Deferred<Option<User>>,
}

#[derive(Debug, toasty::Model)]
struct Post {
    #[key]
    #[auto]
    id: i64,

    title: String,

    published_at: Option<i64>,

    #[index]
    user_id: i64,

    #[belongs_to(key = user_id, references = id)]
    user: toasty::Deferred<User>,

    #[has_many]
    comments: toasty::Deferred<Vec<Comment>>,
}

#[derive(Debug, toasty::Model)]
struct Comment {
    #[key]
    #[auto]
    id: i64,

    body: String,

    #[index]
    post_id: Option<i64>,

    #[belongs_to(key = post_id, references = id)]
    post: toasty::Deferred<Option<Post>>,
}

/// Authors are created in an order that differs from their name order, and
/// their post titles do not follow the author names either.
async fn seed(db: &mut toasty::Db) -> Result<Vec<User>> {
    let mut users = vec![];
    for (author, rank, posts) in [
        ("bravo", 1, [("p1", Some(3)), ("p2", None)]),
        ("alpha", 3, [("p3", Some(2)), ("p4", None)]),
        ("charlie", 2, [("p5", Some(1)), ("p6", Some(4))]),
    ] {
        let user = User::create().name(author).exec(db).await?;
        Profile::create().rank(rank).user(&user).exec(db).await?;
        for (title, published_at) in posts {
            Post::create()
                .title(title)
                .published_at(published_at)
                .user(&user)
                .exec(db)
                .await?;
        }
        users.push(user);
    }
    Ok(users)
}

fn titles(posts: &[Post]) -> Vec<&str> {
    posts.iter().map(|post| post.title.as_str()).collect()
}

fn names(users: &[User]) -> Vec<&str> {
    users.iter().map(|user| user.name.as_str()).collect()
}

/// Order a child by a field of its `BelongsTo` parent.
#[driver_test(requires(sql))]
pub async fn order_by_belongs_to_field(t: &mut Test) -> Result<()> {
    let mut db = t.setup_db(models!(User, Profile, Post, Comment)).await;
    seed(&mut db).await?;

    t.log().clear();
    let posts: Vec<Post> = Post::all()
        .order_by(Post::fields().user().name().asc())
        .order_by(Post::fields().title().asc())
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p3", "p4", "p1", "p2", "p5", "p6"]);

    // One query; the key is a subquery on the parent's table, not `NULL`.
    let (op, _) = t.log().pop();
    assert_struct!(op, Operation::QuerySql({
        stmt: Statement::Query({
            order_by: Some({
                exprs: [{ expr: Expr::Stmt(_) }, { expr: Expr::Reference(_) }, ..],
            }),
        }),
    }));
    assert!(t.log().is_empty());

    let posts: Vec<Post> = Post::all()
        .order_by(Post::fields().user().name().desc())
        .order_by(Post::fields().title().asc())
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p5", "p6", "p1", "p2", "p3", "p4"]);

    // Combined with a filter, a limit, and an offset.
    let posts: Vec<Post> = Post::filter(Post::fields().published_at().is_some())
        .order_by(Post::fields().user().name().desc())
        .order_by(Post::fields().title().desc())
        .limit(2)
        .offset(1)
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p5", "p1"]);

    // Combined with an include of the same relation.
    let posts: Vec<Post> = Post::all()
        .include(Post::fields().user())
        .order_by(Post::fields().user().name().desc())
        .order_by(Post::fields().title().asc())
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p5", "p6", "p1", "p2", "p3", "p4"]);
    assert_eq!(posts[0].user.get().name, "charlie");

    // A predicate over the parent's field as a boolean key.
    let posts: Vec<Post> = Post::all()
        .order_by(OrderByExpr {
            expr: Post::fields().user().name().eq("charlie").into(),
            order: Some(Direction::Desc),
        })
        .order_by(Post::fields().title().asc())
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p5", "p6", "p1", "p2", "p3", "p4"]);

    Ok(())
}

/// Order through two `BelongsTo` hops; a row without a parent sorts like a
/// `NULL` value.
#[driver_test(requires(sql))]
pub async fn order_by_belongs_to_chain(t: &mut Test) -> Result<()> {
    let mut db = t.setup_db(models!(User, Profile, Post, Comment)).await;
    seed(&mut db).await?;

    for (title, body) in [("p1", "c1"), ("p3", "c2"), ("p5", "c3"), ("p2", "c4")] {
        let post = Post::filter(Post::fields().title().eq(title))
            .get(&mut db)
            .await?;
        Comment::create()
            .body(body)
            .post(&post)
            .exec(&mut db)
            .await?;
    }
    Comment::create().body("orphan").exec(&mut db).await?;

    let comments: Vec<Comment> = Comment::filter(Comment::fields().post_id().is_some())
        .order_by(Comment::fields().post().user().name().desc())
        .order_by(Comment::fields().body().asc())
        .exec(&mut db)
        .await?;
    let bodies: Vec<_> = comments.iter().map(|c| c.body.as_str()).collect();
    assert_eq!(bodies, ["c3", "c1", "c4", "c2"]);

    // The comment without a post orders where the database puts `NULL`.
    let comments: Vec<Comment> = Comment::all()
        .order_by(OrderByExpr {
            expr: Comment::fields().post_id().is_none().into(),
            order: Some(Direction::Asc),
        })
        .order_by(Comment::fields().post().title().desc())
        .exec(&mut db)
        .await?;
    let bodies: Vec<_> = comments.iter().map(|c| c.body.as_str()).collect();
    assert_eq!(bodies, ["c3", "c2", "c4", "c1", "orphan"]);

    Ok(())
}

/// Order a parent by a field of its `HasOne` child.
#[driver_test(requires(sql))]
pub async fn order_by_has_one_field(t: &mut Test) -> Result<()> {
    let mut db = t.setup_db(models!(User, Profile, Post, Comment)).await;
    seed(&mut db).await?;

    let users: Vec<User> = User::all()
        .order_by(User::fields().profile().rank().asc())
        .exec(&mut db)
        .await?;
    assert_eq!(names(&users), ["bravo", "charlie", "alpha"]);

    let users: Vec<User> = User::all()
        .order_by(User::fields().profile().rank().desc())
        .exec(&mut db)
        .await?;
    assert_eq!(names(&users), ["alpha", "charlie", "bravo"]);

    Ok(())
}

/// A `HasMany` relation has no single value to order by.
#[driver_test(requires(sql))]
pub async fn order_by_has_many_field_is_rejected(t: &mut Test) -> Result<()> {
    let mut db = t.setup_db(models!(User, Profile, Post, Comment)).await;
    seed(&mut db).await?;

    let err = User::all()
        .order_by(User::fields().posts().title().asc())
        .exec(&mut db)
        .await
        .unwrap_err();
    assert!(err.is_unsupported_feature(), "{err}");

    Ok(())
}

/// Order by whether an optional field is `NULL`: rows without a value first.
#[driver_test(requires(sql))]
pub async fn order_by_is_none(t: &mut Test) -> Result<()> {
    let mut db = t.setup_db(models!(User, Profile, Post, Comment)).await;
    seed(&mut db).await?;

    let posts: Vec<Post> = Post::all()
        .order_by(OrderByExpr {
            expr: Post::fields().published_at().is_none().into(),
            order: Some(Direction::Desc),
        })
        .order_by(Post::fields().published_at().asc())
        .order_by(Post::fields().title().asc())
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p2", "p4", "p5", "p3", "p1", "p6"]);

    // And last, through `is_some`.
    let posts: Vec<Post> = Post::all()
        .order_by(OrderBy {
            exprs: vec![
                OrderByExpr {
                    expr: Post::fields().published_at().is_some().into(),
                    order: Some(Direction::Desc),
                },
                Post::fields().published_at().asc(),
                Post::fields().title().asc(),
            ],
        })
        .exec(&mut db)
        .await?;
    assert_eq!(titles(&posts), ["p5", "p3", "p1", "p6", "p2", "p4"]);

    Ok(())
}

/// The same `IS NULL` key in the order of an included `HasMany`.
#[driver_test(requires(sql))]
pub async fn include_order_by_is_none(t: &mut Test) -> Result<()> {
    let mut db = t.setup_db(models!(User, Profile, Post, Comment)).await;
    seed(&mut db).await?;

    let users: Vec<User> = User::all()
        .order_by(User::fields().name().asc())
        .include(
            User::fields()
                .posts()
                .order_by(OrderByExpr {
                    expr: Post::fields().published_at().is_none().into(),
                    order: Some(Direction::Asc),
                })
                .order_by(Post::fields().published_at().asc()),
        )
        .exec(&mut db)
        .await?;

    let loaded: Vec<(&str, Vec<&str>)> = users
        .iter()
        .map(|user| (user.name.as_str(), titles(user.posts.get())))
        .collect();
    assert_eq!(
        loaded,
        [
            ("alpha", vec!["p3", "p4"]),
            ("bravo", vec!["p1", "p2"]),
            ("charlie", vec!["p5", "p6"]),
        ]
    );

    Ok(())
}
