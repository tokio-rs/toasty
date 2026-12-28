use crate::prelude::*;

use toasty_core::{
    driver::{Operation, operation::Transaction},
    stmt::{Expr, ExprReference, ExprSet, Returning, Statement},
};

/// The columns a parent query loads only so its included relations can
/// reference them are selected in the order the model declares the
/// relations, whatever order they were included in, not in the per-process
/// hash order of the planner's back-reference map.
#[driver_test(id(ID), requires(sql))]
pub async fn include_selects_back_ref_columns_in_field_order(t: &mut Test) -> Result<()> {
    #[derive(Debug, toasty::Model)]
    struct Parent {
        #[key]
        #[auto]
        id: ID,
    }

    // Deferred foreign keys are left out of the returning clause, so each
    // include adds its key to the select list as a back reference.
    #[derive(Debug, toasty::Model)]
    struct Child {
        #[key]
        #[auto]
        id: ID,

        p0_id: toasty::Deferred<ID>,
        #[belongs_to(key = p0_id, references = id)]
        p0: toasty::Deferred<Parent>,

        p1_id: toasty::Deferred<ID>,
        #[belongs_to(key = p1_id, references = id)]
        p1: toasty::Deferred<Parent>,

        p2_id: toasty::Deferred<ID>,
        #[belongs_to(key = p2_id, references = id)]
        p2: toasty::Deferred<Parent>,

        p3_id: toasty::Deferred<ID>,
        #[belongs_to(key = p3_id, references = id)]
        p3: toasty::Deferred<Parent>,

        p4_id: toasty::Deferred<ID>,
        #[belongs_to(key = p4_id, references = id)]
        p4: toasty::Deferred<Parent>,

        p5_id: toasty::Deferred<ID>,
        #[belongs_to(key = p5_id, references = id)]
        p5: toasty::Deferred<Parent>,

        p6_id: toasty::Deferred<ID>,
        #[belongs_to(key = p6_id, references = id)]
        p6: toasty::Deferred<Parent>,

        p7_id: toasty::Deferred<ID>,
        #[belongs_to(key = p7_id, references = id)]
        p7: toasty::Deferred<Parent>,

        p8_id: toasty::Deferred<ID>,
        #[belongs_to(key = p8_id, references = id)]
        p8: toasty::Deferred<Parent>,

        p9_id: toasty::Deferred<ID>,
        #[belongs_to(key = p9_id, references = id)]
        p9: toasty::Deferred<Parent>,

        p10_id: toasty::Deferred<ID>,
        #[belongs_to(key = p10_id, references = id)]
        p10: toasty::Deferred<Parent>,

        p11_id: toasty::Deferred<ID>,
        #[belongs_to(key = p11_id, references = id)]
        p11: toasty::Deferred<Parent>,

        p12_id: toasty::Deferred<ID>,
        #[belongs_to(key = p12_id, references = id)]
        p12: toasty::Deferred<Parent>,

        p13_id: toasty::Deferred<ID>,
        #[belongs_to(key = p13_id, references = id)]
        p13: toasty::Deferred<Parent>,

        p14_id: toasty::Deferred<ID>,
        #[belongs_to(key = p14_id, references = id)]
        p14: toasty::Deferred<Parent>,

        p15_id: toasty::Deferred<ID>,
        #[belongs_to(key = p15_id, references = id)]
        p15: toasty::Deferred<Parent>,
    }

    let mut db = t.setup_db(models!(Parent, Child)).await;

    t.log().clear();
    Child::all()
        .include(Child::fields().p15())
        .include(Child::fields().p14())
        .include(Child::fields().p13())
        .include(Child::fields().p12())
        .include(Child::fields().p11())
        .include(Child::fields().p10())
        .include(Child::fields().p9())
        .include(Child::fields().p8())
        .include(Child::fields().p7())
        .include(Child::fields().p6())
        .include(Child::fields().p5())
        .include(Child::fields().p4())
        .include(Child::fields().p3())
        .include(Child::fields().p2())
        .include(Child::fields().p1())
        .include(Child::fields().p0())
        .exec(&mut db)
        .await?;

    assert!(matches!(
        t.log().pop_op(),
        Operation::Transaction(Transaction::Start { .. })
    ));
    let Operation::QuerySql(query) = t.log().pop_op() else {
        panic!("expected the child query first");
    };
    let Statement::Query(query) = query.stmt else {
        panic!("expected a query statement");
    };
    let ExprSet::Select(select) = query.body else {
        panic!("expected a select body");
    };
    let Returning::Project(Expr::Record(record)) = select.returning else {
        panic!("expected a projected record");
    };
    let columns: Vec<_> = record
        .fields
        .iter()
        .map(|field| match field {
            Expr::Reference(ExprReference::Column(column)) => column.column,
            other => panic!("expected a column reference, got {other:?}"),
        })
        .collect();

    assert_eq!(columns, (0..=16).collect::<Vec<_>>());

    Ok(())
}
