use crate::prelude::*;

/// A `Deferred` foreign key on the `belongs_to` side must not break queries
/// that load the parent's `has_one` relation (issue #1360).
#[driver_test(id(ID), requires(scan))]
pub async fn has_one_with_deferred_fk(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct A {
        #[key]
        #[auto]
        id: ID,

        #[has_one]
        b: B,
    }

    #[derive(Debug, toasty::Model)]
    struct B {
        #[key]
        #[auto]
        id: ID,

        #[index]
        a_id: toasty::Deferred<ID>,

        #[belongs_to(key = a_id, references = id)]
        a: toasty::Deferred<A>,
    }

    let mut db = t.setup_db(models!(A, B)).await;

    // Empty table: planning the query must not panic.
    let all = A::all().exec(&mut db).await?;
    assert!(all.is_empty());

    let a = A::create().b(B::create()).exec(&mut db).await?;

    let all = A::all().exec(&mut db).await?;
    assert_eq!(1, all.len());
    assert_eq!(a.id, all[0].id);

    Ok(())
}
