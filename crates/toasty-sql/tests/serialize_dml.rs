//! Verifies the serializer renders `INSERT` / `UPDATE` / `DELETE` shapes,
//! including the `RETURNING` clause where supported, and that MySQL (which has
//! no `RETURNING` support) panics as expected.
//!
//! Tests construct the AST directly so the serializer is exercised in
//! isolation — no lowering pipeline involved.

use expect_test::expect;
use toasty_core::{
    schema::db::{Column, ColumnId, PrimaryKey, Schema, Table, TableId, Type as StorageType},
    stmt::{
        self, Assignments, Delete, Expr, ExprColumn, Filter, Insert, InsertTable, InsertTarget,
        Returning, Source, Update, UpdateTarget, Values,
    },
};
use toasty_sql::{Serializer, Statement as SqlStatement};

#[derive(Clone, Copy)]
enum Flavor {
    Sqlite,
    Postgresql,
    Mysql,
    MariaDb,
}

/// Minimal `id INTEGER PRIMARY KEY, *cols` table. `cols` start at column index
/// 1 and are all `TEXT`. Stored as `id` for the PK column to keep predicates
/// easy to read in assertions.
fn make_table(id: usize, name: &str, cols: &[&str]) -> Table {
    let mut columns = vec![Column {
        id: ColumnId {
            table: TableId(id),
            index: 0,
        },
        name: "id".to_string(),
        comment: None,
        ty: stmt::Type::I64,
        storage_ty: StorageType::Integer(8),
        nullable: false,
        primary_key: true,
        auto_increment: false,
        versionable: false,
    }];
    for (i, name) in cols.iter().enumerate() {
        columns.push(Column {
            id: ColumnId {
                table: TableId(id),
                index: i + 1,
            },
            name: (*name).to_string(),
            comment: None,
            ty: stmt::Type::String,
            storage_ty: StorageType::Text,
            nullable: false,
            primary_key: false,
            auto_increment: false,
            versionable: false,
        });
    }
    Table {
        id: TableId(id),
        name: name.to_string(),
        comment: None,
        columns,
        primary_key: PrimaryKey {
            columns: vec![ColumnId {
                table: TableId(id),
                index: 0,
            }],
            index: toasty_core::schema::db::IndexId {
                table: TableId(id),
                index: 0,
            },
        },
        indices: vec![],
    }
}

/// Reference to column `column` of the `table`th entry in `SourceTable::tables`.
fn col(table: usize, column: usize) -> Expr {
    Expr::column(ExprColumn {
        nesting: 0,
        table,
        column,
    })
}

fn render(flavor: Flavor, schema: &Schema, stmt: stmt::Statement) -> String {
    let sql_stmt = SqlStatement::from(stmt);
    match flavor {
        Flavor::Sqlite => Serializer::sqlite(schema).serialize(&sql_stmt),
        Flavor::Postgresql => Serializer::postgresql(schema).serialize(&sql_stmt),
        Flavor::Mysql => Serializer::mysql(schema).serialize(&sql_stmt),
        Flavor::MariaDb => Serializer::mariadb(schema).serialize(&sql_stmt),
    }
}

fn users_schema() -> Schema {
    Schema {
        tables: vec![make_table(0, "users", &["name"])],
    }
}

/// Build `INSERT INTO users (id, name) VALUES (1, 'a')`.
fn insert_basic(returning: Option<Returning>) -> stmt::Statement {
    let target = InsertTarget::Table(InsertTable {
        table: TableId(0),
        columns: vec![
            ColumnId {
                table: TableId(0),
                index: 0,
            },
            ColumnId {
                table: TableId(0),
                index: 1,
            },
        ],
    });

    let row = Expr::record([Expr::from(1i64), Expr::from("a")]);
    let source = stmt::Query::values(Values::new(vec![row]));

    Insert {
        target,
        source,
        upsert: None,
        returning,
    }
    .into()
}

/// Build `UPDATE users SET name = 'b' [WHERE id = 1]` with optional RETURNING.
fn update_stmt(with_where: bool, returning: Option<Returning>) -> stmt::Statement {
    let mut assignments = Assignments::default();
    assignments.set(1usize, Expr::from("b"));

    let filter = if with_where {
        Filter::new(Expr::eq(col(0, 0), Expr::from(1i64)))
    } else {
        Filter::ALL
    };

    Update {
        target: UpdateTarget::Table(TableId(0)),
        assignments,
        filter,
        condition: stmt::Condition::default(),
        returning,
    }
    .into()
}

/// Build `DELETE FROM users [WHERE id = 1]` with optional RETURNING.
fn delete_stmt(with_where: bool, returning: Option<Returning>) -> stmt::Statement {
    let filter = if with_where {
        Filter::new(Expr::eq(col(0, 0), Expr::from(1i64)))
    } else {
        Filter::ALL
    };

    Delete {
        from: Source::from(TableId(0)),
        filter,
        order_by: None,
        limit: None,
        returning,
        condition: stmt::Condition::default(),
    }
    .into()
}

// -----------------------------------------------------------------------------
// INSERT
// -----------------------------------------------------------------------------

#[test]
fn insert_basic_values() {
    let schema = users_schema();
    expect![[r#"INSERT INTO "users" ("id", "name") VALUES (1, 'a');"#]].assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        insert_basic(None),
    ));
    expect![[r#"INSERT INTO "users" ("id", "name") VALUES (1, 'a');"#]].assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        insert_basic(None),
    ));
    expect!["INSERT INTO `users` (`id`, `name`) VALUES (1, 'a');"].assert_eq(&render(
        Flavor::Mysql,
        &schema,
        insert_basic(None),
    ));
}

#[test]
fn insert_with_returning() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    expect![[r#"INSERT INTO "users" ("id", "name") VALUES (1, 'a') RETURNING "id" AS column1;"#]]
        .assert_eq(&render(
            Flavor::Sqlite,
            &schema,
            insert_basic(returning.clone()),
        ));
    expect![[r#"INSERT INTO "users" ("id", "name") VALUES (1, 'a') RETURNING "id" AS column1;"#]]
        .assert_eq(&render(
            Flavor::Postgresql,
            &schema,
            insert_basic(returning),
        ));
}

#[test]
#[should_panic(expected = "MySQL does not support the RETURNING clause with INSERT")]
fn insert_returning_panics_on_mysql() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    render(Flavor::Mysql, &schema, insert_basic(returning));
}

/// MariaDB accepts the clause (10.5+), which is why the rejection above is
/// scoped to MySQL's dialect rather than `is_mysql()`.
#[test]
fn insert_with_returning_renders_on_mariadb() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    expect!["INSERT INTO `users` (`id`, `name`) VALUES (1, 'a') RETURNING `id` AS column_0;"]
        .assert_eq(&render(Flavor::MariaDb, &schema, insert_basic(returning)));
}

fn unnest_func(position: usize) -> stmt::ExprFunc {
    stmt::FuncUnnest {
        arg: Box::new(Expr::arg(position)),
    }
    .into()
}

fn insert_unnest(returning: Option<Returning>) -> stmt::Statement {
    let target = InsertTarget::Table(InsertTable {
        table: TableId(0),
        columns: vec![
            ColumnId {
                table: TableId(0),
                index: 0,
            },
            ColumnId {
                table: TableId(0),
                index: 1,
            },
        ],
    });
    let source = stmt::Query::new(stmt::Select {
        returning: Returning::Star,
        source: Source::table(stmt::TableRef::RowsFrom(vec![
            unnest_func(0),
            unnest_func(1),
        ])),
        filter: Filter::ALL,
        distinct: false,
        group_by: None,
    });

    Insert {
        target,
        source,
        upsert: None,
        returning,
    }
    .into()
}

#[test]
fn select_unnest_expression() {
    let select = stmt::Select {
        returning: Returning::Project(Expr::record([Expr::Func(unnest_func(0))])),
        source: Source::Table(stmt::SourceTable {
            tables: vec![],
            from: vec![],
        }),
        filter: Filter::ALL,
        distinct: false,
        group_by: None,
    };
    expect![[r#"SELECT unnest($1) AS column1;"#]].assert_eq(&render(
        Flavor::Postgresql,
        &users_schema(),
        stmt::Query::new(select).into(),
    ));
}

#[test]
fn insert_unnest_arrays() {
    let schema = users_schema();
    expect![[
        r#"INSERT INTO "users" ("id", "name") SELECT * FROM ROWS FROM (unnest($1), unnest($2)) AS tbl_0_0;"#
    ]]
    .assert_eq(&render(Flavor::Postgresql, &schema, insert_unnest(None)));
}

#[test]
fn insert_unnest_with_returning() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    expect![[
        r#"INSERT INTO "users" ("id", "name") SELECT * FROM ROWS FROM (unnest($1), unnest($2)) AS tbl_0_0 RETURNING "id" AS column1;"#
    ]]
    .assert_eq(&render(Flavor::Postgresql, &schema, insert_unnest(returning)));
}

#[test]
#[should_panic(expected = "unnest is only supported on PostgreSQL")]
fn insert_unnest_panics_on_sqlite() {
    render(Flavor::Sqlite, &users_schema(), insert_unnest(None));
}

// -----------------------------------------------------------------------------
// UPDATE
// -----------------------------------------------------------------------------

#[test]
fn update_basic() {
    let schema = users_schema();
    expect![[r#"UPDATE "users" AS tbl_0_0 SET "name" = 'b';"#]].assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        update_stmt(false, None),
    ));
    expect![[r#"UPDATE "users" AS tbl_0_0 SET "name" = 'b';"#]].assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        update_stmt(false, None),
    ));
    expect!["UPDATE `users` AS tbl_0_0 SET `name` = 'b';"].assert_eq(&render(
        Flavor::Mysql,
        &schema,
        update_stmt(false, None),
    ));
}

#[test]
fn update_with_where() {
    let schema = users_schema();
    expect![[r#"UPDATE "users" AS tbl_0_0 SET "name" = 'b' WHERE "id" = 1;"#]].assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        update_stmt(true, None),
    ));
    expect![[r#"UPDATE "users" AS tbl_0_0 SET "name" = 'b' WHERE "id" = 1;"#]].assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        update_stmt(true, None),
    ));
    expect!["UPDATE `users` AS tbl_0_0 SET `name` = 'b' WHERE `id` = 1;"].assert_eq(&render(
        Flavor::Mysql,
        &schema,
        update_stmt(true, None),
    ));
}

#[test]
fn update_with_returning() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    expect![[
        r#"UPDATE "users" AS tbl_0_0 SET "name" = 'b' WHERE "id" = 1 RETURNING "id" AS column1;"#
    ]]
    .assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        update_stmt(true, returning.clone()),
    ));
    expect![[
        r#"UPDATE "users" AS tbl_0_0 SET "name" = 'b' WHERE "id" = 1 RETURNING "id" AS column1;"#
    ]]
    .assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        update_stmt(true, returning),
    ));
}

#[test]
#[should_panic(expected = "MySQL does not support the RETURNING clause with UPDATE")]
fn update_returning_panics_on_mysql() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    render(Flavor::Mysql, &schema, update_stmt(true, returning));
}

// -----------------------------------------------------------------------------
// DELETE
// -----------------------------------------------------------------------------

#[test]
fn delete_basic() {
    let schema = users_schema();
    expect![[r#"DELETE FROM "users" AS tbl_0_0;"#]].assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        delete_stmt(false, None),
    ));
    expect![[r#"DELETE FROM "users" AS tbl_0_0;"#]].assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        delete_stmt(false, None),
    ));
    expect!["DELETE FROM `users` AS tbl_0_0;"].assert_eq(&render(
        Flavor::Mysql,
        &schema,
        delete_stmt(false, None),
    ));
}

#[test]
fn delete_with_where() {
    let schema = users_schema();
    expect![[r#"DELETE FROM "users" AS tbl_0_0 WHERE tbl_0_0."id" = 1;"#]].assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        delete_stmt(true, None),
    ));
    expect![[r#"DELETE FROM "users" AS tbl_0_0 WHERE tbl_0_0."id" = 1;"#]].assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        delete_stmt(true, None),
    ));
    expect!["DELETE FROM `users` AS tbl_0_0 WHERE tbl_0_0.`id` = 1;"].assert_eq(&render(
        Flavor::Mysql,
        &schema,
        delete_stmt(true, None),
    ));
}

/// Build `DELETE FROM users WHERE id > 1 ORDER BY id DESC LIMIT 2`, the shape a
/// bounded delete reaches the MySQL/MariaDB serializer in.
fn bounded_delete_stmt() -> stmt::Statement {
    Delete {
        from: Source::from(TableId(0)),
        filter: Filter::new(Expr::gt(col(0, 0), Expr::from(1i64))),
        order_by: Some(stmt::OrderBy::from(stmt::OrderByExpr {
            expr: col(0, 0),
            order: Some(stmt::Direction::Desc),
        })),
        limit: Some(stmt::Limit::Offset(stmt::LimitOffset {
            limit: Expr::from(2i64),
            offset: None,
        })),
        returning: None,
        condition: stmt::Condition::default(),
    }
    .into()
}

#[test]
fn delete_bounded_native_limit() {
    let schema = users_schema();
    expect![
        "DELETE FROM `users` AS tbl_0_0 WHERE tbl_0_0.`id` > 1 ORDER BY tbl_0_0.`id` DESC LIMIT 2;"
    ]
    .assert_eq(&render(Flavor::Mysql, &schema, bounded_delete_stmt()));
    expect![
        "DELETE FROM `users` AS tbl_0_0 WHERE tbl_0_0.`id` > 1 ORDER BY tbl_0_0.`id` DESC LIMIT 2;"
    ]
    .assert_eq(&render(Flavor::MariaDb, &schema, bounded_delete_stmt()));
}

/// The key-subquery form the engine legalizes a bounded delete into on
/// backends without a native delete limit (PostgreSQL, SQLite).
#[test]
fn delete_bounded_key_subquery() {
    let schema = users_schema();
    let filter = Filter::new(Expr::gt(col(0, 0), Expr::from(1i64)));

    let mut select = stmt::Select::new(Source::from(TableId(0)), filter.clone());
    select.returning = Returning::Project(Expr::record([col(0, 0)]));
    let mut keys = stmt::Query::new(select);
    keys.order_by = Some(stmt::OrderBy::from(stmt::OrderByExpr {
        expr: col(0, 0),
        order: Some(stmt::Direction::Desc),
    }));
    keys.limit = Some(stmt::Limit::Offset(stmt::LimitOffset {
        limit: Expr::from(2i64),
        offset: None,
    }));

    let delete = || -> stmt::Statement {
        Delete {
            from: Source::from(TableId(0)),
            filter: Filter::and(filter.clone(), Expr::in_subquery(col(0, 0), keys.clone())),
            order_by: None,
            limit: None,
            returning: None,
            condition: stmt::Condition::default(),
        }
        .into()
    };

    expect![[r#"DELETE FROM "users" AS tbl_0_0 WHERE tbl_0_0."id" > 1 AND tbl_0_0."id" IN (SELECT tbl_0_0."id" AS column1 FROM "users" AS tbl_0_0 WHERE tbl_0_0."id" > 1 ORDER BY tbl_0_0."id" DESC LIMIT 2);"#]]
        .assert_eq(&render(Flavor::Postgresql, &schema, delete()));
    expect![[r#"DELETE FROM "users" AS tbl_0_0 WHERE tbl_0_0."id" > 1 AND tbl_0_0."id" IN (SELECT tbl_0_0."id" AS column1 FROM "users" AS tbl_0_0 WHERE tbl_0_0."id" > 1 ORDER BY tbl_0_0."id" DESC LIMIT 2);"#]]
        .assert_eq(&render(Flavor::Sqlite, &schema, delete()));
}

/// MySQL has no `RETURNING` clause for any DML statement, so the serializer
/// must reject a `DELETE ... RETURNING` on this flavor.
///
/// The panic today comes from the unconditional `assert!(returning.is_none())`
/// in the Delete serializer, so the message is the assert text — once the
/// serializer learns to emit RETURNING for PG/SQLite (see #[ignore]'d tests
/// below), the MySQL branch should become an explicit panic mirroring INSERT
/// and UPDATE, and this `expected` substring should track it.
#[test]
#[should_panic(expected = "self.returning.is_none()")]
fn delete_with_returning_panics_on_mysql() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    render(Flavor::Mysql, &schema, delete_stmt(true, returning));
}

// PostgreSQL has supported `DELETE ... RETURNING` since 8.2; SQLite since
// 3.35. The serializer currently asserts `returning.is_none()` unconditionally
// in `impl ToSql for &stmt::Delete`, so the tests below would panic today —
// they are `#[ignore]`'d and pin the expected behavior once the serializer is
// taught to emit `RETURNING` for these flavors (mirroring the existing pattern
// for INSERT/UPDATE).

#[ignore = "DELETE+RETURNING is not yet implemented; serializer panics unconditionally"]
#[test]
fn delete_with_returning_postgresql() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    // Expected string stays empty — will be populated when the serializer
    // learns to emit DELETE+RETURNING.
    expect![[r#""#]].assert_eq(&render(
        Flavor::Postgresql,
        &schema,
        delete_stmt(true, returning),
    ));
}

#[ignore = "DELETE+RETURNING is not yet implemented; serializer panics unconditionally"]
#[test]
fn delete_with_returning_sqlite() {
    let schema = users_schema();
    let returning = Some(Returning::Project(Expr::record([col(0, 0)])));
    // Expected string stays empty — will be populated when the serializer
    // learns to emit DELETE+RETURNING.
    expect![[r#""#]].assert_eq(&render(
        Flavor::Sqlite,
        &schema,
        delete_stmt(true, returning),
    ));
}
