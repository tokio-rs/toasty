//! Test batching association-scoped statements (create, query, update, delete)
//! through `toasty::batch()`.

use crate::prelude::*;

/// Batch two association-scoped creates on the same relation.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_two_scoped_creates_same_relation(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;

    let (t1, t2): (Todo, Todo) = toasty::batch((
        user.todos().create().title("first"),
        user.todos().create().title("second"),
    ))
    .exec(&mut db)
    .await?;

    assert_eq!(t1.title, "first");
    assert_eq!(t2.title, "second");
    assert_eq!(t1.user_id, user.id);
    assert_eq!(t2.user_id, user.id);

    let all: Vec<Todo> = user.todos().exec(&mut db).await?;
    assert_eq!(all.len(), 2);

    Ok(())
}

/// Batch two association-scoped queries on the same relation.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_two_scoped_queries_same_relation(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let u1 = User::create().name("u1").exec(&mut db).await?;
    let u2 = User::create().name("u2").exec(&mut db).await?;
    u1.todos().create().title("u1 todo").exec(&mut db).await?;
    u2.todos().create().title("u2 todo").exec(&mut db).await?;

    let (u1_todos, u2_todos): (Vec<Todo>, Vec<Todo>) = toasty::batch((u1.todos(), u2.todos()))
        .exec(&mut db)
        .await?;

    assert_struct!(u1_todos, [{ title: "u1 todo" }]);
    assert_struct!(u2_todos, [{ title: "u2 todo" }]);

    Ok(())
}

/// Batch association-scoped update and delete on the same relation.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_scoped_update_and_delete_same_relation(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;
    let todo_keep = user.todos().create().title("keep").exec(&mut db).await?;
    let todo_drop = user.todos().create().title("drop").exec(&mut db).await?;

    let ((), ()): ((), ()) = toasty::batch((
        user.todos()
            .filter_by_id(todo_keep.id)
            .update()
            .title("kept"),
        user.todos().filter_by_id(todo_drop.id).delete(),
    ))
    .exec(&mut db)
    .await?;

    let remaining: Vec<Todo> = user.todos().exec(&mut db).await?;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].title, "kept");

    Ok(())
}

/// Batch all four CRUD operations through association scope.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_scoped_all_four_crud(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;
    let existing = user
        .todos()
        .create()
        .title("existing")
        .exec(&mut db)
        .await?;
    let doomed = user.todos().create().title("doomed").exec(&mut db).await?;

    let (queried, created, (), ()): (Vec<Todo>, Todo, (), ()) = toasty::batch((
        user.todos(),
        user.todos().create().title("new"),
        user.todos()
            .filter_by_id(existing.id)
            .update()
            .title("updated"),
        user.todos().filter_by_id(doomed.id).delete(),
    ))
    .exec(&mut db)
    .await?;

    // Query ran before the update/delete in this batch, so sees original state
    assert_eq!(queried.len(), 2);
    assert_eq!(created.title, "new");

    // Verify final state
    let final_todos: Vec<Todo> = user.todos().exec(&mut db).await?;
    assert_eq!(final_todos.len(), 2); // "updated" + "new", "doomed" deleted

    let titles: Vec<&str> = final_todos.iter().map(|t| t.title.as_str()).collect();
    assert!(titles.contains(&"updated"));
    assert!(titles.contains(&"new"));

    Ok(())
}

/// Batch association-scoped statements mixed with root-level statements.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_scoped_with_root_statements(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;

    // Mix: root-level query + scoped create + root-level create
    let (users, todo, new_user): (Vec<User>, Todo, User) = toasty::batch((
        User::filter_by_name("Alice"),
        user.todos().create().title("from batch"),
        User::create().name("Bob"),
    ))
    .exec(&mut db)
    .await?;

    assert_struct!(users, [{ name: "Alice" }]);
    assert_eq!(todo.title, "from batch");
    assert_eq!(todo.user_id, user.id);
    assert_eq!(new_user.name, "Bob");

    Ok(())
}

/// Batch association statements across different relations of the same parent.
#[driver_test(requires(scan), scenario(crate::scenarios::user_two_children))]
pub async fn batch_scoped_across_relations(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;

    // Create across two different relations in one batch
    let (post, comment): (Post, Comment) = toasty::batch((
        user.posts().create().title("my post"),
        user.comments().create().text("my comment"),
    ))
    .exec(&mut db)
    .await?;

    assert_eq!(post.title, "my post");
    assert_eq!(post.user_id, user.id);
    assert_eq!(comment.text, "my comment");
    assert_eq!(comment.user_id, user.id);

    Ok(())
}

/// Batch queries across different relations of the same parent.
#[driver_test(requires(scan), scenario(crate::scenarios::user_two_children))]
pub async fn batch_query_across_relations(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;
    user.posts().create().title("t1").exec(&mut db).await?;
    user.posts().create().title("t2").exec(&mut db).await?;
    user.comments().create().text("p1").exec(&mut db).await?;

    let (posts, comments): (Vec<Post>, Vec<Comment>) =
        toasty::batch((user.posts(), user.comments()))
            .exec(&mut db)
            .await?;

    assert_eq!(posts.len(), 2);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "p1");

    Ok(())
}

/// Batch scoped operations from different parents.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_scoped_different_parents(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let alice = User::create().name("Alice").exec(&mut db).await?;
    let bob = User::create().name("Bob").exec(&mut db).await?;

    // Create todos for different users in one batch
    let (alice_todo, bob_todo): (Todo, Todo) = toasty::batch((
        alice.todos().create().title("alice task"),
        bob.todos().create().title("bob task"),
    ))
    .exec(&mut db)
    .await?;

    assert_eq!(alice_todo.user_id, alice.id);
    assert_eq!(bob_todo.user_id, bob.id);

    // Query both scopes in one batch
    let (alice_todos, bob_todos): (Vec<Todo>, Vec<Todo>) =
        toasty::batch((alice.todos(), bob.todos()))
            .exec(&mut db)
            .await?;

    assert_struct!(alice_todos, [{ title: "alice task" }]);
    assert_struct!(bob_todos, [{ title: "bob task" }]);

    Ok(())
}

/// Batch a scoped delete together with a root-level update.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_scoped_delete_with_root_update(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;
    let user = User::create().name("Alice").exec(&mut db).await?;
    let todo = user.todos().create().title("done").exec(&mut db).await?;

    let ((), ()): ((), ()) = toasty::batch((
        user.todos().filter_by_id(todo.id).delete(),
        User::filter_by_name("Alice").update().name("Alice2"),
    ))
    .exec(&mut db)
    .await?;

    // Todo deleted
    let remaining: Vec<Todo> = user.todos().exec(&mut db).await?;
    assert!(remaining.is_empty());

    // User updated
    let updated: Vec<User> = User::filter_by_name("Alice2").exec(&mut db).await?;
    assert_eq!(updated.len(), 1);

    Ok(())
}

/// Batch the `belongs_to` queries of several records in a `Vec`. Each query
/// produces one record instead of a list.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_vec_of_belongs_to(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let u1 = User::create().name("u1").exec(&mut db).await?;
    let u2 = User::create().name("u2").exec(&mut db).await?;
    let t1 = u1.todos().create().title("t1").exec(&mut db).await?;
    let t2 = u2.todos().create().title("t2").exec(&mut db).await?;

    let users: Vec<User> = toasty::batch(vec![t1.user(), t2.user(), t1.user()])
        .exec(&mut db)
        .await?;

    assert_struct!(users, [{ name: "u1" }, { name: "u2" }, { name: "u1" }]);

    Ok(())
}

/// Batch a `belongs_to` query with a `has_many` query and a nested batch.
#[driver_test(
    requires(scan),
    scenario(crate::scenarios::has_many_belongs_to::id_uuid)
)]
pub async fn batch_belongs_to_with_has_many(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let user = User::create().name("u1").exec(&mut db).await?;
    let todo = user.todos().create().title("t1").exec(&mut db).await?;

    let (owner, todos, nested): (User, Vec<Todo>, Vec<User>) =
        toasty::batch((todo.user(), user.todos(), [todo.user()]))
            .exec(&mut db)
            .await?;

    assert_eq!(owner.id, user.id);
    assert_struct!(todos, [{ title: "t1" }]);
    assert_struct!(nested, [{ name: "u1" }]);

    Ok(())
}

/// Batch optional `belongs_to` queries where one foreign key is `NULL`.
#[driver_test(requires(scan), scenario(crate::scenarios::has_many_nullable_fk))]
pub async fn batch_vec_of_optional_belongs_to(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let user = User::create().exec(&mut db).await?;
    let owned = Todo::create()
        .title("owned")
        .user(&user)
        .exec(&mut db)
        .await?;
    let orphan = Todo::create().title("orphan").exec(&mut db).await?;

    let users: Vec<Option<User>> = toasty::batch(vec![owned.user(), orphan.user()])
        .exec(&mut db)
        .await?;

    assert_eq!(users.len(), 2);
    assert_eq!(users[0].as_ref().map(|u| u.id), Some(user.id));
    assert!(users[1].is_none());

    Ok(())
}
