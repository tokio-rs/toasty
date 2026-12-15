//! Predicates whose subject walks a `belongs_to` relation
//! (`child.parent.field <op> ...`). Every predicate form filters by the
//! related row, the same way `eq` does.

use crate::prelude::*;

#[derive(Debug, PartialEq, toasty::Embed)]
enum Kind {
    Alpha,
    Beta,
    Gamma,
}

#[derive(Debug, toasty::Model)]
struct Grand {
    #[key]
    #[auto]
    id: uuid::Uuid,

    name: String,

    #[has_many]
    parents: toasty::Deferred<Vec<Parent>>,
}

#[derive(Debug, toasty::Model)]
struct Parent {
    #[key]
    #[auto]
    id: uuid::Uuid,

    name: String,
    rank: i64,
    kind: Kind,
    opt_kind: Option<Kind>,
    nick: Option<String>,

    #[index]
    grand_id: uuid::Uuid,

    #[belongs_to(key = grand_id, references = id)]
    grand: toasty::Deferred<Grand>,

    #[has_many]
    children: toasty::Deferred<Vec<Child>>,
}

#[derive(Debug, toasty::Model)]
struct Child {
    #[key]
    #[auto]
    id: uuid::Uuid,

    title: String,

    #[index]
    parent_id: uuid::Uuid,

    #[belongs_to(key = parent_id, references = id)]
    parent: toasty::Deferred<Parent>,
}

/// Three parents (one per grand) with one child each:
///
/// | child | parent | rank | kind  | opt_kind | nick   | grand |
/// |-------|--------|------|-------|----------|--------|-------|
/// | c-a   | alpha  | 1    | Alpha | Alpha    | "al"   | g-1   |
/// | c-b   | beta   | 2    | Beta  | None     | None   | g-2   |
/// | c-g   | gamma  | 3    | Gamma | Gamma    | "gam"  | g-3   |
async fn setup(t: &mut Test) -> toasty::Db {
    let mut db = t.setup_db(models!(Grand, Parent, Child)).await;

    let rows = [
        (
            "c-a",
            "alpha",
            1,
            Kind::Alpha,
            Some(Kind::Alpha),
            Some("al"),
            "g-1",
        ),
        ("c-b", "beta", 2, Kind::Beta, None, None, "g-2"),
        (
            "c-g",
            "gamma",
            3,
            Kind::Gamma,
            Some(Kind::Gamma),
            Some("gam"),
            "g-3",
        ),
    ];

    for (title, name, rank, kind, opt_kind, nick, grand) in rows {
        let grand = toasty::create!(Grand { name: grand })
            .exec(&mut db)
            .await
            .unwrap();
        let parent = toasty::create!(Parent {
            name: name,
            rank: rank,
            kind: kind,
            opt_kind: opt_kind,
            nick: nick.map(str::to_string),
            grand: &grand,
        })
        .exec(&mut db)
        .await
        .unwrap();
        toasty::create!(Child {
            title: title,
            parent: &parent,
        })
        .exec(&mut db)
        .await
        .unwrap();
    }

    db
}

/// The titles of the children `filter` returns, sorted.
async fn titles(db: &mut toasty::Db, filter: toasty::stmt::Expr<bool>) -> Result<Vec<String>> {
    let mut titles: Vec<String> = Child::filter(filter)
        .exec(db)
        .await?
        .into_iter()
        .map(|child| child.title)
        .collect();
    titles.sort();
    Ok(titles)
}

#[driver_test(requires(sql))]
pub async fn relation_path_in_list(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let found = titles(
        &mut db,
        Child::fields()
            .parent()
            .kind()
            .in_list([Kind::Alpha, Kind::Gamma]),
    )
    .await?;
    assert_eq!(found, ["c-a", "c-g"]);

    let found = titles(
        &mut db,
        Child::fields().parent().name().in_list(["beta", "nobody"]),
    )
    .await?;
    assert_eq!(found, ["c-b"]);

    let found = titles(
        &mut db,
        Child::fields().parent().name().in_list(["beta"]).not(),
    )
    .await?;
    assert_eq!(found, ["c-a", "c-g"]);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn relation_path_is_some_is_none(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let found = titles(&mut db, Child::fields().parent().opt_kind().is_some()).await?;
    assert_eq!(found, ["c-a", "c-g"]);

    let found = titles(&mut db, Child::fields().parent().opt_kind().is_none()).await?;
    assert_eq!(found, ["c-b"]);

    let found = titles(&mut db, Child::fields().parent().nick().is_some()).await?;
    assert_eq!(found, ["c-a", "c-g"]);

    let found = titles(&mut db, Child::fields().parent().nick().is_none()).await?;
    assert_eq!(found, ["c-b"]);

    let found = titles(&mut db, Child::fields().parent().nick().is_none().not()).await?;
    assert_eq!(found, ["c-a", "c-g"]);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn relation_path_in_query(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let found = titles(
        &mut db,
        Child::fields().parent().name().in_query(
            Parent::filter(Parent::fields().rank().ge(2)).select(Parent::fields().name()),
        ),
    )
    .await?;
    assert_eq!(found, ["c-b", "c-g"]);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn relation_path_string_match(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let found = titles(&mut db, Child::fields().parent().name().like("%a")).await?;
    assert_eq!(found, ["c-a", "c-b", "c-g"]);

    let found = titles(&mut db, Child::fields().parent().name().like("b%")).await?;
    assert_eq!(found, ["c-b"]);

    let found = titles(&mut db, Child::fields().parent().name().starts_with("g")).await?;
    assert_eq!(found, ["c-g"]);

    let found = titles(&mut db, Child::fields().parent().nick().starts_with("ga")).await?;
    assert_eq!(found, ["c-g"]);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn relation_path_comparisons(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let found = titles(&mut db, Child::fields().parent().name().eq("beta")).await?;
    assert_eq!(found, ["c-b"]);

    let found = titles(&mut db, Child::fields().parent().name().ne("beta")).await?;
    assert_eq!(found, ["c-a", "c-g"]);

    let found = titles(&mut db, Child::fields().parent().kind().ne(Kind::Beta)).await?;
    assert_eq!(found, ["c-a", "c-g"]);

    let found = titles(&mut db, Child::fields().parent().rank().gt(1)).await?;
    assert_eq!(found, ["c-b", "c-g"]);

    let found = titles(&mut db, Child::fields().parent().rank().lt(3)).await?;
    assert_eq!(found, ["c-a", "c-b"]);

    let found = titles(&mut db, Child::fields().parent().rank().between(2, 3)).await?;
    assert_eq!(found, ["c-b", "c-g"]);

    Ok(())
}

#[driver_test(requires(sql))]
pub async fn relation_path_two_hops(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let found = titles(&mut db, Child::fields().parent().grand().name().eq("g-2")).await?;
    assert_eq!(found, ["c-b"]);

    let found = titles(
        &mut db,
        Child::fields()
            .parent()
            .grand()
            .name()
            .in_list(["g-1", "g-3"]),
    )
    .await?;
    assert_eq!(found, ["c-a", "c-g"]);

    let found = titles(
        &mut db,
        Child::fields().parent().grand().name().starts_with("g-3"),
    )
    .await?;
    assert_eq!(found, ["c-g"]);

    let found = titles(&mut db, Child::fields().parent().grand().name().ne("g-1")).await?;
    assert_eq!(found, ["c-b", "c-g"]);

    let found = titles(
        &mut db,
        Child::fields()
            .parent()
            .grand()
            .name()
            .in_list(["g-1"])
            .not(),
    )
    .await?;
    assert_eq!(found, ["c-b", "c-g"]);

    Ok(())
}
