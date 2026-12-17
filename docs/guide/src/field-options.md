# Field Options

Field-level attributes control column names, explicit types, default values,
and update expressions.

## Custom column names

By default, a Rust field name maps directly to a column name. Use
`#[column("name")]` to override this:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    #[column("display_name")]
    name: String,
}
```

The field is still accessed as `user.name` in Rust, but the database column is
named `display_name`:

```sql
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    display_name TEXT NOT NULL
);
```

## Explicit column types

Toasty infers the column type from the Rust field type. Use
`#[column(type = ...)]` to specify an explicit database type instead:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    #[column(type = varchar(100))]
    name: String,
}
```

This creates a `VARCHAR(100)` column instead of `TEXT`. The database rejects
values that exceed the specified length.

You can combine a custom name with an explicit type:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    #[column("display_name", type = varchar(100))]
    name: String,
}
```

Supported type values:

| Type syntax | Database type |
|---|---|
| `boolean` | Boolean |
| `int(N)`, `i8`, `i16`, `i32`, `i64` | Integer of N bytes, 1 to 8 |
| `uint(N)`, `u8`, `u16`, `u32`, `u64` | Unsigned integer of N bytes, 1 to 8 |
| `text` | Text |
| `varchar(N)` | Variable-length string with max length |
| `json` | Native JSON on PostgreSQL and MySQL |
| `jsonb` | Native binary JSON on PostgreSQL |
| `numeric`, `numeric(P, S)` | Decimal with optional precision and scale |
| `binary(N)`, `blob` | Binary data |
| `timestamp(P)` | Timestamp with precision |
| `date` | Date |
| `time(P)` | Time with precision |
| `datetime(P)` | Date and time with precision |
| `cidr` | IP network prefix |
| `inet` | IP host address with a network prefix |
| `macaddr` | Six-byte MAC address |
| `macaddr8` | Eight-byte MAC address |

Not all databases support all column types. Toasty validates explicit column
types against the database's capabilities when you call `db.push_schema()`. If a
type is not supported, schema creation fails with an error. For example,
`varchar` is supported by PostgreSQL and MySQL but not by SQLite, Turso, or
DynamoDB — using `#[column(type = varchar(100))]` with SQLite produces an
error like
`"unsupported feature: VARCHAR type is not supported by this database"`. If the
requested size exceeds the database's maximum, Toasty reports that as well.

An integer column can be narrower than its field, such as
`#[column(type = int(3))]` on an `i64`. Writing a value the column cannot hold
returns an error. Filters accept any value of the field type and compare
numerically: `n < i64::MAX` matches every row, and `n == i64::MAX` matches
none. In a comparison with a value the column cannot hold, `None` orders before
that value: `n < i64::MAX` also matches `None`, and `n < i64::MIN` matches only
`None`.

A `belongs_to` foreign key must be stored the same way as the key it
references. If one field declares `#[column(type = ...)]`, declare the same
type on the other; otherwise schema creation fails.

## Default values

Use `#[default(expr)]` to set a default value applied when creating a record.
If you don't set the field on the create builder, Toasty evaluates the
expression and uses the result.

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
#[default(0)]
view_count: i64,
# }
```

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
#     #[default(0)]
#     view_count: i64,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
// view_count defaults to 0
let post = toasty::create!(Post { title: "Hello World" })
    .exec(&mut db)
    .await?;

assert_eq!(post.view_count, 0);

// Override the default by setting it explicitly
let post = toasty::create!(Post {
    title: "Popular Post",
    view_count: 100,
})
.exec(&mut db)
.await?;

assert_eq!(post.view_count, 100);
# Ok(())
# }
```

The expression inside `#[default(...)]` is any valid Rust expression. It runs at
insert time, not at compile time.

`#[default]` applies to a create builder and to the create branch of an
[upsert](./upserting-records.md). It does not change an existing record on the
update branch. A shared upsert mutation applies to this value when it creates a
record; for example, `#[default(10)]` with `subtract(3)` inserts seven.

## Update expressions

Use `#[update(expr)]` to set an expression that applies on both create and
update. Each time the record is created or updated, Toasty evaluates the
expression and sets the field — unless you explicitly override it.

An [upsert](./upserting-records.md) applies `#[update]` on both its create and
update branches.

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
#[update(jiff::Timestamp::now())]
updated_at: jiff::Timestamp,
# }
```

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
#     #[update(jiff::Timestamp::now())]
#     updated_at: jiff::Timestamp,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
// updated_at is set automatically on create
let mut post = toasty::create!(Post { title: "Hello World" })
    .exec(&mut db)
    .await?;

// updated_at is refreshed automatically on update
post.update()
    .title("Updated Title")
    .exec(&mut db)
    .await?;
# Ok(())
# }
```

You can override the automatic value by setting the field explicitly:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
#     #[update(jiff::Timestamp::now())]
#     updated_at: jiff::Timestamp,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
# let mut post = toasty::create!(Post { title: "Hello World" })
#     .exec(&mut db)
#     .await?;
let explicit_ts = jiff::Timestamp::from_second(946684800).unwrap();
post.update()
    .title("Backdated")
    .updated_at(explicit_ts)
    .exec(&mut db)
    .await?;

assert_eq!(post.updated_at, explicit_ts);
# Ok(())
# }
```

### Combining `#[default]` and `#[update]`

You can use both attributes on the same field. `#[default]` applies on create,
and `#[update]` applies on update. An upsert selects the corresponding value for
each branch:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
// On create: "draft". On update: "edited".
#[default("draft".to_string())]
#[update("edited".to_string())]
status: String,
# }
```

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Post {
#     #[key]
#     #[auto]
#     id: u64,
#     title: String,
#     #[default("draft".to_string())]
#     #[update("edited".to_string())]
#     status: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
let mut post = toasty::create!(Post { title: "Hello" })
    .exec(&mut db)
    .await?;

assert_eq!(post.status, "draft");

post.update().title("Updated").exec(&mut db).await?;

assert_eq!(post.status, "edited");
# Ok(())
# }
```

## Timestamps with `#[auto]`

For timestamp fields named `created_at` or `updated_at`, `#[auto]` provides a
shorthand:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct Post {
    #[key]
    #[auto]
    id: u64,

    title: String,

    #[auto]
    created_at: jiff::Timestamp,

    #[auto]
    updated_at: jiff::Timestamp,
}
```

When `#[auto]` appears without arguments on a non-key field, Toasty uses a
heuristic based on the field name and type to determine the behavior:

| Field name | Field type | `#[auto]` expands to |
|---|---|---|
| `created_at` | `jiff::Timestamp` | `#[default(jiff::Timestamp::now())]` — set once on create |
| `updated_at` | `jiff::Timestamp` | `#[update(jiff::Timestamp::now())]` — refreshed on every create and update |

On key fields, bare `#[auto]` defers to the type's default auto-generation
strategy (e.g., auto-increment for integers, UUID v7 for `uuid::Uuid`). See
[Keys and Auto-Generation](./keys-and-auto-generation.md) for details.

This is the recommended way to add timestamps to your models. The `created_at`
field is set when the record is first inserted and never changes. The
`updated_at` field is refreshed each time the record is updated.

Timestamp fields require the `jiff` feature:

```toml
[dependencies]
toasty = { version = "{{toasty_version}}", features = ["sqlite", "jiff"] }
```

## Date and time fields

With the `jiff` feature enabled, you can use these types for date and time
fields:

| Rust type | Description |
|---|---|
| `jiff::Timestamp` | An instant in time (UTC) |
| `jiff::ZonedDateTime` | An instant in time together with its time zone |
| `jiff::civil::Date` | A date without time |
| `jiff::civil::Time` | A time of day without date |
| `jiff::civil::DateTime` | A date and time without timezone |
| `jiff::tz::TimeZone` | A time zone on its own, not a point in time |

You can control the storage precision with `#[column(type = ...)]`:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct Event {
    #[key]
    #[auto]
    id: u64,

    name: String,

    #[column(type = timestamp(3))]
    starts_at: jiff::Timestamp,

    #[column(type = time(0))]
    reminder_time: jiff::civil::Time,
}
```

## JSON-encoded fields

`toasty::Json<T>` and `serde_json::Value` fields require
`#[column(type = text)]`, `varchar(...)`, `json`, or `jsonb`. See [JSON
Encoding](./json-encoding.md) for feature setup, storage support, null
representations, setters, deferred loading, and query limitations.

## Attribute summary

| Attribute | Purpose | Applies on |
|---|---|---|
| `#[column("name")]` | Custom column name | — |
| `#[column(type = ...)]` | Explicit column type | — |
| `#[default(expr)]` | Default value | Create and the create branch of upsert |
| `#[update(expr)]` | Automatic value | Create, update, and both upsert branches |
| `#[auto]` on `created_at` | Shorthand for `#[default(jiff::Timestamp::now())]` | Create and the create branch of upsert |
| `#[auto]` on `updated_at` | Shorthand for `#[update(jiff::Timestamp::now())]` | Create, update, and both upsert branches |

See [Concurrency Control](./concurrency-control.md) for the `#[version]`
attribute.

> **Runnable example:** [`cms-article-fields`] covers field options — defaults, auto timestamps, `Json<T>`, a queryable `Vec<scalar>`, and deferred columns.

[`cms-article-fields`]: https://github.com/tokio-rs/toasty/tree/main/examples/cms-article-fields
