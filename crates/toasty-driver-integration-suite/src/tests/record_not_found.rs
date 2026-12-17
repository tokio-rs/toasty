use crate::prelude::*;

#[driver_test(scenario(crate::scenarios::two_models))]
pub async fn not_found(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let err = User::all().get(&mut db).await.unwrap_err();
    assert!(
        err.is_record_not_found() | err.is_unsupported_feature(),
        "expected RecordNotFound or UnsupportedFeature, got: {err}"
    );

    // Create and immediately delete to get a known-missing ID
    let user = toasty::create!(User { name: "hello" })
        .exec(&mut db)
        .await?;
    let gone_id = user.id;
    user.delete().exec(&mut db).await?;

    let err = User::filter_by_id(gone_id).get(&mut db).await.unwrap_err();
    assert!(
        err.is_record_not_found(),
        "expected RecordNotFound, got: {err}"
    );

    let err = User::get_by_id(&mut db, gone_id).await.unwrap_err();
    assert!(
        err.is_record_not_found(),
        "expected RecordNotFound, got: {err}"
    );
    Ok(())
}

/// Updating an instance whose row was deleted elsewhere returns
/// `RecordNotFound`. Regression test for #1298: the empty UPDATE result used
/// to reach `Value::into_sparse_record` and panic.
#[driver_test(requires(sql), scenario(crate::scenarios::two_models))]
pub async fn instance_update_after_delete(t: &mut Test) -> Result<()> {
    let mut db = setup(t).await;

    let mut user = toasty::create!(User { name: "hello" })
        .exec(&mut db)
        .await?;
    User::filter_by_id(user.id).delete().exec(&mut db).await?;

    let err = user.update().name("bye").exec(&mut db).await.unwrap_err();
    assert!(
        err.is_record_not_found(),
        "expected RecordNotFound, got: {err}"
    );
    Ok(())
}
