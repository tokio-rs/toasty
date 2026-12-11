//! A `#[has_many]` / `#[has_one]` without `pair` finds its `#[belongs_to]`
//! back-reference by target type, so the belongs_to field does not have to
//! be named after the parent model.

use crate::prelude::*;

#[driver_test]
pub async fn has_many_pairs_with_differently_named_belongs_to(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[has_many]
        messages: toasty::Deferred<Vec<Message>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Channel {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[has_many]
        messages: toasty::Deferred<Vec<Message>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Message {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[index]
        author_id: uuid::Uuid,

        #[belongs_to]
        author: toasty::Deferred<User>,

        #[index]
        channel_id: uuid::Uuid,

        #[belongs_to]
        channel: toasty::Deferred<Channel>,

        body: String,
    }

    let mut db = test.setup_db(models!(User, Channel, Message)).await;

    let user = User::create().exec(&mut db).await?;
    let general = Channel::create().exec(&mut db).await?;
    let random = Channel::create().exec(&mut db).await?;

    let hello = user
        .messages()
        .create()
        .channel(&general)
        .body("hello")
        .exec(&mut db)
        .await?;
    let other = random
        .messages()
        .create()
        .author(&user)
        .body("other")
        .exec(&mut db)
        .await?;

    assert_eq!(hello.author_id, user.id);
    assert_eq!(other.channel_id, random.id);

    let mut by_user: Vec<_> = user
        .messages()
        .exec(&mut db)
        .await?
        .into_iter()
        .map(|m| m.body)
        .collect();
    by_user.sort();
    assert_eq!(by_user, ["hello", "other"]);

    let in_general = general.messages().exec(&mut db).await?;
    assert_eq!(in_general.len(), 1);
    assert_eq!(in_general[0].id, hello.id);

    Ok(())
}

#[driver_test]
pub async fn has_one_pairs_with_differently_named_belongs_to(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[has_one]
        profile: toasty::Deferred<Option<Profile>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Profile {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[unique]
        owner_id: uuid::Uuid,

        #[belongs_to]
        owner: toasty::Deferred<User>,

        bio: String,
    }

    let mut db = test.setup_db(models!(User, Profile)).await;

    let user = User::create().exec(&mut db).await?;
    let profile = Profile::create()
        .owner(&user)
        .bio("hi")
        .exec(&mut db)
        .await?;

    let found = user.profile().exec(&mut db).await?.unwrap();
    assert_eq!(found.id, profile.id);
    assert_eq!(found.bio, "hi");

    Ok(())
}
