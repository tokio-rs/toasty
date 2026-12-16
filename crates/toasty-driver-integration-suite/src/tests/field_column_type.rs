use crate::prelude::*;

use toasty_core::{
    driver::Operation,
    stmt::{ExprSet, InsertTarget, Statement},
};

#[driver_test(requires(native_varchar))]
pub async fn specify_constrained_string_field(test: &mut Test) -> Result<()> {
    #[derive(toasty::Model)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = varchar(5))]
        name: String,
    }

    let mut db = test.setup_db(models!(User)).await;

    let u = User::create().name("alice").exec(&mut db).await?;
    assert_eq!(u.name, "alice");

    // Creating a user with a name larger than 5 characters should fail.
    let res = User::create().name("too long").exec(&mut db).await;
    assert!(res.is_err());
    Ok(())
}

#[driver_test(requires(native_varchar))]
pub async fn specify_invalid_varchar_size(test: &mut Test) {
    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = varchar(1_000_000_000_000))]
        name: String,
    }

    let Some(max) = test.capability().storage_types.varchar else {
        return;
    };

    if max >= 1_000_000_000_000 {
        return;
    }

    // Try to setup a database with an invalid varchar size
    let err = assert_err!(test.try_setup_db(models!(User)).await);
    assert_eq!(
        err.to_string(),
        format!("unsupported feature: VARCHAR(1000000000000) exceeds database maximum of {max}")
    );
}

#[driver_test(requires(not(native_varchar)))]
pub async fn specify_varchar_ty_when_not_supported(test: &mut Test) {
    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = varchar(5))]
        name: String,
    }

    // Try to setup a database with varchar when not supported
    let err = assert_err!(test.try_setup_db(models!(User)).await);
    assert_eq!(
        err.to_string(),
        "unsupported feature: VARCHAR type is not supported by this database"
    );
}

#[driver_test(id(ID))]
pub async fn specify_uuid_as_text(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[auto]
        id: ID,

        #[column(type = text)]
        val: uuid::Uuid,
    }

    let mut db = test.setup_db(models!(Item)).await;

    for _ in 0..16 {
        let val = uuid::Uuid::new_v4();
        let val_str = val.to_string();
        let created = Item::create().val(val).exec(&mut db).await?;

        // Verify that the INSERT operation stored the UUID as a text string
        let (op, _resp) = test.log().pop();

        // Verify the operation uses the correct table and columns,
        // and the UUID value is sent as a string.
        //
        // Position: id_u64 uses Expr::Default (no param), so val is at
        // params[0]. id_uuid generates the uuid client-side, so val is at
        // params[1].
        let sql = test.capability().sql();
        let val_pos = if driver_test_cfg!(id_u64) { 0 } else { 1 };
        let val_pat = if sql {
            ArgOr::Arg(val_pos)
        } else {
            ArgOr::Value(val_str.as_str())
        };
        assert_struct!(op, Operation::Insert({
            stmt: Statement::Insert({
                target: InsertTarget::Table({
                    table: == table_id(&db, "items"),
                    columns: == columns(&db, "items", &["id", "val"]),
                }),
                source.body: ExprSet::Values({
                    rows: [=~ (Any, val_pat)],
                }),
            }),
        }));
        if sql {
            assert_struct!(op, Operation::Insert({
                params[val_pos].value: == val_str,
            }));
        }

        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, val);

        let (op, _) = test.log().pop();

        if test.capability().sql() {
            assert_struct!(op, Operation::QuerySql({
                stmt: Statement::Query(_),
            }))
        } else {
            assert_struct!(op, Operation::GetByKey(_))
        }
    }
    Ok(())
}

#[driver_test]
pub async fn specify_uuid_as_bytes(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = blob)]
        val: uuid::Uuid,
    }

    let mut db = test.setup_db(models!(Item)).await;

    for _ in 0..16 {
        let val = uuid::Uuid::new_v4();
        let created = Item::create().val(val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, val);
    }
    Ok(())
}

/// `int(N)` and `uint(N)` accept widths that have no Rust counterpart. The
/// driver must bind and read them like the next wider standard width.
#[driver_test]
pub async fn specify_non_standard_integer_widths(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = int(3))]
        small: i32,

        #[column(type = uint(3))]
        small_unsigned: u32,

        #[column(type = int(6))]
        large: i64,

        #[column(type = uint(5))]
        large_unsigned: u64,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let created = Item::create()
        .small(-8_388_608)
        .small_unsigned(16_777_215)
        .large(-140_737_488_355_328)
        .large_unsigned(1_099_511_627_775)
        .exec(&mut db)
        .await?;

    let read = Item::get_by_id(&mut db, &created.id).await?;
    assert_eq!(read.small, -8_388_608);
    assert_eq!(read.small_unsigned, 16_777_215);
    assert_eq!(read.large, -140_737_488_355_328);
    assert_eq!(read.large_unsigned, 1_099_511_627_775);
    Ok(())
}

#[driver_test]
pub async fn filter_embedded_uuid_as_text(test: &mut Test) -> Result<()> {
    #[derive(Debug, Clone, PartialEq, toasty::Embed)]
    struct Owner {
        #[column(type = text)]
        id: uuid::Uuid,

        name: String,
    }

    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,

        owner: Owner,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let owner = Owner {
        id: uuid::Uuid::new_v4(),
        name: "a".to_string(),
    };
    let item = Item::create().owner(owner.clone()).exec(&mut db).await?;
    Item::create()
        .owner(Owner {
            id: uuid::Uuid::new_v4(),
            name: "a".to_string(),
        })
        .exec(&mut db)
        .await?;

    let read = Item::filter(Item::fields().owner().eq(owner))
        .exec(&mut db)
        .await?;
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].id, item.id);
    Ok(())
}

/// `BETWEEN` compares the stored form whether the column type is the
/// driver's default for the field type or a declared one.
#[driver_test(requires(scan))]
pub async fn filter_uuid_between(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        id: i64,

        native: uuid::Uuid,

        #[column(type = text)]
        text: uuid::Uuid,
    }

    let mut db = test.setup_db(models!(Item)).await;
    let uuid = |n: i64| uuid::Uuid::from_u128(n as u128);
    for n in 0..4 {
        Item::create()
            .id(n)
            .native(uuid(n))
            .text(uuid(n))
            .exec(&mut db)
            .await?;
    }

    for field in [Item::fields().native(), Item::fields().text()] {
        let filter = field.between(uuid(1), uuid(2));
        let items = Item::filter(filter.clone()).exec(&mut db).await?;
        assert_struct!(items, #({ id: 1 }, { id: 2 }));
        let items = Item::filter(filter.not()).exec(&mut db).await?;
        assert_struct!(items, #({ id: 0 }, { id: 3 }));
    }
    Ok(())
}
