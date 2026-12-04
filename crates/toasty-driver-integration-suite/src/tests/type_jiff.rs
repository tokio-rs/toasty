use crate::prelude::*;

use toasty_core::{
    driver::Operation,
    stmt::{ExprSet, InsertTarget, Statement, Value},
};

#[driver_test(id(ID))]
pub async fn ty_timestamp(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: ID,
        val: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let ts = Timestamp::from_second(946684800)?; // 2000-01-01T00:00:00Z

    test.log().clear();

    let created = Item::create().val(ts).exec(&mut db).await?;

    // Verify the INSERT encodes the timestamp correctly for the driver.
    // Native timestamp drivers send the value as-is; non-native drivers
    // (SQLite, DynamoDB) encode it as a fixed-precision ISO 8601 text string.
    let (op, _) = test.log().pop();

    let expected_val = if test.capability().native_timestamp {
        Value::Timestamp(ts)
    } else {
        Value::String(format!("{ts:.9}"))
    };

    // Position: id_u64 uses Expr::Default (no param), so val is at
    // params[0]. id_uuid adds the uuid at params[0], shifting val to params[1].
    let sql = test.capability().sql();
    let val_pos = if driver_test_cfg!(id_u64) { 0 } else { 1 };
    let val_pat = if sql {
        ArgOr::Arg(val_pos)
    } else {
        ArgOr::Value(expected_val.clone())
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
            params[val_pos].value: == expected_val,
        }));
    }

    // Verify round-trip with more values
    let read = Item::get_by_id(&mut db, &created.id).await?;
    assert_eq!(read.val, ts);

    let more_values = vec![
        Timestamp::from_second(1609459200)?, // 2021-01-01T00:00:00Z
        Timestamp::from_second(1735689600)?, // 2025-01-01T00:00:00Z
    ];
    for val in &more_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test]
pub async fn ty_zoned(test: &mut Test) -> Result<(), BoxError> {
    use jiff::ZonedDateTime;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        val: ZonedDateTime,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        "2000-01-01T00:00:00+00:00[UTC]".parse::<ZonedDateTime>()?,
        "2021-06-15T14:30:00-04:00[America/New_York]".parse::<ZonedDateTime>()?,
        "2025-12-31T23:59:59+09:00[Asia/Tokyo]".parse::<ZonedDateTime>()?,
        "1970-01-01T00:00:00+00:00[UTC]".parse::<ZonedDateTime>()?,
        "2024-11-03T01:30:00-04:00[America/New_York]".parse::<ZonedDateTime>()?, // Before DST fall-back
    ];

    for val in &test_values {
        let created = Item::create().val(val.clone()).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test]
pub async fn ty_date(test: &mut Test) -> Result<()> {
    use jiff::civil::Date;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        val: Date,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        Date::constant(2000, 1, 1),
        Date::constant(2021, 6, 15),
        Date::constant(2025, 12, 31),
        Date::constant(1970, 1, 1),
        Date::constant(1900, 2, 28),
        Date::constant(2024, 2, 29), // Leap year
        Date::constant(9999, 12, 31),
        Date::constant(1, 1, 1),
    ];

    for val in &test_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test]
pub async fn ty_time(test: &mut Test) -> Result<()> {
    use jiff::civil::Time;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        val: Time,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        Time::constant(0, 0, 0, 0),
        Time::constant(12, 0, 0, 0),
        Time::constant(23, 59, 59, 999_999_000), // Microsecond precision
        Time::constant(9, 30, 15, 0),
        Time::constant(14, 45, 30, 500_000_000),
        Time::constant(6, 0, 0, 123_456_000), // Microsecond precision
    ];

    for val in &test_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test]
pub async fn ty_datetime(test: &mut Test) -> Result<()> {
    use jiff::civil::DateTime;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        val: DateTime,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        DateTime::constant(2000, 1, 1, 0, 0, 0, 0),
        DateTime::constant(2021, 6, 15, 14, 30, 0, 0),
        DateTime::constant(2025, 12, 31, 23, 59, 59, 999_999_000), // Microsecond precision
        DateTime::constant(1970, 1, 1, 0, 0, 0, 0),
        DateTime::constant(1900, 2, 28, 12, 0, 0, 0),
        DateTime::constant(2024, 2, 29, 6, 30, 15, 123_456_000), // Leap year - Microsecond precision
        DateTime::constant(2099, 12, 31, 23, 59, 59, 0),
        DateTime::constant(1901, 1, 1, 0, 0, 0, 0),
    ];

    for val in &test_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test(requires(native_timestamp))]
pub async fn ty_timestamp_precision_2(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[column(type = timestamp(2))]
        val: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    // Test value with nanosecond precision
    let original = Timestamp::from_second(946684800)?
        .checked_add(jiff::Span::new().nanoseconds(123_456_789))?;

    // Expected value truncated to 2 decimal places (centiseconds = 10ms precision)
    // 123_456_789 ns -> 120_000_000 ns (truncated to centiseconds)
    let expected = Timestamp::from_second(946684800)?
        .checked_add(jiff::Span::new().nanoseconds(120_000_000))?;

    let created = Item::create().val(original).exec(&mut db).await?;
    let read = Item::get_by_id(&mut db, &created.id).await?;

    assert_eq!(
        read.val, expected,
        "Precision truncation failed: original={}, read={}, expected={}",
        original, read.val, expected
    );
    Ok(())
}

#[driver_test(requires(native_time))]
pub async fn ty_time_precision_2(test: &mut Test) -> Result<()> {
    use jiff::civil::Time;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[column(type = time(2))]
        val: Time,
    }

    let mut db = test.setup_db(models!(Item)).await;

    // Test value with nanosecond precision
    let original = Time::constant(14, 30, 45, 123_456_789);

    // Expected value truncated to 2 decimal places (centiseconds = 10ms precision)
    // 123_456_789 ns -> 120_000_000 ns
    let expected = Time::constant(14, 30, 45, 120_000_000);

    let created = Item::create().val(original).exec(&mut db).await?;
    let read = Item::get_by_id(&mut db, &created.id).await?;

    assert_eq!(
        read.val, expected,
        "Precision truncation failed: original={}, read={}, expected={}",
        original, read.val, expected
    );
    Ok(())
}

#[driver_test(requires(native_datetime))]
pub async fn ty_datetime_precision_2(test: &mut Test) -> Result<()> {
    use jiff::civil::DateTime;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[column(type = datetime(2))]
        val: DateTime,
    }

    let mut db = test.setup_db(models!(Item)).await;

    // Test value with nanosecond precision
    let original = DateTime::constant(2024, 6, 15, 14, 30, 45, 123_456_789);

    // Expected value truncated to 2 decimal places (centiseconds = 10ms precision)
    // 123_456_789 ns -> 120_000_000 ns
    let expected = DateTime::constant(2024, 6, 15, 14, 30, 45, 120_000_000);

    let created = Item::create().val(original).exec(&mut db).await?;
    let read = Item::get_by_id(&mut db, &created.id).await?;

    assert_eq!(
        read.val, expected,
        "Precision truncation failed: original={}, read={}, expected={}",
        original, read.val, expected
    );
    Ok(())
}

#[driver_test(id(ID))]
pub async fn ty_timestamp_as_text(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: ID,
        #[column(type = text)]
        val: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let ts = Timestamp::from_second(946684800)?; // 2000-01-01T00:00:00Z
    let ts_text = format!("{ts:.9}");

    test.log().clear();

    let created = Item::create().val(ts).exec(&mut db).await?;

    // Verify the INSERT encodes the timestamp as a fixed-precision text string.
    // The #[column(type = text)] forces text encoding on all drivers.
    let (op, _) = test.log().pop();
    let sql = test.capability().sql();
    let val_pos = if driver_test_cfg!(id_u64) { 0 } else { 1 };
    let val_pat = if sql {
        ArgOr::Arg(val_pos)
    } else {
        ArgOr::Value(ts_text.as_str())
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
            params[val_pos].value: == ts_text,
        }));
    }

    // Verify round-trip
    let read = Item::get_by_id(&mut db, &created.id).await?;
    assert_eq!(read.val, ts);

    Ok(())
}

#[driver_test]
pub async fn ty_date_as_text(test: &mut Test) -> Result<()> {
    use jiff::civil::Date;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[column(type = text)]
        val: Date,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        Date::constant(2000, 1, 1),
        Date::constant(2021, 6, 15),
        Date::constant(2025, 12, 31),
    ];

    for val in &test_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test]
pub async fn ty_time_as_text(test: &mut Test) -> Result<()> {
    use jiff::civil::Time;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[column(type = text)]
        val: Time,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        Time::constant(0, 0, 0, 0),
        Time::constant(12, 0, 0, 0),
        Time::constant(23, 59, 59, 999_999_000), // Microsecond precision
        Time::constant(9, 30, 15, 0),
    ];

    for val in &test_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test]
pub async fn ty_datetime_as_text(test: &mut Test) -> Result<()> {
    use jiff::civil::DateTime;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[column(type = text)]
        val: DateTime,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = vec![
        DateTime::constant(2000, 1, 1, 0, 0, 0, 0),
        DateTime::constant(2021, 6, 15, 14, 30, 0, 0),
        DateTime::constant(2025, 12, 31, 23, 59, 59, 999_999_000), // Microsecond precision
    ];

    for val in &test_values {
        let created = Item::create().val(*val).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {}", val);
    }
    Ok(())
}

#[driver_test(requires(sql))]
pub async fn order_by_timestamp(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = text)]
        val: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let timestamps = vec![
        Timestamp::from_second(1609459200)?, // 2021-01-01
        Timestamp::from_second(946684800)?,  // 2000-01-01
        Timestamp::from_second(1735689600)?, // 2025-01-01
    ];

    for val in &timestamps {
        Item::create().val(*val).exec(&mut db).await?;
    }

    let asc: Vec<_> = Item::all()
        .order_by(Item::fields().val().asc())
        .exec(&mut db)
        .await?;

    assert_eq!(asc.len(), 3);
    assert!(asc[0].val < asc[1].val);
    assert!(asc[1].val < asc[2].val);

    let desc: Vec<_> = Item::all()
        .order_by(Item::fields().val().desc())
        .exec(&mut db)
        .await?;

    assert_eq!(desc.len(), 3);
    assert!(desc[0].val > desc[1].val);
    assert!(desc[1].val > desc[2].val);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn latest_by_timestamp(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[column(type = text)]
        val: Timestamp,
    }

    let mut db = test.setup_db(models!(Item)).await;

    toasty::create!(Item::[
        { val: Timestamp::from_second(1609459200)? }, // 2021-01-01
        { val: Timestamp::from_second(946684800)? },  // 2000-01-01
        { val: Timestamp::from_second(1735689600)? }, // 2025-01-01
    ])
    .exec(&mut db)
    .await?;

    let latest: Vec<_> = Item::all()
        .latest_by(Item::fields().val())
        .exec(&mut db)
        .await?;

    assert_eq!(latest.len(), 3);
    assert!(latest[0].val > latest[1].val);
    assert!(latest[1].val > latest[2].val);
    Ok(())
}

#[driver_test]
pub async fn filter_by_timestamp(test: &mut Test) -> Result<(), BoxError> {
    use jiff::Timestamp;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Event {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[index]
        at: Timestamp,
        name: String,
    }

    let mut db = test.setup_db(models!(Event)).await;

    let ts1 = Timestamp::from_second(946684800)?; // 2000-01-01T00:00:00Z
    let ts2 = Timestamp::from_second(1609459200)?; // 2021-01-01T00:00:00Z
    let ts3 = Timestamp::from_second(1735689600)?; // 2025-01-01T00:00:00Z

    Event::create().at(ts1).name("a").exec(&mut db).await?;
    Event::create().at(ts2).name("b").exec(&mut db).await?;
    Event::create().at(ts3).name("c").exec(&mut db).await?;

    let results = Event::filter_by_at(ts2).exec(&mut db).await?;
    assert_struct!(results, [{ name: "b", at: == ts2 }]);

    // No match
    let results = Event::filter_by_at(Timestamp::from_second(0)?)
        .exec(&mut db)
        .await?;
    assert!(results.is_empty());

    Ok(())
}

#[driver_test]
pub async fn ty_time_zone(test: &mut Test) -> Result<(), BoxError> {
    use jiff::tz::{self, TimeZone};

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        val: TimeZone,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let test_values = [
        TimeZone::get("America/New_York")?,
        TimeZone::get("Asia/Tokyo")?,
        TimeZone::UTC,
        TimeZone::fixed(tz::offset(-5)),
        TimeZone::posix("EST5EDT,M3.2.0,M11.1.0")?,
        TimeZone::unknown(),
    ];

    for val in &test_values {
        let created = toasty::create!(Item { val }).exec(&mut db).await?;
        let read = Item::get_by_id(&mut db, &created.id).await?;
        assert_eq!(read.val, *val, "Round-trip failed for: {val:?}");
    }
    Ok(())
}

/// A time zone in each field position — primary key, plain, and optional —
/// through create, read, and update.
#[driver_test]
pub async fn time_zone_key_optional_and_update(test: &mut Test) -> Result<(), BoxError> {
    use jiff::tz::TimeZone;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct ZoneConfig {
        #[key]
        zone: TimeZone,
        display: TimeZone,
        fallback: Option<TimeZone>,
    }

    let mut db = test.setup_db(models!(ZoneConfig)).await;

    let tokyo = TimeZone::get("Asia/Tokyo")?;
    let amsterdam = TimeZone::get("Europe/Amsterdam")?;

    let mut config = toasty::create!(ZoneConfig {
        zone: &tokyo,
        display: &tokyo
    })
    .exec(&mut db)
    .await?;

    let read = ZoneConfig::get_by_zone(&mut db, &tokyo).await?;
    assert_struct!(read, { display: == tokyo, fallback: None });

    config
        .update()
        .display(&amsterdam)
        .fallback(&amsterdam)
        .exec(&mut db)
        .await?;

    let read = ZoneConfig::get_by_zone(&mut db, &tokyo).await?;
    assert_struct!(read, { display: == amsterdam, fallback: Some(== amsterdam) });

    Ok(())
}

/// Printing a zone canonicalizes its IANA identifier, so a zone resolved from
/// a differently-cased name stores and reads back as the canonical one.
#[driver_test]
pub async fn ty_time_zone_canonicalized(test: &mut Test) -> Result<(), BoxError> {
    use jiff::tz::TimeZone;

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        #[auto]
        id: uuid::Uuid,
        val: TimeZone,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let created = toasty::create!(Item {
        val: TimeZone::get("america/NEW_YORK")?
    })
    .exec(&mut db)
    .await?;

    let read = Item::get_by_id(&mut db, &created.id).await?;
    assert_eq!(read.val.iana_name(), Some("America/New_York"));

    Ok(())
}

#[driver_test]
pub async fn filter_by_time_zone(test: &mut Test) -> Result<(), BoxError> {
    use jiff::tz::{self, TimeZone};

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,
        #[index]
        time_zone: TimeZone,
        name: String,
    }

    let mut db = test.setup_db(models!(User)).await;

    let amsterdam = TimeZone::get("Europe/Amsterdam")?;
    let tokyo = TimeZone::get("Asia/Tokyo")?;

    User::create()
        .time_zone(&amsterdam)
        .name("ada")
        .exec(&mut db)
        .await?;
    User::create()
        .time_zone(&tokyo)
        .name("kenji")
        .exec(&mut db)
        .await?;

    let results = User::filter_by_time_zone(&tokyo).exec(&mut db).await?;
    assert_struct!(results, [{ name: "kenji" }]);

    // A fixed offset never matches a named zone, even at the same offset.
    let results = User::filter_by_time_zone(tz::offset(1).to_time_zone())
        .exec(&mut db)
        .await?;
    assert!(results.is_empty());

    Ok(())
}
