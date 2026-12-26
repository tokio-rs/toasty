# Foreign key constraints

`#[belongs_to]` relations are enforced only by Toasty's own relation handling.
SQL backends should enforce them with `FOREIGN KEY` constraints. The
[design](../design/foreign-key-constraints.md) defines the contract requested in
[#366](https://github.com/tokio-rs/toasty/issues/366).

Completion requires:

- Constraints in schema push and migrations for every SQL driver, including
  upgrades of existing tables.
- SQLite and Turso table rebuilds that keep child rows and indexes, and that
  fail on orphaned keys.
- `foreign_key(...)` on `#[belongs_to]`, with compile and schema errors for
  invalid declarations.
- Matching behavior between `delete()` and the database's referential actions.
- Shared integration tests across drivers, and guide updates for relationships,
  which currently state that Toasty creates no database constraints.
