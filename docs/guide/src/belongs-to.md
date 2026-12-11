# BelongsTo

A `BelongsTo` relationship connects a child model to a parent model through a
foreign key. The child stores the parent's ID in one of its own fields.

## Defining a BelongsTo relationship

A BelongsTo relationship requires two things on the child model: a foreign key
field and a relation field. Wrap the relation in `Deferred<T>` for lazy loading,
or use `T` directly for eager loading. The `#[belongs_to]` attribute marks the
relation field.

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    name: String,

    #[has_many]
    posts: toasty::Deferred<Vec<Post>>,
}

#[derive(Debug, toasty::Model)]
struct Post {
    #[key]
    #[auto]
    id: u64,

    #[index]
    user_id: u64,

    #[belongs_to]
    user: toasty::Deferred<User>,

    title: String,
}
```

The `user_id` field is the foreign key — it stores the `id` of the associated
`User`.

## Inferring the foreign key

`#[belongs_to]` names two fields: `key`, the foreign key field on the child, and
`references`, the field on the parent it points at. Both are inferred when
omitted:

- `key` defaults to the relation field name plus `_id`. The `user` field above
  uses `user_id`.
- `references` defaults to `id`, the conventional primary key.

Both must name fields that exist; a missing one is a compile error.

Spell out either when the convention does not match. Name a foreign key field
that isn't `<field>_id`:

```rust,ignore
#[belongs_to(key = owner_id)]
owner: toasty::Deferred<User>,
```

Or a parent field that isn't named `id`, and both fields of a composite key
(composite keys are not inferred):

```rust,ignore
#[belongs_to(key = [user_id, user_revision], references = [id, revision])]
user: toasty::Deferred<User>,
```

The foreign key field should have `#[index]` so that Toasty can efficiently look
up posts by user. In the database, this creates:

```sql
CREATE TABLE posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    title TEXT NOT NULL
);
CREATE INDEX idx_posts_user_id ON posts (user_id);
```

The parent model (`User`) typically declares a `#[has_many]` field pointing back
at the child. See [HasMany](./has-many.md) for details.

A [many-to-many relationship](./many-to-many.md) uses a join model with two
`BelongsTo` fields, one for each endpoint. The endpoint models each declare a
`HasMany` to the join model and can add a derived `has_many(via = ...)` field for
direct traversal to the other endpoint.

Use a plain relation field when every loaded child should also load its parent:

```rust,ignore
#[belongs_to]
user: User,
```

This behaves like an implicit `.include(Post::fields().user())` on every query
that returns `Post`.

## Optional BelongsTo

If a child does not always have a parent, make the foreign key `Option<T>` and
wrap the relation type in `Option`:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
# }
#[derive(Debug, toasty::Model)]
struct Post {
    #[key]
    #[auto]
    id: u64,

    #[index]
    user_id: Option<u64>,

    #[belongs_to]
    user: toasty::Deferred<Option<User>>,

    title: String,
}
```

The `user_id` column is now nullable. A post can exist without a user.

For eager loading, omit `Deferred` and keep the `Option`:

```rust,ignore
#[belongs_to]
user: Option<User>,
```

## Accessing the related record

Call the relation method on the child instance to get the parent. The method
name matches the relation field name.

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[has_many]
#     posts: toasty::Deferred<Vec<Post>>,
# }
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     #[index]
#     user_id: u64,
#     #[belongs_to(key = user_id, references = id)]
#     user: toasty::Deferred<User>,
#     title: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
# let post = toasty::create!(Post { title: "Hello", user_id: 1 }).exec(&mut db).await?;
// Load the associated user from the database
let user = post.user().exec(&mut db).await?;
println!("Author: {}", user.name);
# Ok(())
# }
```

For an optional BelongsTo, `.get()` returns `Option<User>`:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
# }
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     #[index]
#     user_id: Option<u64>,
#     #[belongs_to(key = user_id, references = id)]
#     user: toasty::Deferred<Option<User>>,
#     title: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
# let post = toasty::create!(Post { title: "Hello" }).exec(&mut db).await?;
match post.user().exec(&mut db).await? {
    Some(user) => println!("Author: {}", user.name),
    None => println!("No author"),
}
# Ok(())
# }
```

Each call to `.user().exec()` executes a database query. To avoid repeated
queries, use [preloading](./preloading-associations.md).

## Setting the relation on create

You can associate a child with a parent in two ways: by passing a reference to
the parent, or by setting the foreign key directly.

### By parent reference

Pass a reference to an existing parent record:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[has_many]
#     posts: toasty::Deferred<Vec<Post>>,
# }
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     #[index]
#     user_id: u64,
#     #[belongs_to(key = user_id, references = id)]
#     user: toasty::Deferred<User>,
#     title: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
let user = toasty::create!(User { name: "Alice" }).exec(&mut db).await?;

let post = toasty::create!(Post {
    title: "Hello World",
    user: &user,
})
.exec(&mut db)
.await?;

assert_eq!(post.user_id, user.id);
# Ok(())
# }
```

Toasty extracts the parent's primary key and sets the foreign key field
automatically.

### By foreign key value

Set the foreign key field directly:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[has_many]
#     posts: toasty::Deferred<Vec<Post>>,
# }
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     #[index]
#     user_id: u64,
#     #[belongs_to(key = user_id, references = id)]
#     user: toasty::Deferred<User>,
#     title: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
# let user = toasty::create!(User { name: "Alice" }).exec(&mut db).await?;
let post = toasty::create!(Post {
    title: "Hello World",
    user_id: user.id,
})
.exec(&mut db)
.await?;
# Ok(())
# }
```

This is useful when you have the parent's ID but not the full record.

## Customizing the pair name

By default, Toasty matches a `#[has_many]` field on the parent to the
`#[belongs_to]` field on the child that references the parent model, whatever
that field is named. If the child has more than one `#[belongs_to]` field
referencing the parent, use `#[has_many(pair = field_name)]` on the parent to
pick one. You can also name the pair explicitly when there is only one:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    #[has_many(pair = owner)]
    todos: toasty::Deferred<Vec<Todo>>,
}

#[derive(Debug, toasty::Model)]
struct Todo {
    #[key]
    #[auto]
    id: u64,

    #[index]
    owner_id: u64,

    #[belongs_to]
    owner: toasty::Deferred<User>,

    title: String,
}
```

The `owner` field still infers its `owner_id` foreign key. Here `Todo` has a
single `#[belongs_to]` field referencing `User`, so `pair = owner` is optional;
it becomes required once `Todo` gains a second relation to `User`.

## What gets generated

For a `Post` model with `#[belongs_to] user: Deferred<User>`, Toasty generates:

| Method | Returns | Description |
|---|---|---|
| `post.user()` | Relation accessor | Returns an accessor for the associated user |
| `.exec(&mut db)` | `Result<User>` | Loads the associated user from the database |
| `toasty::create!(Post { user: &user })` | Create builder | Sets the foreign key from a parent reference |
| `toasty::create!(Post { user_id: id })` | Create builder | Sets the foreign key directly |
| `Post::fields().user()` | Field path | Used with `.include()` for preloading |

> **Runnable example:** [`forum-relationships`] loads and traverses relations — `has_one`, preloading with `.include()`, `via` relations, and association filters.

[`forum-relationships`]: https://github.com/tokio-rs/toasty/tree/main/examples/forum-relationships
