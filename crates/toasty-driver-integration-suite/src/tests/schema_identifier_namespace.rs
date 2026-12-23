use crate::prelude::*;

use toasty::{Db, schema::ModelSet};

fn check(result: toasty::Result<Db>, rejected: bool, identifier: &str) -> Option<Db> {
    if !rejected {
        return Some(result.expect("schema should be accepted"));
    }

    let err = result.expect_err("schema should be rejected");
    assert!(
        err.is_invalid_schema() && err.to_string().contains(identifier),
        "expected invalid_schema naming `{identifier}`, got: {err}"
    );
    None
}

/// The test harness prefixes table names but not custom index names, so these
/// tests drop the prefix to make the two names meet.
async fn setup_without_table_prefix(t: &mut Test, models: ModelSet) -> toasty::Result<Db> {
    t.try_setup_db_with(models, |builder| {
        builder.table_name_prefix("");
    })
    .await
}

/// A table and an index of one name made `CREATE INDEX` fail on PostgreSQL
/// and SQLite, where both share a namespace.
#[driver_test]
pub async fn table_name_equal_to_index_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[table = "table_and_index_named_alike"]
    struct Task {
        #[key]
        id: String,
    }

    #[derive(Debug, toasty::Model)]
    #[index(name = "table_and_index_named_alike", title)]
    struct NamespaceBug {
        #[key]
        id: String,
        title: String,
    }

    let result = setup_without_table_prefix(t, models!(Task, NamespaceBug)).await;
    let Some(mut db) = check(
        result,
        t.capability().tables_and_indices_share_namespace,
        "table_and_index_named_alike",
    ) else {
        return Ok(());
    };

    toasty::create!(NamespaceBug {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(
        NamespaceBug::filter_by_title("x")
            .exec(&mut db)
            .await?
            .len(),
        1
    );
    Ok(())
}

/// A table named like a generated index name collided with that index.
#[driver_test]
pub async fn table_name_equal_to_generated_index_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[table = "index_namespace_items_by_title"]
    struct Task {
        #[key]
        id: String,
    }

    #[derive(Debug, toasty::Model)]
    struct NamespaceItem {
        #[key]
        id: String,
        #[index]
        title: String,
    }

    let result = setup_without_table_prefix(t, models!(Task, NamespaceItem)).await;
    let Some(mut db) = check(
        result,
        t.capability().tables_and_indices_share_namespace,
        "index_namespace_items_by_title",
    ) else {
        return Ok(());
    };

    toasty::create!(NamespaceItem {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(
        NamespaceItem::filter_by_title("x")
            .exec(&mut db)
            .await?
            .len(),
        1
    );
    Ok(())
}

/// A table and an enum type of one name made `CREATE TABLE` fail on
/// PostgreSQL, where each table also creates a row type of its name.
#[driver_test]
pub async fn table_name_equal_to_enum_type_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, PartialEq, toasty::Embed)]
    #[column(type = enum("tasks"))]
    enum Priority {
        Low,
        High,
    }

    #[derive(Debug, toasty::Model)]
    struct Task {
        #[key]
        id: String,
        priority: Priority,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(result, t.capability().named_enum_types, "tasks") else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        priority: Priority::High
    })
    .exec(&mut db)
    .await?;
    assert_eq!(
        Task::get_by_id(&mut db, "a").await?.priority,
        Priority::High
    );
    Ok(())
}

/// An enum's default type name collided with a model's default table name.
#[driver_test]
pub async fn table_name_equal_to_generated_enum_type_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, PartialEq, toasty::Embed)]
    enum People {
        Few,
        Many,
    }

    #[derive(Debug, toasty::Model)]
    struct Person {
        #[key]
        id: String,
        crowd: People,
    }

    let result = t.try_setup_db(models!(Person)).await;
    let Some(mut db) = check(result, t.capability().named_enum_types, "people") else {
        return Ok(());
    };

    toasty::create!(Person {
        id: "a",
        crowd: People::Many
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Person::get_by_id(&mut db, "a").await?.crowd, People::Many);
    Ok(())
}

/// A field and an embedded field flattened to one column name, which every SQL
/// backend refused at `CREATE TABLE` and DynamoDB stored as one attribute.
#[driver_test]
pub async fn field_and_embedded_field_with_one_column_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Embed)]
    struct Address {
        city: String,
    }

    #[derive(Debug, toasty::Model)]
    struct Customer {
        #[key]
        id: String,
        address_city: String,
        address: Address,
    }

    let result = t.try_setup_db(models!(Customer)).await;
    check(result, true, "address_city");
    Ok(())
}
