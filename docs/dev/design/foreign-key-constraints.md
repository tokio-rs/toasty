# Foreign key constraints

## Summary

Every `#[belongs_to]` relation on a SQL backend gains a database `FOREIGN KEY`
constraint, so the database rejects a key that points at no row, no matter who
writes it. Constraints are on by default. `ON DELETE` follows the relation's
optionality (a required relation cascades, an optional one is set to `NULL`) and
`ON UPDATE` is `RESTRICT`. Each relation can change these actions or disable its
constraint. DynamoDB and other backends without foreign keys keep
application-level relation maintenance only.

## Motivation

The child stores the parent key, `#[belongs_to]` names that mapping, and Toasty
uses it for loading, includes, and deletes. The database never sees it:

```sql
CREATE TABLE posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    title TEXT NOT NULL
);
```

A post can point at a user that does not exist. Raw SQL, another process, or an
application bug can insert or leave such a row, because Toasty keeps relations
consistent only for writes that go through its own relation handling.

[#366](https://github.com/tokio-rs/toasty/issues/366) proposes database
constraints, and the roadmap lists them as accepted work. A user's wishlist,
[#655](https://github.com/tokio-rs/toasty/issues/655), asks mainly that storing
a key to a missing row become impossible, with configurable actions mattering
less.

This design differs from the proposal in #366 in one important way: the default
`ON DELETE` action is not `RESTRICT`. See
[Alternatives considered](#alternatives-considered).

## User-facing API

### Declaring a relation

Declare relations as you do today. Each `#[belongs_to]` gets a constraint:

```rust
#[derive(toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    #[has_many]
    posts: toasty::Deferred<Vec<Post>>,
}

#[derive(toasty::Model)]
struct Post {
    #[key]
    #[auto]
    id: u64,

    #[index]
    user_id: u64,

    #[belongs_to]
    user: toasty::Deferred<User>,
}
```

On PostgreSQL the `posts` table carries:

```sql
CONSTRAINT fk_posts_user_id
    FOREIGN KEY (user_id) REFERENCES users (id)
    ON DELETE CASCADE
    ON UPDATE RESTRICT
```

`user_id` is required, so deleting the user deletes the post. Make the relation
optional to keep the post and clear its key instead:

```rust
#[index]
user_id: Option<u64>,

#[belongs_to]
user: toasty::Deferred<Option<User>>,
```

```sql
FOREIGN KEY (user_id) REFERENCES users (id)
    ON DELETE SET NULL
    ON UPDATE RESTRICT
```

### Choosing referential actions

Add `foreign_key(...)` when the default is wrong for a relation. To stop a user
from being deleted while posts exist:

```rust
#[belongs_to(foreign_key(on_delete = restrict))]
user: toasty::Deferred<User>,
```

Set `on_delete` and `on_update` separately, or set both with `on_action`:

```rust
#[belongs_to(foreign_key(on_delete = cascade, on_update = cascade))]
user: toasty::Deferred<User>,

// The same thing.
#[belongs_to(foreign_key(on_action = cascade))]
user: toasty::Deferred<User>,
```

An action you omit keeps its default. A bare `foreign_key` states the default
explicitly.

| Value | SQL | Meaning |
|---|---|---|
| `cascade` | `CASCADE` | Delete the children, or rewrite their keys, with the parent |
| `set_null` | `SET NULL` | Clear the child key. Requires an optional relation |
| `restrict` | `RESTRICT` | Reject the change while children point at the row |
| `no_action` | `NO ACTION` | Like `restrict`, but some databases allow the check to be deferred |

`set_default` is not offered, because Toasty columns have no database-side
default yet. See [Out of scope](#out-of-scope).

### Disabling a constraint

Disable the constraint when the database cannot or should not enforce a
relation, for example while orphaned rows are being cleaned up:

```rust
#[belongs_to(foreign_key(disabled))]
user: toasty::Deferred<User>,
```

Toasty emits no `FOREIGN KEY` clause for that relation. Loading, includes,
nested creates, relation methods, and application-level deletes keep working.

### Composite keys and unique references

A composite `belongs_to` becomes one composite constraint, and the options apply
to the whole constraint:

```rust
#[belongs_to(
    key = [org_id, team_id],
    references = [org_id, id],
    foreign_key(on_delete = restrict),
)]
team: toasty::Deferred<Team>,
```

`references` may name a unique field other than the primary key:

```rust
#[belongs_to(key = user_email, references = email)]
user: toasty::Deferred<User>,
```

SQL foreign keys can only point at a primary key or unique index. An enabled
constraint on any other columns is a schema error. Add `#[unique]` to the parent
field or use `foreign_key(disabled)`.

### Upgrading an existing application

Model code compiles unchanged. Generate and apply a migration to add the
constraints.

Before:

```sql
CREATE TABLE posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    title TEXT NOT NULL
);
```

After:

```sql
CREATE TABLE posts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    CONSTRAINT fk_posts_user_id
        FOREIGN KEY (user_id) REFERENCES users (id)
        ON DELETE CASCADE
        ON UPDATE RESTRICT
);
```

Check two things before upgrading:

1. **Orphaned rows.** The migration fails if any non-null key has no parent.
   Repair or delete those rows, or disable that relation's constraint.
2. **One-way relations.** Toasty's application-level cascade starts from the
   parent's `has_many` or `has_one` field. A `belongs_to` with no such inverse
   field is untouched by a parent delete today. With a constraint, the database
   deletes those children (required) or clears their keys (optional). Use
   `foreign_key(on_delete = restrict)` to block the parent delete instead, or
   `foreign_key(disabled)` to keep today's behavior.

## Behavior

### Inserts and updates

A write succeeds only when every non-null key matches a parent row. A failed
check surfaces as a driver error. This design adds no error variant; see
[#1188](https://github.com/tokio-rs/toasty/issues/1188) for structured errors.

`NULL` in an optional key means "no parent". For composite keys, SQL
`MATCH SIMPLE` applies: if any column is `NULL`, the row passes.

`create!` with nested records keeps working because Toasty inserts the parent
first.

### Deleting a parent

A relation's action means the same thing for `delete()` as it does for raw SQL:

| `on_delete` | Effect of `user.delete()` on that relation |
|---|---|
| `cascade` | Children are deleted, including their own dependents |
| `set_null` | Children stay, with a `NULL` key |
| `restrict`, `no_action` | The delete fails if any child remains |

Where a `has_many` or `has_one` field exists, Toasty continues to perform
`cascade` and `set_null` itself before deleting the parent, so the database
action finds nothing left to do. For `restrict` and `no_action`, Toasty leaves
the children alone and lets the database reject the delete. Without an inverse
field, the database performs the action.

This changes one thing for existing models only through one-way relations, as
described under [Upgrading](#upgrading-an-existing-application). For paired
relations, the defaults match what Toasty does today.

### Unlinking a child

`on_delete` does not affect unlinking, because no parent row is deleted.
`user.posts().remove(&post)` behaves as it does today: a required relation
deletes the post, and an optional relation sets its key to `NULL`.

### Updating a parent key

`ON UPDATE RESTRICT` rejects changing a referenced value while children point at
it. Set `on_update = cascade` when parent keys are meant to change and children
should follow.

### Delete counts

A counted delete (`.affected_count()`) is still rejected with
`unsupported_feature` when Toasty must itself write related rows. When the
database performs an action, the count includes only the rows matched by the
delete, not the rows the action changed.

### Migrations

- **PostgreSQL, MySQL, MariaDB** add constraints with `ALTER TABLE`, which
  validates existing rows.
- **SQLite and Turso** cannot add a foreign key to an existing table, so the
  migration rebuilds it. It must fail, and keep the old table, if the rebuilt
  data has orphans.
- A migration history generated before this feature records no constraints, so
  the next generated migration adds all of them.

MySQL and MariaDB commit each DDL statement on its own. A migration that stops
on an orphaned row can leave earlier statements applied.

`push_schema()` creates constraints along with the tables. As today, it is meant
for an empty database.

### Invalid declarations

| Declaration | Result |
|---|---|
| `set_null` on a required relation | Compile error |
| `disabled` combined with an action | Compile error |
| `on_action` combined with `on_delete` or `on_update` | Compile error |
| Unknown action name | Compile error listing the accepted names |
| Enabled constraint on non-unique referenced columns | Schema error |

`foreign_key(...)` belongs on `#[belongs_to]`, the side that owns the columns.
`has_many` and `has_one` do not accept it.

## Edge cases

### Self-references and cycles

A model can belong to itself:

```rust
#[index]
parent_id: Option<u64>,

#[belongs_to(key = parent_id, references = id)]
parent: toasty::Deferred<Option<Person>>,
```

Deleting a person clears `parent_id` on their children. Root rows have a `NULL`
key.

Two tables that reference each other are both created before their constraints
are added on PostgreSQL, MySQL, and MariaDB. SQLite accepts a reference to a
table that does not exist yet.

Constraint checks are immediate. Toasty does not emit `DEFERRABLE`, so writers
that insert a child before its parent are rejected.

### Required `has_one`

When a `User` requires its `Profile` (`profile: toasty::Deferred<Profile>`),
deleting the profile also deletes the user. With a constraint on
`profiles.user_id`, Toasty must delete the profile before the user. The other
order would cascade the profile away before Toasty deletes it, or fail under
`restrict`.

### Embedded structs and enum variants

A `belongs_to` inside an embedded value owns columns on the host table and gets
the same constraint. The default action follows the relation field's type, not
column nullability: variant columns are nullable even when the relation is
required, and clearing the key of a required relation would leave a variant that
cannot be loaded. So `human: Deferred<Human>` inside a variant cascades, which
deletes the host row.

A shared key column can hold keys for different parents, as in a polymorphic
owner:

```rust
enum Owner {
    Human {
        #[shared(id)]
        id: uuid::Uuid,
        #[belongs_to(key = id)]
        human: toasty::Deferred<Human>,
    },
    Animal {
        #[shared(id)]
        id: uuid::Uuid,
        #[belongs_to(key = id)]
        animal: toasty::Deferred<Animal>,
    },
}
```

`owner_id` cannot reference both `humans` and `animals`, since every value would
have to exist in both. Toasty emits no constraint for such a column, and an
explicit `foreign_key(...)` action on it is a schema error. When every variant
sharing a column references the same table, columns, and actions, one
constraint is emitted. Per-variant key columns are constrained normally.

### SQLite with enforcement turned off

The SQLite driver enables `PRAGMA foreign_keys` by default. An application that
calls `.foreign_keys(false)` on the driver still gets constraints in its schema,
but SQLite neither checks them nor runs their actions. One-way relations then
behave as they do today.

### Renames

Constraint names and `REFERENCES` clauses use physical names, after table
prefixes and `#[table]` or `#[column]` renames. Renaming a table or key column
updates the affected constraints.

### DynamoDB

`foreign_key(...)` is accepted and has no database effect, so one model works on
SQL and DynamoDB. `restrict` is not emulated: a parent delete on DynamoDB
follows the relation's optionality, as it does today.

## Driver integration

### Capability

A new `Capability::foreign_keys` flag is `true` for SQLite, PostgreSQL, MySQL,
and MariaDB, and `false` for DynamoDB. Turso is `true` only if the engine
enforces constraints (see [Open questions](#open-questions)). When it is
`false`, Toasty emits no constraints and ignores `foreign_key(...)`.

Out-of-tree drivers that build `Capability` directly must set the field.
`false` preserves current behavior.

### Schema and SQL contract

Each table in the database schema lists its constraints: name, child columns,
referenced table and columns, `on_delete`, and `on_update`. No new `Operation`
variant is needed.

- Names are `fk_<table>_<column>[_<column>...]`, quoted with the dialect's
  rules, and shortened or suffixed when they would collide or exceed the
  backend's identifier limit.
- `CREATE TABLE` lists enabled constraints after the columns.
- PostgreSQL adds and drops them with `ALTER TABLE ... ADD CONSTRAINT` and
  `DROP CONSTRAINT`. MySQL and MariaDB drop with `DROP FOREIGN KEY`.
- SQLite and Turso rebuild the table for any constraint change.
- Changing an action is a drop and an add.
- Schema push and migrations create referenced tables, columns, and unique
  indexes before the constraints that use them, and drop constraints first.
- Table resets must not be blocked by constraints, including drivers that reset
  by dropping tables one at a time.

### SQLite table rebuilds

SQLite ignores `PRAGMA foreign_keys` inside a transaction. The SQLite driver
applies each migration inside `BEGIN` ... `COMMIT`, so the
`PRAGMA foreign_keys = OFF` in a rebuild currently has no effect. With
enforcement on, `DROP TABLE` on a parent table runs the delete actions, which
**deletes or clears every child row** during a migration.

A driver applying a rebuild must therefore:

1. Turn enforcement off before beginning the transaction.
2. Run `PRAGMA foreign_key_check` before committing, read its result rows, and
   roll back if there are any.
3. Restore the connection's previous setting, on success and on failure.

A rebuild must also recreate every index of the table, including unchanged ones
([#1389](https://github.com/tokio-rs/toasty/issues/1389)). This feature rebuilds
many existing tables, and losing a unique index would also break constraints
that reference it.

## Alternatives considered

### Constraints off by default

Opt-in avoids an upgrade migration, but leaves every existing model without
integrity until each relation is annotated. The relations are already declared.

### `RESTRICT` as the default

This is what #366 proposes, and it is the conservative choice. If `delete()`
honored it, deleting a user with posts would start failing, which breaks
documented behavior. If Toasty kept cascading anyway, the same delete would
behave differently from raw SQL. Following optionality avoids both. The cost is
the change for one-way relations, listed under
[Open questions](#open-questions).

### Database `RESTRICT` as a backstop only

Toasty could keep cascading itself and always emit `RESTRICT`. Then
`on_delete` would not describe what `delete()` does.

### Database actions only

Toasty could drop its own cleanup on SQL. DynamoDB and disabled constraints
still need it, and required `has_one` cleanup runs in the child-to-parent
direction, which a constraint on the child cannot express.

### Emulating foreign keys on DynamoDB

Checking parent existence on each write adds reads, races with concurrent
deletes, and hides a real backend difference.

## Open questions

- **Blocking acceptance:** should a required `belongs_to` with no inverse
  `has_many` or `has_one` default to `RESTRICT` instead of `CASCADE`? That would
  avoid new data deletion on upgrade, but makes the default depend on the other
  model.
- **Blocking implementation:** do supported Turso versions enforce foreign keys,
  and can enforcement be turned off around the transactional batch Turso uses to
  apply migrations?
- **Blocking implementation:** can Toasty's application-level cascade handle
  required relations that form a cycle, including a required self-reference?
- **Deferrable:** map foreign key violations to structured errors (#1188).
- **Deferrable:** `DEFERRABLE` constraints for cyclic inserts.

## Out of scope

- `set_default`: needs database-side column defaults
  ([#642](https://github.com/tokio-rs/toasty/issues/642)); `#[default]` is
  applied by Toasty at create time.
- Automatic child indexes: tracked in
  [#916](https://github.com/tokio-rs/toasty/issues/916).
- Check constraints and other DDL: separate roadmap items.
- Importing constraints from a live database: migrations compare model-derived
  schemas.
- Foreign keys to tables Toasty does not manage: relations target Toasty models.
