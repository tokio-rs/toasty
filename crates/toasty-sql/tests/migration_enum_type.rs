use toasty_core::{
    driver::Capability,
    schema::{
        db::{Column, ColumnId, EnumVariant, PrimaryKey, Schema, Table, TableId, Type, TypeEnum},
        diff,
    },
    stmt as core_stmt,
};
use toasty_sql::{Serializer, migration::MigrationStatement};

fn make_column(table_id: usize, index: usize, name: &str, storage_ty: Type) -> Column {
    Column {
        id: ColumnId {
            table: TableId(table_id),
            index,
        },
        name: name.to_string(),
        comment: None,
        ty: core_stmt::Type::String,
        storage_ty,
        nullable: false,
        primary_key: index == 0,
        auto_increment: false,
        versionable: false,
    }
}

fn make_table(id: usize, name: &str, columns: Vec<Column>) -> Table {
    let pk_columns: Vec<ColumnId> = columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.id)
        .collect();

    Table {
        id: TableId(id),
        name: name.to_string(),
        comment: None,
        columns,
        primary_key: PrimaryKey {
            columns: pk_columns,
            index: toasty_core::schema::db::IndexId {
                table: TableId(id),
                index: 0,
            },
        },
        indices: vec![],
    }
}

fn make_enum_type(name: &str, variants: &[&str]) -> TypeEnum {
    TypeEnum {
        name: Some(name.to_string()),
        variants: variants
            .iter()
            .map(|v| EnumVariant {
                name: v.to_string(),
            })
            .collect(),
    }
}

fn serialize_migration(stmts: &[MigrationStatement<'_>], flavor: &str) -> Vec<String> {
    stmts
        .iter()
        .map(|ms| {
            let serializer = match flavor {
                "sqlite" => Serializer::sqlite(ms.schema()),
                "postgresql" => Serializer::postgresql(ms.schema()),
                "mysql" => Serializer::mysql(ms.schema()),
                _ => panic!("unknown flavor: {flavor}"),
            };
            serializer.serialize(ms.statement())
        })
        .collect()
}

fn serialize_postgresql_enum_type_change(previous: Type, next: Type) -> Vec<String> {
    let schema = |storage_ty| Schema {
        tables: vec![make_table(
            0,
            "jobs",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "job_type", storage_ty),
            ],
        )],
    };
    let from = schema(previous);
    let to = schema(next);
    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);

    serialize_migration(&stmts, "postgresql")
}

// --- PostgreSQL: CREATE TYPE before CREATE TABLE ---

#[test]
fn create_table_with_enum_postgresql() {
    let status_enum = make_enum_type("TaskStatus", &["pending", "active", "done"]);

    let from = Schema::default();
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_enum)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    // Should emit CREATE TYPE before CREATE TABLE
    assert_eq!(sql.len(), 2);
    assert_eq!(
        sql[0],
        "CREATE TYPE \"TaskStatus\" AS ENUM ('pending', 'active', 'done');"
    );
    assert!(sql[1].starts_with("CREATE TABLE \"tasks\""));
    assert!(sql[1].contains("\"status\" \"TaskStatus\" NOT NULL"));
}

#[test]
fn rename_enum_type_postgresql() {
    assert_eq!(
        serialize_postgresql_enum_type_change(
            Type::Enum(make_enum_type("jobtype", &["process"])),
            Type::Enum(make_enum_type("JobType", &["process"])),
        ),
        ["ALTER TYPE \"jobtype\" RENAME TO \"JobType\";"]
    );
}

#[test]
fn rename_enum_array_type_postgresql() {
    assert_eq!(
        serialize_postgresql_enum_type_change(
            Type::list(Type::Enum(make_enum_type("jobtype", &["process"]))),
            Type::list(Type::Enum(make_enum_type("JobType", &["process"]))),
        ),
        ["ALTER TYPE \"jobtype\" RENAME TO \"JobType\";"]
    );
}

#[test]
fn rename_enum_type_and_add_variant_postgresql() {
    assert_eq!(
        serialize_postgresql_enum_type_change(
            Type::Enum(make_enum_type("jobtype", &["process"])),
            Type::Enum(make_enum_type("JobType", &["process", "archive"])),
        ),
        [
            "ALTER TYPE \"jobtype\" RENAME TO \"JobType\";",
            "ALTER TYPE \"JobType\" ADD VALUE 'archive';",
        ]
    );
}

#[test]
fn split_shared_enum_type_postgresql() {
    let schema = |job_type, retry_type| Schema {
        tables: vec![make_table(
            0,
            "jobs",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "job_type", job_type),
                make_column(0, 2, "retry_type", retry_type),
            ],
        )],
    };
    let from = schema(
        Type::Enum(make_enum_type("jobtype", &["process"])),
        Type::Enum(make_enum_type("jobtype", &["process"])),
    );
    let to = schema(
        Type::Enum(make_enum_type("JobType", &["process"])),
        Type::Enum(make_enum_type("jobtype", &["process"])),
    );
    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);

    assert_eq!(
        serialize_migration(&stmts, "postgresql"),
        [
            "CREATE TYPE \"JobType\" AS ENUM ('process');",
            "ALTER TABLE \"jobs\" ALTER COLUMN \"job_type\" TYPE \"JobType\" USING \"job_type\"::TEXT::\"JobType\";",
        ]
    );
}

// --- PostgreSQL: ALTER TYPE ADD VALUE ---

#[test]
fn add_variant_postgresql() {
    let status_v1 = make_enum_type("status", &["pending", "active", "done"]);
    let status_v2 = make_enum_type("status", &["pending", "active", "done", "cancelled"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v1)),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v2)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    assert_eq!(sql.len(), 1);
    assert_eq!(sql[0], "ALTER TYPE \"status\" ADD VALUE 'cancelled';");
}

// --- PostgreSQL: multiple new variants ---

#[test]
fn add_multiple_variants_postgresql() {
    let status_v1 = make_enum_type("status", &["pending"]);
    let status_v2 = make_enum_type("status", &["pending", "active", "done"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v1)),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v2)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    assert_eq!(sql.len(), 2);
    assert_eq!(sql[0], "ALTER TYPE \"status\" ADD VALUE 'active';");
    assert_eq!(sql[1], "ALTER TYPE \"status\" ADD VALUE 'done';");
}

// --- Error: variant removal ---

#[test]
#[should_panic]
fn remove_variant_is_error() {
    let status_v1 = make_enum_type("status", &["pending", "active", "done"]);
    let status_v2 = make_enum_type("status", &["pending", "active"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v1)),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v2)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
}

// --- Error: variant reorder ---

#[test]
#[should_panic]
fn reorder_variant_is_error() {
    let status_v1 = make_enum_type("status", &["pending", "active", "done"]);
    let status_v2 = make_enum_type("status", &["active", "pending", "done"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v1)),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v2)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
}

// --- SQLite: CREATE TABLE with CHECK constraint ---

#[test]
fn create_table_with_enum_sqlite() {
    let status_enum = make_enum_type("status", &["pending", "active", "done"]);

    let from = Schema::default();
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_enum)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::SQLITE);
    let sql = serialize_migration(&stmts, "sqlite");

    // SQLite: no CREATE TYPE, just CREATE TABLE with CHECK
    assert_eq!(sql.len(), 1);
    assert!(sql[0].starts_with("CREATE TABLE \"tasks\""));
    assert!(sql[0].contains("CHECK (\"status\" IN ('pending', 'active', 'done'))"));
}

// --- MySQL: CREATE TABLE with inline ENUM ---

#[test]
fn create_table_with_enum_mysql() {
    let status_enum = make_enum_type("status", &["pending", "active", "done"]);

    let from = Schema::default();
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_enum)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::MYSQL);
    let sql = serialize_migration(&stmts, "mysql");

    // MySQL: no CREATE TYPE, just CREATE TABLE with inline ENUM
    assert_eq!(sql.len(), 1);
    assert!(sql[0].starts_with("CREATE TABLE `tasks`"));
    assert!(sql[0].contains("ENUM('pending', 'active', 'done')"));
}

// --- No changes = no statements ---

#[test]
fn no_enum_changes_no_statements() {
    let status = make_enum_type("status", &["pending", "active"]);

    let schema = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&schema, &schema, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    assert!(stmts.is_empty());
}

// --- Shared enum type: CREATE TYPE emitted only once ---

#[test]
fn shared_enum_type_created_once() {
    let priority = make_enum_type("priority", &["low", "medium", "high"]);

    let from = Schema::default();
    let to = Schema {
        tables: vec![
            make_table(
                0,
                "tasks",
                vec![
                    make_column(0, 0, "id", Type::Integer(8)),
                    make_column(0, 1, "priority", Type::Enum(priority.clone())),
                ],
            ),
            make_table(
                1,
                "bugs",
                vec![
                    make_column(1, 0, "id", Type::Integer(8)),
                    make_column(1, 1, "priority", Type::Enum(priority)),
                ],
            ),
        ],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    // 1 CREATE TYPE + 2 CREATE TABLE = 3 statements
    assert_eq!(sql.len(), 3);
    // CREATE TYPE must come first
    assert_eq!(
        sql[0],
        "CREATE TYPE \"priority\" AS ENUM ('low', 'medium', 'high');"
    );
    assert!(
        sql[1].starts_with("CREATE TABLE \"tasks\""),
        "got: {}",
        sql[1]
    );
    assert!(
        sql[2].starts_with("CREATE TABLE \"bugs\""),
        "got: {}",
        sql[2]
    );
}

#[test]
fn created_enum_types_keep_declaration_order_postgresql() {
    let columns = (0..16)
        .map(|i| {
            make_column(
                0,
                i + 1,
                &format!("status{i}"),
                Type::Enum(make_enum_type(&format!("Status{i}"), &["a", "b"])),
            )
        })
        .collect::<Vec<_>>();
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            std::iter::once(make_column(0, 0, "id", Type::Integer(8)))
                .chain(columns)
                .collect(),
        )],
    };

    let from = Schema::default();
    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    let expected: Vec<_> = (0..16)
        .map(|i| format!("CREATE TYPE \"Status{i}\" AS ENUM ('a', 'b');"))
        .collect();
    assert_eq!(sql[..16], expected[..]);
}

// --- PostgreSQL: enum array column (`status[]`) ---

#[test]
fn create_table_with_enum_array_postgresql() {
    let status_enum = make_enum_type("status", &["pending", "active", "done"]);

    let from = Schema::default();
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "statuses", Type::list(Type::Enum(status_enum))),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    // The enum type must be created even though it only appears as an array
    // element.
    assert_eq!(sql.len(), 2);
    assert_eq!(
        sql[0],
        "CREATE TYPE \"status\" AS ENUM ('pending', 'active', 'done');"
    );
    assert!(
        sql[1].contains("\"statuses\" \"status\"[] NOT NULL"),
        "got: {}",
        sql[1]
    );
}

// --- PostgreSQL: add variant to an enum used only by an array column ---

#[test]
fn add_variant_enum_array_postgresql() {
    let status_v1 = make_enum_type("status", &["pending", "active", "done"]);
    let status_v2 = make_enum_type("status", &["pending", "active", "done", "cancelled"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "statuses", Type::list(Type::Enum(status_v1))),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "statuses", Type::list(Type::Enum(status_v2))),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    // Variant-only change: a single ALTER TYPE, no column-level DDL.
    assert_eq!(sql.len(), 1, "got: {sql:?}");
    assert_eq!(sql[0], "ALTER TYPE \"status\" ADD VALUE 'cancelled';");
}

// --- PostgreSQL: scalar → array is a real column type change ---

#[test]
fn enum_scalar_to_array_is_column_change() {
    let status = make_enum_type("status", &["pending", "active"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status.clone())),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::list(Type::Enum(status))),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::POSTGRESQL);
    let sql = serialize_migration(&stmts, "postgresql");

    // Same enum name on both sides, but the shape changed — column DDL must
    // be emitted (not swallowed by the variant-only guard).
    assert!(
        sql.iter().any(|s| s.contains("ALTER TABLE")),
        "expected column-level DDL, got: {sql:?}"
    );
}

// --- MySQL: add variant emits ALTER TABLE MODIFY COLUMN ---

#[test]
fn add_variant_mysql() {
    let status_v1 = make_enum_type("status", &["pending", "active", "done"]);
    let status_v2 = make_enum_type("status", &["pending", "active", "done", "cancelled"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v1)),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v2)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::MYSQL);
    let sql = serialize_migration(&stmts, "mysql");

    assert_eq!(sql.len(), 1);
    // MySQL uses CHANGE COLUMN to redefine the column with updated ENUM
    assert!(
        sql[0].contains("ENUM('pending', 'active', 'done', 'cancelled')"),
        "got: {}",
        sql[0]
    );
}

// --- SQLite: add variant triggers table recreation ---

#[test]
fn add_variant_sqlite() {
    let status_v1 = make_enum_type("status", &["pending", "active", "done"]);
    let status_v2 = make_enum_type("status", &["pending", "active", "done", "cancelled"]);

    let from = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v1)),
            ],
        )],
    };
    let to = Schema {
        tables: vec![make_table(
            0,
            "tasks",
            vec![
                make_column(0, 0, "id", Type::Integer(8)),
                make_column(0, 1, "status", Type::Enum(status_v2)),
            ],
        )],
    };

    let hints = diff::RenameHints::new();
    let diff = diff::Schema::from(&from, &to, &hints);
    let stmts = MigrationStatement::from_diff(&diff, &Capability::SQLITE);
    let sql = serialize_migration(&stmts, "sqlite");

    // SQLite uses table recreation for column type changes
    // Should include: PRAGMA, CREATE TABLE (with updated CHECK), INSERT, DROP, ALTER TABLE RENAME, PRAGMA
    assert!(
        sql.len() >= 4,
        "expected table recreation sequence, got {} statements",
        sql.len()
    );
    // The new table should have the updated CHECK constraint
    let create = sql.iter().find(|s| s.starts_with("CREATE TABLE")).unwrap();
    assert!(
        create.contains("CHECK (\"status\" IN ('pending', 'active', 'done', 'cancelled'))"),
        "got: {create}"
    );
}
