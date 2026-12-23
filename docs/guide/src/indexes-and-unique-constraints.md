# Indexes and Unique Constraints

Toasty supports two field-level attributes for indexing: `#[unique]` and
`#[index]`. Both create database indexes, but they differ in what gets
generated.

## Unique fields

Add `#[unique]` to a field to create a unique index. Toasty enforces uniqueness
on all supported databases. SQL databases (SQLite/Turso, PostgreSQL, MySQL) use a
native unique index. DynamoDB uses a separate index table keyed on the unique
attribute; inserts and updates write to both tables in a single
`TransactWriteItems` call with an `attribute_not_exists` condition that rejects
duplicates.

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    name: String,

    #[unique]
    email: String,
}
```

This generates a unique index on the `email` column:

```sql
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    email TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_users_email ON users (email);
```

Attempting to insert a duplicate value returns an error:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[unique]
#     email: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
toasty::create!(User {
    name: "Alice",
    email: "alice@example.com",
})
.exec(&mut db)
.await?;

// This fails — email must be unique
let result = toasty::create!(User {
    name: "Bob",
    email: "alice@example.com",
})
.exec(&mut db)
.await;

assert!(result.is_err());
# Ok(())
# }
```

### Generated methods for unique fields

Because a unique field identifies at most one record, Toasty generates a
`get_by_*` method that returns a single record:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[unique]
#     email: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
// Get a single user by email (errors if not found)
let user = User::get_by_email(&mut db, "alice@example.com").await?;
# Ok(())
# }
```

Toasty also generates `filter_by_*`, `update_by_*`, `upsert_by_*`, and
`delete_by_*` methods:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[unique]
#     email: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
// Filter — returns a query builder
let user = User::filter_by_email("alice@example.com")
    .get(&mut db)
    .await?;

// Update by email
User::update_by_email("alice@example.com")
    .name("Alice Smith")
    .exec(&mut db)
    .await?;

// Create by email, or update the matching user
let user = User::upsert_by_email("alice@example.com")
    .name("Alice Smith")
    .exec(&mut db)
    .await?;

// Delete by email
User::delete_by_email(&mut db, "alice@example.com").await?;
# Ok(())
# }
```

### Unique collection values

PostgreSQL also supports `#[unique]` on a `Vec<scalar>` field. The constraint
applies to the complete ordered array value, so order and repeated elements are
significant:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct Article {
    #[key]
    #[auto]
    id: uuid::Uuid,

    #[unique]
    tags: Vec<String>,
}
```

Two rows cannot both contain `["rust", "toasty"]`. A row containing
`["toasty", "rust"]` or `["rust", "rust"]` is a different value. Generated
methods accept arrays, slices, and vectors, just like other collection-field
builders:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct Article {
#     #[key]
#     #[auto]
#     id: uuid::Uuid,
#     #[unique]
#     tags: Vec<String>,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
let article = Article::get_by_tags(&mut db, ["rust", "toasty"]).await?;
# Ok(())
# }
```

Other built-in backends reject this model during schema construction because
they do not provide the same native whole-collection uniqueness semantics.
Keep unique arrays small: PostgreSQL B-tree index entries have practical size
limits, so a large collection is a poor identifying value.

## Indexed fields

Add `#[index]` to a field to tell Toasty that this field is a query target. On
SQL databases, Toasty creates a database index on the column, which lets the
database find matching rows without scanning the entire table. On DynamoDB, the
attribute maps to a secondary index.

Unlike `#[unique]`, `#[index]` does not enforce uniqueness — multiple records
can share the same value.

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    name: String,

    #[index]
    country: String,
}
```

This generates a non-unique index:

```sql
CREATE INDEX idx_users_country ON users (country);
```

### Generated methods for indexed fields

Because an indexed field may match multiple records, the generated methods work
with collections rather than single records:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[index]
#     country: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
// filter_by_country returns a query builder (may match many records)
let users = User::filter_by_country("US")
    .exec(&mut db)
    .await?;

// Update all records matching the index
User::update_by_country("US")
    .country("United States")
    .exec(&mut db)
    .await?;

// Delete all records matching the index
User::delete_by_country(&mut db, "US").await?;
# Ok(())
# }
```

Toasty does not generate a `get_by_*` method for a non-unique index, because
more than one record may match. To fetch a single record from a non-unique
index, call `.first()` on the filter query yourself. It applies `LIMIT 1` and
returns `None` when nothing matches; when several records match, which one you
get is up to the database:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# struct User {
#     #[key]
#     #[auto]
#     id: u64,
#     name: String,
#     #[index]
#     country: String,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
let user = User::filter_by_country("US").first().exec(&mut db).await?;
# Ok(())
# }
```

## Multi-column indexes

Struct-level `#[index]` lets you define a composite index spanning multiple
fields. This is useful when you frequently query by a combination of fields
rather than a single one.

### Simple mode

List the fields in order — the first field is the leading key, and the remaining
fields extend it:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
#[index(game_title, top_score)]
struct GameScore {
    #[key]
    #[auto]
    id: u64,
    user_id: String,
    game_title: String,
    top_score: i64,
}
```

On SQL databases this creates a composite index with columns in the order
specified:

```sql
CREATE INDEX idx_game_scores_game_title_top_score
    ON game_scores (game_title, top_score);
```

On DynamoDB, the first field becomes the HASH key and the remaining fields
become RANGE keys of a Global Secondary Index (GSI).

Toasty generates a method for each valid prefix of the index fields:

| Method | Description |
|---|---|
| `GameScore::filter_by_game_title(game_title)` | All scores for a game |
| `GameScore::filter_by_game_title_and_top_score(game_title, top_score)` | Scores for a game with a specific score |

You can use these the same way as single-column index methods:

```rust
# use toasty::Model;
# #[derive(Debug, toasty::Model)]
# #[index(game_title, top_score)]
# struct GameScore {
#     #[key]
#     #[auto]
#     id: u64,
#     user_id: String,
#     game_title: String,
#     top_score: i64,
# }
# async fn __example(mut db: toasty::Db) -> toasty::Result<()> {
// All scores for "chess"
let scores: Vec<GameScore> = GameScore::filter_by_game_title("chess")
    .exec(&mut db)
    .await?;

// Scores for "chess" with a top score of exactly 1400
let scores: Vec<GameScore> = GameScore::filter_by_game_title_and_top_score("chess", 1400)
    .exec(&mut db)
    .await?;
# Ok(())
# }
```

For a three-column index, Toasty generates three prefix methods. Given
`#[index(country, city, zip_code)]`:

| Method | Columns matched |
|---|---|
| `filter_by_country(country)` | `country` |
| `filter_by_country_and_city(country, city)` | `country`, `city` |
| `filter_by_country_and_city_and_zip_code(country, city, zip_code)` | `country`, `city`, `zip_code` |

### Named mode

Use `partition = ...` and `local = ...` to explicitly assign fields to key
roles. This is required when you need multiple fields in the DynamoDB partition
key:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
#[index(partition = [tournament_id, region], local = [round])]
struct Match {
    #[key]
    #[auto]
    id: u64,
    tournament_id: String,
    region: String,
    round: String,
    player1_id: String,
    player2_id: String,
}
```

On DynamoDB, `partition` fields map to `KeyType::Hash` entries and `local`
fields map to `KeyType::Range` entries in the GSI KeySchema. This allows the
DynamoDB index to carry a composite identifier — here, a tournament is uniquely
identified by both `tournament_id` and `region`.

The generated methods require all partition fields:

| Method | Description |
|---|---|
| `Match::filter_by_tournament_id_and_region(tournament_id, region)` | All rounds for a tournament+region |
| `Match::filter_by_tournament_id_and_region_and_round(tournament_id, region, round)` | A specific round |

On SQL databases, the `partition`/`local` distinction is ignored — all fields
are placed in the composite index in the order they appear, producing
`CREATE INDEX ... ON matches (tournament_id, region, round)`.

### Custom index names

Toasty generates an index name from the table and field list (e.g.,
`idx_users_email`). Override it with `name = "..."` inside `#[index(...)]`
or `#[key(...)]`:

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
#[index(name = "scores_by_game", game_title, top_score)]
struct GameScore {
    #[key]
    #[auto]
    id: u64,
    user_id: String,
    game_title: String,
    top_score: i64,
}
```

This becomes `CREATE INDEX scores_by_game ON game_scores (...)` on SQL
drivers and is used as the GSI name on DynamoDB. The name must be
non-empty and may only appear once per attribute. Use a custom name
when a migration tool or external query references it by name.

Generated index names longer than the database's identifier limit (63
bytes on PostgreSQL, 64 characters on MySQL) are shortened and given a
hash suffix. A custom `#[index(name = "...")]` name is used as written:
MySQL rejects one past the limit, and PostgreSQL truncates it. Toasty
rejects two index or table names that become equal once truncated on
PostgreSQL with an `invalid_schema` error when the schema is built.

PostgreSQL and SQLite keep tables and indices in one namespace, so an
index name, custom or generated, must differ from every table name.
Toasty rejects a clash with an `invalid_schema` error. MySQL scopes index
names to their table, and DynamoDB scopes GSI names to their table, so
neither has this restriction.

### SQL vs DynamoDB behavior

| Behavior | SQL | DynamoDB |
|---|---|---|
| Index structure | `CREATE INDEX` with all columns in order | GSI with HASH and RANGE key entries |
| Partition / local distinction | Ignored — all columns form a flat composite index | `partition` = `KeyType::Hash`, `local` = `KeyType::Range` |
| Query matching | Database uses leftmost-prefix matching | All `partition` fields required; `local` fields optional left-to-right |
| Column limits | No artificial limits | Up to 4 partition and 4 local attributes per index |

> **Runnable example:** [`product-search`] builds filter expressions, sorts, cursor-paginates, and projects columns.


## Multi-column unique constraints

A struct-level `#[unique(...)]` defines a composite unique index. It takes the
same field list as `#[index(...)]` — simple mode, named `partition`/`local`
mode, and a `name = "..."` override — but the database enforces uniqueness
across the combination of columns.

```rust
# use toasty::Model;
#[derive(Debug, toasty::Model)]
#[unique(coa_id, combination_hash)]
struct AccountCombination {
    #[key]
    #[auto]
    id: u64,
    coa_id: i64,
    combination_hash: String,
}
```

On SQL databases this produces a unique index over both columns:

```sql
CREATE UNIQUE INDEX idx_account_combinations_coa_id_combination_hash
    ON account_combinations (coa_id, combination_hash);
```

The constraint applies to the combination, not either column alone — two rows
may share a `coa_id` or a `combination_hash`, but not both. Inserting a row that
duplicates an existing `(coa_id, combination_hash)` pair returns an error.

Toasty generates the same prefix query methods as a composite `#[index(...)]`:
`filter_by_coa_id`, `filter_by_coa_id_and_combination_hash`, and the matching
`update_by_*` and `delete_by_*` methods. Because only the full combination is
unique, Toasty generates `get_by_coa_id_and_combination_hash` but no
`get_by_coa_id`. It also generates `upsert_by_coa_id_and_combination_hash`,
which requires every field in the unique constraint so the database can select
one conflict target.

DynamoDB does not support composite unique constraints. Toasty backs each unique
index with a dedicated index table guarded by an `attribute_not_exists`
condition, and that mechanism enforces a single column. Declaring a multi-column
`#[unique(...)]` returns an `unsupported_feature` error when the schema is
created. A single-column `#[unique(field)]` works on DynamoDB and is equivalent
to a field-level `#[unique]`.

## Indexing newtype fields

Newtype embedded structs (single unnamed field, e.g., `struct Email(String)`)
support `#[unique]` and `#[index]` on the model field. The newtype maps to a
single column, so the index works the same as on a primitive:

```rust,ignore
#[derive(Debug, toasty::Embed)]
struct Email(String);

#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    name: String,

    #[unique]
    email: Email,
}
```

This generates `User::get_by_email()`, `User::filter_by_email()`, and the other
index methods. The argument type is the newtype itself:

```rust,ignore
let user = User::get_by_email(&mut db, Email("alice@example.com".into())).await?;
```

Multi-field embedded structs do not support `#[unique]` or `#[index]` on the
parent field because the column ordering within the index is ambiguous. Index
individual fields inside the embedded struct instead (see
[Embedded Types — Indexing embedded fields](./embedded-types.md#indexing-embedded-fields)).

## Choosing between `#[unique]` and `#[index]`

Both attributes tell Toasty that a field is a query target and generate
`filter_by_*`, `update_by_*`, and `delete_by_*`. Only `#[unique]` also generates
`get_by_*` and `upsert_by_*`, because both must identify at most one record.

The difference is in the constraint they express:

| Attribute | Meaning | Database effect (SQL) |
|---|---|---|
| `#[unique]` | Each record has a distinct value | `CREATE UNIQUE INDEX` — the database rejects duplicates |
| `#[index]` | Multiple records may share a value | `CREATE INDEX` — no uniqueness enforcement |

Use `#[unique]` for fields that identify a single record — email addresses,
usernames, slugs. Use `#[index]` for fields you query frequently but that
naturally repeat — country, status, category.

## What gets generated

For a model with `#[unique]` on `email` and `#[index]` on `country`:

| Method | Description |
|---|---|
| `User::get_by_email(&mut db, email)` | One record by unique field |
| `User::filter_by_email(email)` | Query builder for unique field |
| `User::update_by_email(email)` | Update builder for unique field |
| `User::upsert_by_email(email)` | Create or update by unique field |
| `User::delete_by_email(&mut db, email)` | Delete by unique field |
| `User::filter_by_country(country)` | Query builder for indexed field |
| `User::update_by_country(country)` | Update builder for indexed field |
| `User::delete_by_country(&mut db, country)` | Delete by indexed field |

These methods follow the same patterns as key-generated methods. See
[Querying Records](./querying-records.md),
[Updating Records](./updating-records.md),
[Upserting Records](./upserting-records.md), and
[Deleting Records](./deleting-records.md) for details on terminal methods and
builders.

> **Runnable example:** [`quickstart-blog`] walks the full create → query → update → delete cycle over a `has_many`/`belongs_to` relationship.

[`quickstart-blog`]: https://github.com/tokio-rs/toasty/tree/main/examples/quickstart-blog
[`product-search`]: https://github.com/tokio-rs/toasty/tree/main/examples/product-search
