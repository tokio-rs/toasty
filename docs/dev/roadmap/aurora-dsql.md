# Aurora DSQL support

Run Toasty on Amazon Aurora DSQL through the PostgreSQL driver, behind the
explicit opt-in `PostgreSQL::aurora_dsql()`. The
[design](../design/aurora-dsql.md) covers the DSQL case of [#1329] and builds
on the password provider designed in [#1332] for [#1272]; it overlaps the
schema DDL capabilities design in [#1334].

The implementation adds the password provider; schema creation and migrations;
transactions without savepoints, and isolation levels; opt-in
optimistic-concurrency retry; and a DSQL integration test target with a guide
page. Small fixes that apply to every backend land first, in a separate PR.

Completion requires:

- Every Toasty feature works on DSQL or is rejected with
  `unsupported_feature` before any statement runs, except isolation levels,
  which run at `REPEATABLE READ` with a warning.
- `push_schema`, migrations generated with `--flavor aurora-dsql`, and
  `reset_db` work on DSQL, with each index usable when the call returns.
- PostgreSQL, SQLite, MySQL, MariaDB, Turso, and DynamoDB behave as before,
  apart from the bug fixes the design lists.
- The driver integration suite passes against a live DSQL cluster.

[#1272]: https://github.com/tokio-rs/toasty/issues/1272
[#1329]: https://github.com/tokio-rs/toasty/issues/1329
[#1332]: https://github.com/tokio-rs/toasty/pull/1332
[#1334]: https://github.com/tokio-rs/toasty/pull/1334
