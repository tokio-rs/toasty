//! Predicates whose subject walks a relation (`child.parent.field <op> ...`).
//! Every predicate form filters by the related row, the same way `eq` does;
//! through an optional relation, an absent related row makes the value absent
//! for `is_some()`/`is_none()`.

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

/// Through an optional `belongs_to`, a value reached through an absent
/// relation is absent: a row without a related row matches `is_none()` and
/// not `is_some()`, so the two partition the rows and `is_none().not()`
/// matches the same rows as `is_some()`. An explicit negation of another
/// predicate also matches such a row.
#[driver_test(requires(sql))]
pub async fn relation_path_is_some_is_none_optional(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Club {
        #[key]
        #[auto]
        id: uuid::Uuid,

        motto: Option<String>,

        #[has_many]
        teams: toasty::Deferred<Vec<Team>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Team {
        #[key]
        #[auto]
        id: uuid::Uuid,

        motto: Option<String>,

        #[index]
        club_id: Option<uuid::Uuid>,

        #[belongs_to(key = club_id, references = id)]
        club: toasty::Deferred<Option<Club>>,

        #[has_many]
        players: toasty::Deferred<Vec<Player>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Player {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,

        #[index]
        team_id: Option<uuid::Uuid>,

        #[belongs_to(key = team_id, references = id)]
        team: toasty::Deferred<Option<Team>>,
    }

    async fn names(db: &mut toasty::Db, filter: toasty::stmt::Expr<bool>) -> Result<Vec<String>> {
        let mut names: Vec<String> = Player::filter(filter)
            .exec(db)
            .await?
            .into_iter()
            .map(|player| player.name)
            .collect();
        names.sort();
        Ok(names)
    }

    let mut db = t.setup_db(models!(Club, Team, Player)).await;

    // | player   | team motto | club motto |
    // |----------|------------|------------|
    // | p-motto  | "go"       | "up"       |
    // | p-plain  | None       | None       |
    // | p-orphan | "solo"     | (no club)  |
    // | p-free   | (no team)  | (no team)  |
    let loud = toasty::create!(Club { motto: "up" }).exec(&mut db).await?;
    let quiet = toasty::create!(Club {}).exec(&mut db).await?;
    let motto = toasty::create!(Team {
        motto: "go",
        club: &loud,
    })
    .exec(&mut db)
    .await?;
    let plain = toasty::create!(Team { club: &quiet }).exec(&mut db).await?;
    let orphan = toasty::create!(Team { motto: "solo" })
        .exec(&mut db)
        .await?;
    for (name, team) in [
        ("p-motto", &motto),
        ("p-plain", &plain),
        ("p-orphan", &orphan),
    ] {
        toasty::create!(Player {
            name: name,
            team: team,
        })
        .exec(&mut db)
        .await?;
    }
    toasty::create!(Player { name: "p-free" })
        .exec(&mut db)
        .await?;

    let team_motto = || Player::fields().team().motto();

    let found = names(&mut db, team_motto().is_some()).await?;
    assert_eq!(found, ["p-motto", "p-orphan"]);

    let found = names(&mut db, team_motto().is_none()).await?;
    assert_eq!(found, ["p-free", "p-plain"]);

    let found = names(&mut db, team_motto().is_none().not()).await?;
    assert_eq!(found, ["p-motto", "p-orphan"]);

    let found = names(&mut db, team_motto().is_some().not()).await?;
    assert_eq!(found, ["p-free", "p-plain"]);

    // An explicit negation of another predicate keeps the absent team.
    let found = names(&mut db, team_motto().eq("go").not()).await?;
    assert_eq!(found, ["p-free", "p-orphan", "p-plain"]);

    let club_motto = || Player::fields().team().club().motto();

    let found = names(&mut db, club_motto().is_some()).await?;
    assert_eq!(found, ["p-motto"]);

    let found = names(&mut db, club_motto().is_none()).await?;
    assert_eq!(found, ["p-free", "p-orphan", "p-plain"]);

    let found = names(&mut db, club_motto().is_none().not()).await?;
    assert_eq!(found, ["p-motto"]);

    Ok(())
}

/// Through an optional `has_one`, as through an optional `belongs_to`, a
/// row without a related row matches `is_none()` and not `is_some()`.
#[driver_test(requires(sql))]
pub async fn relation_path_is_some_is_none_has_one(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        name: String,

        #[has_one]
        profile: toasty::Deferred<Option<Profile>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Profile {
        #[key]
        #[auto]
        id: uuid::Uuid,

        bio: Option<String>,

        #[unique]
        user_id: uuid::Uuid,

        #[belongs_to(key = user_id, references = id)]
        user: toasty::Deferred<User>,
    }

    async fn names(db: &mut toasty::Db, filter: toasty::stmt::Expr<bool>) -> Result<Vec<String>> {
        let mut names: Vec<String> = User::filter(filter)
            .exec(db)
            .await?
            .into_iter()
            .map(|user| user.name)
            .collect();
        names.sort();
        Ok(names)
    }

    let mut db = t.setup_db(models!(User, Profile)).await;

    User::create()
        .name("u-bio")
        .profile(Profile::create().bio("hi"))
        .exec(&mut db)
        .await?;
    User::create()
        .name("u-blank")
        .profile(Profile::create())
        .exec(&mut db)
        .await?;
    User::create().name("u-none").exec(&mut db).await?;

    let bio = || User::fields().profile().bio();

    let found = names(&mut db, bio().is_some()).await?;
    assert_eq!(found, ["u-bio"]);

    let found = names(&mut db, bio().is_none()).await?;
    assert_eq!(found, ["u-blank", "u-none"]);

    let found = names(&mut db, bio().is_none().not()).await?;
    assert_eq!(found, ["u-bio"]);

    Ok(())
}

/// Through an optional `belongs_to` inside an embedded type, as through a
/// direct one, a row without a related row matches `is_none()` and an
/// explicit negation, and not `is_some()`.
#[driver_test(requires(sql))]
pub async fn relation_path_is_some_is_none_embedded(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Author {
        #[key]
        #[auto]
        id: uuid::Uuid,

        nick: Option<String>,
    }

    #[derive(Debug, toasty::Embed)]
    struct Attribution {
        author_id: Option<uuid::Uuid>,

        #[belongs_to(key = author_id)]
        author: Option<Author>,
    }

    #[derive(Debug, toasty::Model)]
    struct Post {
        #[key]
        #[auto]
        id: uuid::Uuid,

        title: String,

        attribution: Attribution,
    }

    async fn titles(db: &mut toasty::Db, filter: toasty::stmt::Expr<bool>) -> Result<Vec<String>> {
        let mut titles: Vec<String> = Post::filter(filter)
            .exec(db)
            .await?
            .into_iter()
            .map(|post| post.title)
            .collect();
        titles.sort();
        Ok(titles)
    }

    let mut db = t.setup_db(models!(Author, Post)).await;

    let named = toasty::create!(Author { nick: "n" }).exec(&mut db).await?;
    let plain = toasty::create!(Author {}).exec(&mut db).await?;
    for (title, author) in [
        ("named", Some(named)),
        ("plain", Some(plain)),
        ("free", None),
    ] {
        toasty::create!(Post {
            title: title,
            attribution: Attribution {
                author_id: author.as_ref().map(|author| author.id),
                author,
            },
        })
        .exec(&mut db)
        .await?;
    }

    let nick = || Post::fields().attribution().author().nick();

    let found = titles(&mut db, nick().is_some()).await?;
    assert_eq!(found, ["named"]);

    let found = titles(&mut db, nick().is_none()).await?;
    assert_eq!(found, ["free", "plain"]);

    let found = titles(&mut db, nick().is_none().not()).await?;
    assert_eq!(found, ["named"]);

    let found = titles(&mut db, nick().eq("n").not()).await?;
    assert_eq!(found, ["free", "plain"]);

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
