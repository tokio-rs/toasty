use crate::prelude::*;

use toasty::Db;

enum Expect {
    /// Toasty rejects the schema with `invalid_schema` naming the identifier.
    Rejected,
    /// The database rejects the DDL (MySQL error 1059).
    DatabaseError,
    /// The schema works.
    Accepted,
}

/// Outcome for an over-long name: PostgreSQL truncates it, which only breaks
/// when two names become equal; MySQL refuses it; the other backends have no
/// limit.
fn over_long_name(t: &Test, collides_when_truncated: bool) -> Expect {
    let capability = t.capability();

    match capability.max_identifier_length {
        None => Expect::Accepted,
        Some(_) if !capability.truncates_long_identifiers => Expect::DatabaseError,
        Some(_) if collides_when_truncated => Expect::Rejected,
        Some(_) => Expect::Accepted,
    }
}

/// Outcome for two over-long enum type names sharing a prefix: only a backend
/// with named enum types sends them to the database.
fn over_long_enum_type_names_sharing_a_prefix(t: &Test) -> Expect {
    let capability = t.capability();

    if capability.named_enum_types && capability.truncates_long_identifiers {
        Expect::Rejected
    } else {
        Expect::Accepted
    }
}

fn check(result: toasty::Result<Db>, expect: Expect, identifier: &str) -> Option<Db> {
    match expect {
        Expect::Accepted => Some(result.expect("schema should be accepted")),
        Expect::DatabaseError => {
            result.expect_err("database should reject the schema");
            None
        }
        Expect::Rejected => {
            let err = result.expect_err("schema should be rejected");
            assert!(
                err.is_invalid_schema() && err.to_string().contains(identifier),
                "expected invalid_schema naming `{identifier}`, got: {err}"
            );
            None
        }
    }
}

/// PostgreSQL truncated a `CREATE TYPE` name past 63 bytes, so the driver's
/// lookup of the type by its declared name panicked.
#[driver_test]
pub async fn long_enum_type_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, PartialEq, toasty::Embed)]
    #[column(type = enum("enum_type_name_well_past_the_sixty_three_byte_postgresql_type_limit"))]
    enum Priority {
        Low,
        High,
    }

    #[derive(Debug, toasty::Model)]
    struct Task {
        #[key]
        #[auto]
        id: uuid::Uuid,
        priority: Priority,
    }

    let mut db = t.setup_db(models!(Task)).await;

    let task = toasty::create!(Task {
        priority: Priority::High
    })
    .exec(&mut db)
    .await?;
    assert_eq!(
        Task::get_by_id(&mut db, &task.id).await?.priority,
        Priority::High
    );
    Ok(())
}

/// Two enum type names sharing their first 63 bytes collided on PostgreSQL
/// after truncation.
#[driver_test]
pub async fn long_enum_type_names_sharing_a_prefix(t: &mut Test) -> Result<()> {
    #[derive(Debug, PartialEq, toasty::Embed)]
    #[column(type = enum("enum_type_name_sharing_its_first_sixty_three_bytes_with_another_a"))]
    enum Priority {
        Low,
        High,
    }

    #[derive(Debug, PartialEq, toasty::Embed)]
    #[column(type = enum("enum_type_name_sharing_its_first_sixty_three_bytes_with_another_b"))]
    enum Severity {
        Minor,
        Major,
    }

    #[derive(Debug, toasty::Model)]
    struct Task {
        #[key]
        #[auto]
        id: uuid::Uuid,
        priority: Priority,
        severity: Severity,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(
        result,
        over_long_enum_type_names_sharing_a_prefix(t),
        "enum_type_name_sharing_its_first_sixty_three_bytes_with_another_",
    ) else {
        return Ok(());
    };

    let task = toasty::create!(Task {
        priority: Priority::High,
        severity: Severity::Major,
    })
    .exec(&mut db)
    .await?;
    assert_eq!(
        Task::get_by_id(&mut db, &task.id).await?.severity,
        Severity::Major
    );
    Ok(())
}

#[driver_test]
pub async fn long_table_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[table = "table_name_well_past_the_postgresql_and_mysql_identifier_length_limits"]
    struct Task {
        #[key]
        id: String,
        title: String,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(
        result,
        over_long_name(t, false),
        "table_name_well_past_the_postgresql_and_mysql_identifier_length_limits",
    ) else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::get_by_id(&mut db, "a").await?.title, "x");
    Ok(())
}

/// Two table names sharing their first 63 bytes collided on PostgreSQL after
/// truncation.
#[driver_test]
pub async fn long_table_names_sharing_a_prefix(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[table = "table_name_sharing_its_first_sixty_three_bytes_with_another_one_a"]
    struct Task {
        #[key]
        id: String,
        title: String,
    }

    #[derive(Debug, toasty::Model)]
    #[table = "table_name_sharing_its_first_sixty_three_bytes_with_another_one_b"]
    struct Bug {
        #[key]
        id: String,
        summary: String,
    }

    let result = t.try_setup_db(models!(Task, Bug)).await;
    let Some(mut db) = check(
        result,
        over_long_name(t, true),
        "table_name_sharing_its_first_sixty_three_bytes_with_another_one_",
    ) else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    toasty::create!(Bug {
        id: "a",
        summary: "y"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::get_by_id(&mut db, "a").await?.title, "x");
    assert_eq!(Bug::get_by_id(&mut db, "a").await?.summary, "y");
    Ok(())
}

#[driver_test]
pub async fn long_column_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Task {
        #[key]
        id: String,
        #[column("column_name_well_past_the_postgresql_and_mysql_identifier_length_limits")]
        title: String,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(
        result,
        over_long_name(t, false),
        "column_name_well_past_the_postgresql_and_mysql_identifier_length_limits",
    ) else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::get_by_id(&mut db, "a").await?.title, "x");
    Ok(())
}

/// Two column names sharing their first 63 bytes collided on PostgreSQL after
/// truncation.
#[driver_test]
pub async fn long_column_names_sharing_a_prefix(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Task {
        #[key]
        id: String,
        #[column("column_name_sharing_its_first_sixty_three_bytes_with_another_one_a")]
        a: String,
        #[column("column_name_sharing_its_first_sixty_three_bytes_with_another_one_b")]
        b: String,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(
        result,
        over_long_name(t, true),
        "column_name_sharing_its_first_sixty_three_bytes_with_another_one_a",
    ) else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        a: "x",
        b: "y"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::get_by_id(&mut db, "a").await?.b, "y");
    Ok(())
}

#[driver_test]
pub async fn long_custom_index_name(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[index(
        name = "index_name_well_past_the_postgresql_and_mysql_identifier_length_limits",
        title
    )]
    struct Task {
        #[key]
        id: String,
        title: String,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(
        result,
        over_long_name(t, false),
        "index_name_well_past_the_postgresql_and_mysql_identifier_length_limits",
    ) else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::filter_by_title("x").exec(&mut db).await?.len(), 1);
    Ok(())
}

/// Two index names sharing their first 63 bytes collided on PostgreSQL after
/// truncation.
#[driver_test]
pub async fn long_custom_index_names_sharing_a_prefix(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[index(
        name = "index_name_sharing_its_first_sixty_three_bytes_with_another_one_a",
        title
    )]
    #[index(
        name = "index_name_sharing_its_first_sixty_three_bytes_with_another_one_b",
        body
    )]
    struct Task {
        #[key]
        id: String,
        title: String,
        body: String,
    }

    let result = t.try_setup_db(models!(Task)).await;
    let Some(mut db) = check(
        result,
        over_long_name(t, true),
        "index_name_sharing_its_first_sixty_three_bytes_with_another_one_",
    ) else {
        return Ok(());
    };

    toasty::create!(Task {
        id: "a",
        title: "x",
        body: "y"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::filter_by_body("y").exec(&mut db).await?.len(), 1);
    Ok(())
}

/// A 63-byte name is within every backend's limit.
#[driver_test]
pub async fn column_name_at_the_postgresql_limit(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Task {
        #[key]
        id: String,
        #[column("column_name_exactly_sixty_three_bytes_long_on_every_backend_xyz")]
        title: String,
    }

    let mut db = t.setup_db(models!(Task)).await;
    toasty::create!(Task {
        id: "a",
        title: "x"
    })
    .exec(&mut db)
    .await?;
    assert_eq!(Task::get_by_id(&mut db, "a").await?.title, "x");
    Ok(())
}
