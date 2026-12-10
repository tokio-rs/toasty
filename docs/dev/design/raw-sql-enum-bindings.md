# Binding unit enums in raw SQL

## Summary

Derive `toasty::IntoValue` on an enum with unit variants to pass a value or
reference to `.bind()` and `.bind_typed()`. Raw SQL queries and statements
then bind the same labels and integer discriminants that `toasty::Embed`
uses to store the enum in a model field.

## Motivation

A caller can create a task with `.status(Status::Todo)`. Searching for that
task in raw SQL requires a value that converts into `toasty::stmt::Value`.
Spelling out the stored label at the call site or writing a second match
over `Status` means a change to the enum can leave the query using a stale
label. [Issue #1322](https://github.com/tokio-rs/toasty/issues/1322)

## User-facing API

Derive both `Embed` and `IntoValue` on a model field's enum. In this SQLite
query, `Status::Todo` binds the text `open`. Borrow the value to use it
again after the query.

```rust
#[derive(Debug, toasty::Embed, toasty::IntoValue)]
enum Status {
    #[column(variant = "open")]
    Todo,
    Done,
}

let status = Status::Todo;
let rows = toasty::sql::query("SELECT id FROM tasks WHERE status = ?1")
    .bind(&status)
    .exec(&mut db)
    .await?;
```

Passing `.bind(status)` consumes the value and binds the same label.
`IntoValue` provides both `From<Status>` and `From<&Status>` for
`toasty::stmt::Value`. An enum used only as a SQL parameter can derive
`IntoValue` on its own.

## Behavior

String labels default to the variant name in snake_case. An enum-level
`#[column(rename_all = "kebab-case")]` maps `InProgress` to `in-progress`.
An explicit `#[column(variant = "...")]` takes precedence for that variant.

For integer tags, give each variant an explicit non-negative integer.
By default the parameter is a `Value::I64`. Set the integer type on the
enum to select the parameter's signedness. Toasty uses the smallest
`Value` integer type of that signedness that can hold the declared width.

```rust
use toasty::stmt::Value;

#[derive(toasty::IntoValue)]
#[column(type = u8)]
enum Priority {
    #[column(variant = 1)]
    Normal,
    #[column(variant = 2)]
    High,
}

assert!(matches!(Value::from(Priority::High), Value::U8(2)));
```

## Edge cases

The derive reports a compile-time error for a struct or an enum containing
a variant with fields. A variant such as `Failed { reason: String }` needs
both its tag and its payload to represent the value. Mixed string and
integer tags, duplicate tags, and integer tags outside the declared range
also produce compile-time errors.

Conversion uses the enum declaration. A model field can override its own
column type, but a standalone `.bind(priority)` has no field from which to
read that override.

## Driver integration

SQL drivers use their existing raw SQL operation and scalar parameter
encoders. The driver receives the same value as if the caller had bound
the string or integer directly. With `.bind()`, PostgreSQL maps a
`Value::U8` parameter to `SMALLINT`.

On PostgreSQL, `.bind(Status::Todo)` sends the label as `text`. To compare
it with a native enum column whose database type is named `task_status`,
use `WHERE status = $1::task_status` or pass the column's `db::Type::Enum`
to `.bind_typed()`. The latter pairs the converted value with the supplied
database type. Raw SQL requires the existing SQL capability. DynamoDB
returns an `unsupported_feature` error when executing a raw SQL query.

## Alternatives considered

Generating the conversions as part of `Embed` would make existing
handwritten `From<Status> for Value` implementations conflict with the
generated one. A separate derive lets users keep a custom mapping or opt
into the mapping declared on the enum.

## Open questions

None.

## Out of scope

Converting a result column back into a Rust enum requires a separate
decoding API. Raw SQL queries return dynamic rows as described in
[Decoding query results](../../guide/src/raw-sql.md#decoding-query-results).
