//! Ordered comparisons on an `Option` field follow Rust's rules: `None`
//! orders before every present value, also under negation.

use crate::prelude::*;

#[derive(Debug, toasty::Model)]
struct Reading {
    #[key]
    name: String,

    value: Option<i64>,

    cap: Option<i64>,
}

async fn setup_readings(test: &mut Test) -> Result<toasty::Db> {
    let mut db = test.setup_db(models!(Reading)).await;
    toasty::create!(Reading::[
        { name: "one", value: 1, cap: 2 },
        { name: "none", cap: 1 },
        { name: "three", value: 3 },
        { name: "neither" },
    ])
    .exec(&mut db)
    .await?;
    Ok(db)
}

async fn names(db: &mut toasty::Db, filter: toasty::stmt::Expr<bool>) -> Result<Vec<String>> {
    let mut names: Vec<_> = Reading::filter(filter)
        .exec(db)
        .await?
        .into_iter()
        .map(|reading| reading.name)
        .collect();
    names.sort();
    Ok(names)
}

#[driver_test(requires(scan))]
pub async fn filter_option_ordered_against_present(test: &mut Test) -> Result<()> {
    let mut db = setup_readings(test).await?;
    let value = || Reading::fields().value();

    assert_eq!(names(&mut db, value().gt(2)).await?, ["three"]);
    assert_eq!(
        names(&mut db, value().gt(2).not()).await?,
        ["neither", "none", "one"]
    );
    assert_eq!(
        names(&mut db, value().le(2)).await?,
        ["neither", "none", "one"]
    );
    assert_eq!(
        names(&mut db, value().lt(3)).await?,
        ["neither", "none", "one"]
    );
    assert_eq!(
        names(&mut db, value().ge(3).not()).await?,
        ["neither", "none", "one"]
    );
    assert_eq!(names(&mut db, value().ge(1)).await?, ["one", "three"]);
    assert_eq!(names(&mut db, value().lt(1).not()).await?, ["one", "three"]);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn filter_option_ordered_against_option_field(test: &mut Test) -> Result<()> {
    let mut db = setup_readings(test).await?;
    let value = || Reading::fields().value();
    let cap = || Reading::fields().cap();

    assert_eq!(names(&mut db, value().lt(cap())).await?, ["none", "one"]);
    assert_eq!(
        names(&mut db, value().le(cap())).await?,
        ["neither", "none", "one"]
    );
    assert_eq!(names(&mut db, value().gt(cap())).await?, ["three"]);
    assert_eq!(
        names(&mut db, value().ge(cap()).not()).await?,
        ["none", "one"]
    );

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn filter_option_between_option_fields(test: &mut Test) -> Result<()> {
    let mut db = setup_readings(test).await?;
    let value = || Reading::fields().value();
    let cap = || Reading::fields().cap();

    for (filter, within, outside) in [
        (
            value().between(cap(), Some(3)),
            vec!["neither", "three"],
            vec!["none", "one"],
        ),
        (
            value().between(Some(1), cap()),
            vec!["one"],
            vec!["neither", "none", "three"],
        ),
        (
            value().between(cap(), cap()),
            vec!["neither"],
            vec!["none", "one", "three"],
        ),
    ] {
        assert_eq!(names(&mut db, filter.clone()).await?, within);
        assert_eq!(names(&mut db, filter.not()).await?, outside);
    }

    Ok(())
}
