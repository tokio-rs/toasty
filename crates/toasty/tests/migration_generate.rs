#![cfg(feature = "migration")]

use toasty::db::Capability;
use toasty::migration;
use toasty::schema::{db, diff};
use toasty_core::stmt;

fn round_trip_snapshot(schema: db::Schema) -> (String, migration::Snapshot) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.toml");

    migration::Snapshot::new(schema).save(&path).unwrap();

    let contents = std::fs::read_to_string(&path).unwrap();
    let snapshot = migration::Snapshot::load(path).unwrap();
    (contents, snapshot)
}

fn users_schema() -> db::Schema {
    let table_id = db::TableId(0);
    let id = db::ColumnId {
        table: table_id,
        index: 0,
    };

    db::Schema {
        tables: vec![db::Table {
            id: table_id,
            name: "users".to_string(),
            comment: None,
            columns: vec![db::Column {
                id,
                name: "id".to_string(),
                comment: None,
                ty: stmt::Type::I64,
                storage_ty: db::Type::Integer(8),
                nullable: false,
                primary_key: true,
                auto_increment: false,
                versionable: false,
            }],
            primary_key: db::PrimaryKey {
                columns: vec![id],
                index: db::IndexId {
                    table: table_id,
                    index: 0,
                },
            },
            indices: vec![],
        }],
    }
}

#[test]
fn generate_returns_none_for_empty_diff() {
    let schema = users_schema();
    let hints = diff::RenameHints::new();

    let generated = migration::generate(&Capability::SQLITE, &schema, &schema, &hints);

    assert!(generated.is_none());
}

#[test]
fn generate_returns_migration_and_next_snapshot() {
    let previous = db::Schema::default();
    let next = users_schema();
    let hints = diff::RenameHints::new();

    let generated = migration::generate(&Capability::SQLITE, &previous, &next, &hints).unwrap();

    assert_eq!(generated.snapshot.schema.tables[0].name, "users");
    let db::Migration::Sql(sql) = generated.migration;
    assert!(sql.contains("CREATE TABLE"));
    assert!(sql.contains("users"));
}

#[test]
fn snapshot_round_trips_empty_indices() {
    let (_, snapshot) = round_trip_snapshot(users_schema());

    assert!(snapshot.schema.tables[0].indices.is_empty());
}

#[test]
fn snapshot_round_trips_unconstrained_numeric() {
    let mut schema = users_schema();
    schema.tables[0].columns[0].storage_ty = db::Type::Numeric(None);

    let (contents, snapshot) = round_trip_snapshot(schema);

    assert!(contents.contains("storage_ty = { Numeric = [] }"));
    assert_eq!(
        snapshot.schema.tables[0].columns[0].storage_ty,
        db::Type::Numeric(None)
    );
}

#[test]
fn snapshot_round_trips_bounded_numeric() {
    let mut schema = users_schema();
    schema.tables[0].columns[0].storage_ty = db::Type::Numeric(Some((28, 10)));

    let (contents, snapshot) = round_trip_snapshot(schema);

    assert!(contents.contains("storage_ty = { Numeric = [28, 10] }"));
    assert_eq!(
        snapshot.schema.tables[0].columns[0].storage_ty,
        db::Type::Numeric(Some((28, 10)))
    );
}

#[test]
fn snapshot_round_trips_list_of_unconstrained_numeric() {
    let mut schema = users_schema();
    schema.tables[0].columns[0].storage_ty = db::Type::List(Box::new(db::Type::Numeric(None)));

    let (contents, snapshot) = round_trip_snapshot(schema);

    assert!(contents.contains("storage_ty = { List = { Numeric = [] } }"));
    assert_eq!(
        snapshot.schema.tables[0].columns[0].storage_ty,
        db::Type::List(Box::new(db::Type::Numeric(None)))
    );
}

mod before {
    #[derive(Debug, toasty::Embed)]
    pub enum Status {
        Active,
        Suspended,
    }

    #[derive(Debug, toasty::Model)]
    pub struct User {
        #[key]
        pub id: u64,
        #[unique]
        pub email: String,
        pub status: Status,
    }
}

mod after {
    #[derive(Debug, toasty::Embed)]
    pub enum Status {
        Active,
        Suspended,
        Deleted,
    }

    #[derive(Debug, toasty::Model)]
    pub struct User {
        #[key]
        pub id: u64,
        #[unique]
        pub email: String,
        pub status: Status,
    }
}

#[tokio::test]
async fn sqlite_table_rebuild_keeps_unique_index() {
    let mut db = toasty::Db::builder()
        .models(toasty::models!(before::User))
        .build(toasty_driver_sqlite::Sqlite::in_memory())
        .await
        .unwrap();
    let next = toasty::Db::builder()
        .models(toasty::models!(after::User))
        .build(toasty_driver_sqlite::Sqlite::in_memory())
        .await
        .unwrap();
    db.push_schema().await.unwrap();

    // Adding a variant changes the column's CHECK, which rebuilds the table.
    let generated = migration::generate(
        db.capability(),
        &db.schema().db,
        &next.schema().db,
        &diff::RenameHints::new(),
    )
    .unwrap();
    for statement in generated.migration.statements() {
        toasty::sql::statement(statement)
            .exec(&mut db)
            .await
            .unwrap();
    }

    const INSERT: &str = "INSERT INTO users (id, email, status) VALUES (?1, 'a@b.c', 'deleted')";
    toasty::sql::statement(INSERT)
        .bind(1_i64)
        .exec(&mut db)
        .await
        .unwrap();
    let err = toasty::sql::statement(INSERT)
        .bind(2_i64)
        .exec(&mut db)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("UNIQUE"), "{err}");
}
