#![allow(dead_code)]

#[derive(Debug, toasty::Model)]
#[key(first_id, second_id)]
struct Pair {
    first_id: i64,
    second_id: i64,

    #[unique]
    email: String,
}

#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    id: i64,

    #[has_many]
    todos: toasty::Deferred<Vec<Todo>>,
}

#[derive(Debug, toasty::Model)]
#[key(partition = user_id, local = id)]
struct Todo {
    user_id: i64,
    id: i64,

    #[belongs_to(key = user_id, references = id)]
    user: toasty::Deferred<User>,
}

async fn query(db: &mut toasty::Db, user: &User) -> toasty::Result<()> {
    // Field sets that identify one record get `get_by_*`.
    Pair::get_by_first_id_and_second_id(db, 1, 2).await?;
    Pair::get_by_email(db, "a@example.com").await?;

    // Within a relation, the scope supplies `user_id`, so `id` is unique.
    user.todos().get_by_id(db, 1).await?;

    // Prefixes of a key keep their multi-row methods.
    Pair::filter_by_first_id(1).exec(db).await?;
    Pair::update_by_first_id(1).exec(db).await?;
    Pair::delete_by_first_id(db, 1).await?;

    Ok(())
}

fn main() {}
