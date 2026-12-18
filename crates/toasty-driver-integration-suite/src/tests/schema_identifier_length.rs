use crate::prelude::*;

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
