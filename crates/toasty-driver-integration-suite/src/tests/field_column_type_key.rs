//! A key field whose storage type is overridden with `#[column(type = ...)]`
//! must be converted to that storage type everywhere the key is used, not
//! only when the record is inserted.

use crate::prelude::*;

#[driver_test(requires(native_varchar))]
pub async fn uuid_as_text_key_get(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[column(type = varchar(36))]
        id: uuid::Uuid,

        val: String,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let id = uuid::Uuid::new_v4();
    Item::create().id(id).val("a").exec(&mut db).await?;

    let read = Item::get_by_id(&mut db, &id).await?;
    assert_eq!(read.id, id);
    assert_eq!(read.val, "a");

    let read = Item::filter_by_id(id).exec(&mut db).await?;
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].id, id);

    let read = Item::filter(Item::fields().id().eq(id))
        .exec(&mut db)
        .await?;
    assert_eq!(read.len(), 1);
    Ok(())
}

#[driver_test(requires(native_varchar))]
pub async fn uuid_as_text_key_update(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[column(type = varchar(36))]
        id: uuid::Uuid,

        val: String,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let id = uuid::Uuid::new_v4();
    let mut item = Item::create().id(id).val("a").exec(&mut db).await?;

    item.update().val("b").exec(&mut db).await?;
    assert_eq!(Item::get_by_id(&mut db, &id).await?.val, "b");

    Item::filter_by_id(id)
        .update()
        .val("c")
        .exec(&mut db)
        .await?;
    assert_eq!(Item::get_by_id(&mut db, &id).await?.val, "c");
    Ok(())
}

#[driver_test(requires(native_varchar))]
pub async fn uuid_as_text_key_delete(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[column(type = varchar(36))]
        id: uuid::Uuid,

        val: String,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let first = uuid::Uuid::new_v4();
    let second = uuid::Uuid::new_v4();
    let item = Item::create().id(first).val("a").exec(&mut db).await?;
    Item::create().id(second).val("b").exec(&mut db).await?;

    item.delete().exec(&mut db).await?;
    let remaining = Item::all().exec(&mut db).await?;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, second);

    Item::filter_by_id(second).delete().exec(&mut db).await?;
    assert!(Item::all().exec(&mut db).await?.is_empty());
    Ok(())
}

#[driver_test(requires(native_varchar))]
pub async fn uuid_as_text_composite_key_crud(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    #[key(user_id, id)]
    struct Item {
        user_id: i64,

        #[column(type = varchar(36))]
        id: uuid::Uuid,

        val: String,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let id = uuid::Uuid::new_v4();
    let mut item = Item::create()
        .user_id(1)
        .id(id)
        .val("a")
        .exec(&mut db)
        .await?;

    let read = Item::get_by_user_id_and_id(&mut db, 1, id).await?;
    assert_eq!(read.val, "a");

    let read = Item::filter_by_user_id(1).exec(&mut db).await?;
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].id, id);

    item.update().val("b").exec(&mut db).await?;
    assert_eq!(Item::get_by_user_id_and_id(&mut db, 1, id).await?.val, "b");

    Item::filter_by_user_id_and_id(1, id)
        .update()
        .val("c")
        .exec(&mut db)
        .await?;
    assert_eq!(Item::get_by_user_id_and_id(&mut db, 1, id).await?.val, "c");

    item.delete().exec(&mut db).await?;
    assert!(Item::all().exec(&mut db).await?.is_empty());
    Ok(())
}

#[driver_test(requires(native_varchar))]
pub async fn uuid_as_text_key_in_list_and_order(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Item {
        #[key]
        #[column(type = varchar(36))]
        id: uuid::Uuid,
    }

    let mut db = test.setup_db(models!(Item)).await;

    let mut ids: Vec<_> = (0..3).map(|_| uuid::Uuid::new_v4()).collect();
    for id in &ids {
        Item::create().id(*id).exec(&mut db).await?;
    }
    ids.sort();

    let read = Item::filter(Item::fields().id().in_list([ids[0], ids[2]]))
        .exec(&mut db)
        .await?;
    assert_eq!(read.len(), 2);

    let read = Item::filter(Item::fields().id().gt(ids[0]))
        .exec(&mut db)
        .await?;
    assert_eq!(read.len(), 2);
    assert!(read.iter().all(|item| item.id != ids[0]));
    Ok(())
}

#[driver_test(requires(native_varchar))]
pub async fn uuid_as_text_foreign_key(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        #[column(type = varchar(36))]
        id: uuid::Uuid,

        name: String,

        #[has_many]
        todos: toasty::Deferred<Vec<Todo>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Todo {
        #[key]
        #[column(type = varchar(36))]
        id: uuid::Uuid,

        #[index]
        #[column(type = varchar(36))]
        user_id: uuid::Uuid,

        #[belongs_to(key = user_id, references = id)]
        user: toasty::Deferred<User>,
    }

    let mut db = test.setup_db(models!(User, Todo)).await;

    let user = User::create()
        .id(uuid::Uuid::new_v4())
        .name("a")
        .exec(&mut db)
        .await?;
    let todo = user
        .todos()
        .create()
        .id(uuid::Uuid::new_v4())
        .exec(&mut db)
        .await?;

    let todos = user.todos().exec(&mut db).await?;
    assert_eq!(todos.len(), 1);
    assert_eq!(todos[0].id, todo.id);

    assert_eq!(todo.user().exec(&mut db).await?.id, user.id);

    let todos = Todo::filter(Todo::fields().user().name().eq("a"))
        .exec(&mut db)
        .await?;
    assert_eq!(todos.len(), 1);

    user.delete().exec(&mut db).await?;
    assert!(Todo::all().exec(&mut db).await?.is_empty());
    Ok(())
}

#[driver_test]
pub async fn foreign_key_storage_differs_from_key_is_error(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        #[column(type = text)]
        id: uuid::Uuid,

        #[has_many]
        todos: toasty::Deferred<Vec<Todo>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Todo {
        #[key]
        #[auto]
        id: uuid::Uuid,

        #[index]
        #[column(type = blob)]
        user_id: uuid::Uuid,

        #[belongs_to(key = user_id, references = id)]
        user: toasty::Deferred<User>,
    }

    let err = test
        .try_setup_db(models!(User, Todo))
        .await
        .expect_err("schema verification should reject the mismatched foreign key");

    assert!(
        err.is_invalid_schema(),
        "expected invalid_schema error, got: {err}",
    );
    let msg = err.to_string();
    assert!(
        msg.contains("user_id") && msg.contains("#[column(type = ...)]"),
        "error should name the foreign key and the fix, got: {msg}",
    );
    Ok(())
}

#[driver_test]
pub async fn foreign_key_narrower_integer_than_key_is_error(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct User {
        #[key]
        id: i64,

        #[has_many]
        todos: toasty::Deferred<Vec<Todo>>,
    }

    #[derive(Debug, toasty::Model)]
    struct Todo {
        #[key]
        id: i64,

        #[index]
        #[column(type = int(3))]
        user_id: i64,

        #[belongs_to(key = user_id, references = id)]
        user: toasty::Deferred<User>,
    }

    let err = test
        .try_setup_db(models!(User, Todo))
        .await
        .expect_err("schema verification should reject the mismatched foreign key");

    assert!(
        err.is_invalid_schema(),
        "expected invalid_schema error, got: {err}",
    );
    Ok(())
}

#[driver_test]
pub async fn embedded_foreign_key_storage_differs_from_key_is_error(test: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Person {
        #[key]
        #[column(type = text)]
        id: uuid::Uuid,
    }

    #[derive(Debug, toasty::Embed)]
    struct Membership {
        #[column(type = blob)]
        id: uuid::Uuid,

        #[belongs_to(key = id)]
        person: Person,
    }

    #[derive(Debug, toasty::Model)]
    struct Document {
        #[key]
        #[auto]
        id: uuid::Uuid,

        membership: Membership,
    }

    let err = test
        .try_setup_db(models!(Document, Person))
        .await
        .expect_err("schema verification should reject the mismatched foreign key");

    assert!(
        err.is_invalid_schema(),
        "expected invalid_schema error, got: {err}",
    );
    assert!(
        err.to_string().contains("Membership::id"),
        "error should name the embedded foreign key, got: {err}",
    );
    Ok(())
}
