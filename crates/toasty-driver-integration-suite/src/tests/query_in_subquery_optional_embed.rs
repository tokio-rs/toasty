//! `in_query` where a side decodes through the presence `Match` of an
//! `Option<Embed>`: the filtered path, the subquery's selected value, or
//! both. An absent embed on the filtered side does not match, and absent
//! candidates in the subquery match nothing.

use crate::prelude::*;

#[derive(Debug, toasty::Embed)]
struct Email(String);

#[derive(Debug, toasty::Embed)]
struct Address {
    city: String,
    zip: String,
}

#[derive(Debug, toasty::Model)]
struct Contact {
    #[key]
    id: i64,
    email: Option<Email>,
    address: Option<Address>,
}

#[derive(Debug, toasty::Model)]
struct Name {
    #[key]
    id: i64,
    name: String,
}

/// Contacts 1 and 2 have an email and an address, contact 3 has neither.
/// The names are `"a@x"`, `"Alton"` and `"zzz"`.
async fn setup(t: &mut Test) -> Result<toasty::Db> {
    let mut db = t.setup_db(models!(Contact, Name)).await;

    for (id, email, city) in [
        (1_i64, Some("a@x"), Some("Alton")),
        (2, Some("b@x"), Some("Boston")),
        (3, None, None),
    ] {
        toasty::create!(Contact {
            id: id,
            email: email.map(|email| Email(email.to_string())),
            address: city.map(|city| Address {
                city: city.to_string(),
                zip: "00000".to_string(),
            }),
        })
        .exec(&mut db)
        .await?;
    }

    for (id, name) in [(1_i64, "a@x"), (2, "Alton"), (3, "zzz")] {
        toasty::create!(Name {
            id: id,
            name: name.to_string(),
        })
        .exec(&mut db)
        .await?;
    }

    Ok(db)
}

fn contact_ids(contacts: Vec<Contact>) -> Vec<i64> {
    let mut ids: Vec<i64> = contacts.iter().map(|contact| contact.id).collect();
    ids.sort();
    ids
}

fn name_ids(names: Vec<Name>) -> Vec<i64> {
    let mut ids: Vec<i64> = names.iter().map(|name| name.id).collect();
    ids.sort();
    ids
}

fn email() -> toasty::stmt::Path<Contact, String> {
    Contact::fields()
        .email()
        .chain(<Email as toasty::schema::Embed>::path_field::<String>(0))
}

fn city() -> toasty::stmt::Path<Contact, String> {
    Contact::fields()
        .address()
        .chain(<Address as toasty::schema::Embed>::path_field::<String>(0))
}

/// An optional newtype in the subquery of its own column: present values
/// match, an absent one does not. `NOT IN` keeps the absent one.
#[driver_test(requires(sql))]
pub async fn in_query_optional_newtype(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await?;

    let emails = || Contact::all().select(Contact::fields().email());

    let contacts = Contact::filter(Contact::fields().email().in_query(emails()))
        .exec(&mut db)
        .await?;
    assert_eq!(contact_ids(contacts), [1, 2]);

    let contacts = Contact::filter(Contact::fields().email().in_query(emails()).not())
        .exec(&mut db)
        .await?;
    assert_eq!(contact_ids(contacts), [3]);

    Ok(())
}

/// The string inside an optional embed, an `Option<Newtype>` and an
/// `Option<Struct>`, filtered against a subquery of required strings.
#[driver_test(requires(sql))]
pub async fn in_query_on_optional_embed_field(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await?;

    let names = || Name::all().select(Name::fields().name());

    let contacts = Contact::filter(email().in_query(names()))
        .exec(&mut db)
        .await?;
    assert_eq!(contact_ids(contacts), [1]);

    let contacts = Contact::filter(email().in_query(names()).not())
        .exec(&mut db)
        .await?;
    assert_eq!(contact_ids(contacts), [2, 3]);

    let contacts = Contact::filter(city().in_query(names()))
        .exec(&mut db)
        .await?;
    assert_eq!(contact_ids(contacts), [1]);

    let contacts = Contact::filter(city().in_query(names()).not())
        .exec(&mut db)
        .await?;
    assert_eq!(contact_ids(contacts), [2, 3]);

    Ok(())
}

/// A required string filtered against a subquery selecting the string inside
/// an optional embed: absent candidates match nothing, and do not make
/// `NOT IN` exclude every row.
#[driver_test(requires(sql))]
pub async fn in_query_selecting_optional_embed_field(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await?;

    let names = Name::filter(
        Name::fields()
            .name()
            .in_query(Contact::all().select(email())),
    )
    .exec(&mut db)
    .await?;
    assert_eq!(name_ids(names), [1]);

    let names = Name::filter(
        Name::fields()
            .name()
            .in_query(Contact::all().select(email()))
            .not(),
    )
    .exec(&mut db)
    .await?;
    assert_eq!(name_ids(names), [2, 3]);

    let names = Name::filter(
        Name::fields()
            .name()
            .in_query(Contact::all().select(city())),
    )
    .exec(&mut db)
    .await?;
    assert_eq!(name_ids(names), [2]);

    let names = Name::filter(
        Name::fields()
            .name()
            .in_query(Contact::all().select(city()))
            .not(),
    )
    .exec(&mut db)
    .await?;
    assert_eq!(name_ids(names), [1, 3]);

    Ok(())
}

/// A limited subquery selecting an optional embed: the limit picks the rows
/// before absent values are dropped, so an absent first row is not replaced
/// by the next present one.
#[driver_test(requires(sql))]
pub async fn in_query_selecting_optional_embed_field_limited(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await?;

    // Ordered by id descending, the first contact is 3, which has no email.
    let last = |n| {
        Contact::all()
            .order_by(Contact::fields().id().desc())
            .limit(n)
            .select(email())
    };

    let names = Name::filter(Name::fields().name().in_query(last(2)))
        .exec(&mut db)
        .await?;
    assert_eq!(name_ids(names), [] as [i64; 0]);

    let names = Name::filter(Name::fields().name().in_query(last(3)))
        .exec(&mut db)
        .await?;
    assert_eq!(name_ids(names), [1]);

    let contacts = Contact::filter(
        Contact::fields().email().in_query(
            Contact::all()
                .order_by(Contact::fields().id().desc())
                .limit(2)
                .select(Contact::fields().email()),
        ),
    )
    .exec(&mut db)
    .await?;
    assert_eq!(contact_ids(contacts), [2]);

    Ok(())
}
