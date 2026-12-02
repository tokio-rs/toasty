//! Migrations of a table whose primary key index is in `indices`, as the
//! schema builder makes it.

use toasty_core::{
    driver::Capability,
    schema::{
        db::{
            Column, ColumnId, Index, IndexColumn, IndexId, IndexOp, IndexScope, PrimaryKey, Schema,
            Table, TableId, Type,
        },
        diff,
    },
    stmt as core_stmt,
};
use toasty_sql::generate_migration;

/// Table `name` with an i64 and a text column, named by `columns`, keyed on
/// the columns at `key`.
fn users(name: &str, columns: [&str; 2], key: &[usize]) -> Schema {
    let id = |index| ColumnId {
        table: TableId(0),
        index,
    };
    let column = |index: usize, ty| Column {
        id: id(index),
        name: columns[index].to_string(),
        comment: None,
        ty: core_stmt::Type::String,
        storage_ty: ty,
        nullable: false,
        primary_key: key.contains(&index),
        auto_increment: false,
        versionable: false,
    };
    let index_name = key
        .iter()
        .map(|&i| columns[i])
        .collect::<Vec<_>>()
        .join("_and_");
    Schema {
        tables: vec![Table {
            id: TableId(0),
            name: name.to_string(),
            comment: None,
            columns: vec![column(0, Type::Integer(8)), column(1, Type::Text)],
            primary_key: PrimaryKey {
                columns: key.iter().map(|&i| id(i)).collect(),
                index: IndexId {
                    table: TableId(0),
                    index: 0,
                },
            },
            indices: vec![Index {
                id: IndexId {
                    table: TableId(0),
                    index: 0,
                },
                name: format!("index_{name}_by_{index_name}"),
                on: TableId(0),
                columns: key
                    .iter()
                    .map(|&i| IndexColumn {
                        column: id(i),
                        op: IndexOp::Eq,
                        scope: IndexScope::Local,
                    })
                    .collect(),
                unique: true,
                primary_key: true,
            }],
        }],
    }
}

fn sql(previous: &Schema, next: &Schema, index_hint: bool, capability: &Capability) -> Vec<String> {
    let mut hints = diff::RenameHints::new();
    hints.add_table_hint(TableId(0), TableId(0));
    if index_hint {
        let id = previous.tables[0].indices[0].id;
        hints.add_index_hint(id, id);
    }
    if previous.tables[0].columns[0].name != next.tables[0].columns[0].name {
        let id = previous.tables[0].columns[0].id;
        hints.add_column_hint(id, id);
    }
    let schema_diff = diff::Schema::from(previous, next, &hints);
    generate_migration(&schema_diff, capability)
        .statements()
        .into_iter()
        .map(String::from)
        .collect()
}

const TARGETS: [(&str, &Capability); 3] = [
    ("postgresql", &Capability::POSTGRESQL),
    ("mysql", &Capability::MYSQL),
    ("sqlite", &Capability::SQLITE),
];

#[track_caller]
fn assert_sql(previous: &Schema, next: &Schema, expected: [&[&str]; 3]) {
    for index_hint in [false, true] {
        for ((target, capability), expected) in TARGETS.into_iter().zip(expected) {
            assert_eq!(
                sql(previous, next, index_hint, capability),
                expected,
                "{target}, index hint: {index_hint}"
            );
        }
    }
}

#[test]
fn table_rename_keeps_the_primary_key_index() {
    assert_sql(
        &users("users", ["id", "email"], &[0]),
        &users("accounts", ["id", "email"], &[0]),
        [
            &["ALTER TABLE \"users\" RENAME TO \"accounts\";"],
            &["ALTER TABLE `users` RENAME TO `accounts`;"],
            &["ALTER TABLE \"users\" RENAME TO \"accounts\";"],
        ],
    );
}

#[test]
fn key_column_rename_keeps_the_primary_key_index() {
    assert_sql(
        &users("users", ["id", "email"], &[0]),
        &users("users", ["uid", "email"], &[0]),
        [
            &["ALTER TABLE \"users\" RENAME COLUMN \"id\" TO \"uid\";"],
            &["ALTER TABLE `users` CHANGE COLUMN `id` `uid` BIGINT NOT NULL;"],
            &["ALTER TABLE \"users\" RENAME COLUMN \"id\" TO \"uid\";"],
        ],
    );
}

/// Any other key change emits the same SQL as before.
#[test]
fn key_change_sql_unchanged() {
    assert_sql(
        &users("users", ["id", "email"], &[0]),
        &users("users", ["id", "email"], &[1]),
        [
            &[
                "DROP INDEX \"index_users_by_id\";\nCREATE UNIQUE INDEX \"index_users_by_email\" ON \"users\" (\"email\");",
            ],
            &[
                "DROP INDEX `index_users_by_id`;",
                "CREATE UNIQUE INDEX `index_users_by_email` ON `users` (`email`);",
            ],
            &[
                "DROP INDEX \"index_users_by_id\";",
                "CREATE UNIQUE INDEX \"index_users_by_email\" ON \"users\" (\"email\");",
            ],
        ],
    );
    assert_sql(
        &users("users", ["id", "email"], &[0]),
        &users("users", ["id", "email"], &[0, 1]),
        [
            &[
                "DROP INDEX \"index_users_by_id\";\nCREATE UNIQUE INDEX \"index_users_by_id_and_email\" ON \"users\" (\"id\", \"email\");",
            ],
            &[
                "DROP INDEX `index_users_by_id`;",
                "CREATE UNIQUE INDEX `index_users_by_id_and_email` ON `users` (`id`, `email`);",
            ],
            &[
                "DROP INDEX \"index_users_by_id\";",
                "CREATE UNIQUE INDEX \"index_users_by_id_and_email\" ON \"users\" (\"id\", \"email\");",
            ],
        ],
    );
    assert_sql(
        &users("users", ["id", "email"], &[0, 1]),
        &users("users", ["id", "email"], &[1, 0]),
        [
            &[
                "DROP INDEX \"index_users_by_id_and_email\";\nCREATE UNIQUE INDEX \"index_users_by_email_and_id\" ON \"users\" (\"email\", \"id\");",
            ],
            &[
                "DROP INDEX `index_users_by_id_and_email`;",
                "CREATE UNIQUE INDEX `index_users_by_email_and_id` ON `users` (`email`, `id`);",
            ],
            &[
                "DROP INDEX \"index_users_by_id_and_email\";",
                "CREATE UNIQUE INDEX \"index_users_by_email_and_id\" ON \"users\" (\"email\", \"id\");",
            ],
        ],
    );
}
