use toasty::db::Capability;
use toasty_core::{schema::db, stmt};

#[test]
fn migration_generate_with_decimal_model_writes_snapshot() {
    #[derive(Debug, toasty::Model)]
    #[table(comment = "Weighted records")]
    struct SomeModel {
        #[key]
        #[auto]
        id: u64,

        #[column(comment = "Measured weight")]
        weight: rust_decimal::Decimal,
    }

    let mut builder = toasty::Db::builder();
    builder.models(toasty::models!(SomeModel));
    let app_schema = builder.build_app_schema().unwrap();

    let schema = toasty_core::schema::Builder::new()
        .table_name_prefix("svc_")
        .build(app_schema, &Capability::POSTGRESQL)
        .unwrap();

    let generated = toasty::migration::generate_with_options(
        &Capability::POSTGRESQL,
        &db::Schema::default(),
        &schema.db,
        &Default::default(),
        toasty::migration::GenerateOptions::new().schema_comments(true),
    )
    .expect("schema differs from empty; expected a migration");

    let db::Migration::Sql(sql) = &generated.migration;
    assert!(sql.contains("CREATE TABLE \"svc_some_models\""), "{sql}");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("0000_snapshot.toml");
    generated.snapshot.save(&path).unwrap();

    let snapshot = toasty::migration::Snapshot::load(&path).unwrap();
    let weight = snapshot.schema.tables[0]
        .columns
        .iter()
        .find(|column| column.name == "weight")
        .unwrap();
    assert_eq!(weight.ty, stmt::Type::Decimal);
    assert_eq!(weight.storage_ty, db::Type::Numeric(None));
    assert_eq!(
        snapshot.schema.tables[0].comment.as_deref(),
        Some("Weighted records")
    );
    assert_eq!(weight.comment.as_deref(), Some("Measured weight"));
}

#[test]
fn disabled_schema_comments_carry_managed_comments_forward() {
    #[derive(Debug, toasty::Model)]
    #[table(comment = "Current declaration")]
    struct SomeModel {
        #[key]
        #[auto]
        id: u64,

        #[column(comment = "Current field declaration")]
        weight: rust_decimal::Decimal,
    }

    let mut builder = toasty::Db::builder();
    builder.models(toasty::models!(SomeModel));
    let app_schema = builder.build_app_schema().unwrap();
    let schema = toasty_core::schema::Builder::new()
        .build(app_schema, &Capability::POSTGRESQL)
        .unwrap();

    let mut previous = schema.db.clone();
    previous.tables[0].comment = Some("Managed table comment".to_string());
    previous.tables[0].columns[1].comment = Some("Managed column comment".to_string());

    let mut next = schema.db.clone();
    next.tables[0].columns[1].storage_ty = db::Type::Numeric(Some((28, 10)));

    let generated = toasty::migration::generate_with_options(
        &Capability::POSTGRESQL,
        &previous,
        &next,
        &Default::default(),
        toasty::migration::GenerateOptions::new(),
    )
    .unwrap();

    assert_eq!(
        generated.snapshot.schema.tables[0].comment.as_deref(),
        Some("Managed table comment")
    );
    assert_eq!(
        generated.snapshot.schema.tables[0].columns[1]
            .comment
            .as_deref(),
        Some("Managed column comment")
    );
}
