//! Tests for `lower::lift_in_subquery::lift_in_subquery`.
//!
//! Migrated from `simplify::tests::lift_in_subquery` when the rewrite
//! moved out of simplify and into the lowering walk.

use crate as toasty;
use crate::engine::lower::lift_in_subquery::{
    LiftInSubquery, lift_in_subquery, try_lift_relation_path_predicate,
};
use crate::schema::Model;
use toasty_core::{
    driver::Capability,
    schema::{
        Builder, app,
        app::{FieldId, ModelId},
    },
    stmt::{
        self, Expr, ExprBinaryOp, ExprContext, ExprInSubquery, Projection, Query, Returning, Value,
    },
};

#[allow(dead_code)]
#[derive(toasty::Model)]
struct User {
    #[key]
    id: i64,

    name: String,

    #[has_many]
    posts: toasty::Deferred<Vec<Post>>,
}

#[allow(dead_code)]
#[derive(toasty::Model)]
struct Post {
    #[key]
    id: i64,

    #[index]
    user_id: i64,

    #[belongs_to(key = user_id, references = id)]
    user: toasty::Deferred<User>,
}

/// A model with an optional `belongs_to`, whose foreign key is nullable.
#[allow(dead_code)]
#[derive(toasty::Model)]
struct Note {
    #[key]
    id: i64,

    #[index]
    user_id: Option<i64>,

    #[belongs_to(key = user_id, references = id)]
    user: toasty::Deferred<Option<User>>,
}

/// Schema with `User` and `Post` models in a `HasMany`/`BelongsTo`
/// relationship.
struct UserPostSchema {
    schema: toasty_core::Schema,
    user_model: ModelId,
    user_id: FieldId,
    user_name: FieldId,
    user_posts: FieldId,
    post_model: ModelId,
    post_id: FieldId,
    post_user: FieldId,
    post_user_id: FieldId,
}

impl UserPostSchema {
    fn new() -> Self {
        let app_schema = app::Schema::from_macro([User::schema(), Post::schema()])
            .expect("schema should build from macro");

        let schema = Builder::new()
            .build(app_schema, &Capability::SQLITE)
            .expect("schema should build");

        let user_model = User::id();
        let post_model = Post::id();

        let field = |model, name| {
            schema
                .app
                .model(model)
                .as_root_unwrap()
                .field_by_name(name)
                .unwrap()
                .id
        };

        Self {
            user_id: field(user_model, "id"),
            user_name: field(user_model, "name"),
            user_posts: field(user_model, "posts"),
            post_id: field(post_model, "id"),
            post_user: field(post_model, "user"),
            post_user_id: field(post_model, "user_id"),
            schema,
            user_model,
            post_model,
        }
    }
}

#[test]
fn belongs_to_lifts_fk_constraint_to_direct_eq() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);

    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    // `lift_in_subquery(user, select(User, eq(id, 42))) → eq(user_id, 42)`
    let expr = Expr::ref_self_field(s.post_user);
    let filter = Expr::eq(
        Expr::ref_self_field(s.user_id),
        Expr::Value(Value::from(42i64)),
    );
    let query = Query::new_select(s.user_model, filter);

    let result = lift_in_subquery(&scoped_cx, &expr, &query);

    assert!(result.is_some());
    let lifted = result.unwrap();
    let Expr::BinaryOp(ExprBinaryOp { op, lhs, rhs }) = lifted else {
        panic!("expected result to be an `Expr::BinaryOp`");
    };
    assert!(op.is_eq());
    assert!(matches!(
        *lhs,
        Expr::Reference(stmt::ExprReference::Field { index: 1, .. })
    ));
    assert!(matches!(*rhs, Expr::Value(Value::I64(42))));
}

#[test]
fn belongs_to_preserves_limit_and_offset() {
    let s = UserPostSchema::new();
    let source: stmt::Source = s.post_model.into();
    let cx = ExprContext::new(&s.schema);
    let cx = cx.scope(&source);
    let mut query = Query::new_select(
        s.user_model,
        Expr::eq(Expr::ref_self_field(s.user_id), 42i64),
    );
    query.limit = Some(stmt::Limit::Offset(stmt::LimitOffset {
        limit: 1i64.into(),
        offset: Some(1i64.into()),
    }));

    let lifted = lift_in_subquery(&cx, &Expr::ref_self_field(s.post_user), &query).unwrap();
    let Expr::InSubquery(lifted) = lifted else {
        panic!("a direct comparison would discard the offset");
    };
    assert_eq!(lifted.query.limit, query.limit);
}

/// `Project(Ref(BelongsTo), [HasIdx])` paired across a shared PK fuses into a
/// single `outer_fk IN (SELECT inner_fk FROM target WHERE …)` — the
/// intermediate routing model (`User` here) is skipped.
///
/// Input AST for `Post.user.posts IN (SELECT FROM Post WHERE id == 42)`:
///   - LHS: `Project(Ref(Post.user), [User.posts_idx])`
///   - RHS: `SELECT FROM Post WHERE Post.id == 42`
///
/// Expected fused output:
///   `Post.user_id IN (SELECT Post.user_id FROM Post WHERE Post.id == 42)`.
#[test]
fn belongs_to_has_many_fuses_to_direct_fk() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::project(
        Expr::ref_self_field(s.post_user),
        Projection::single(s.user_posts.index),
    );
    let inner_filter = Expr::eq(
        Expr::ref_self_field(s.post_id),
        Expr::Value(Value::from(42i64)),
    );
    let query = Query::new_select(s.post_model, inner_filter);

    let lifted = lift_in_subquery(&scoped_cx, &expr, &query).expect("lift to succeed");

    let Expr::InSubquery(ExprInSubquery {
        expr: lhs,
        query: fused,
        ..
    }) = lifted
    else {
        panic!("expected InSubquery, got {lifted:?}");
    };

    // Outer LHS is the FK column on Post (no projection through a relation).
    assert!(matches!(
        *lhs,
        Expr::Reference(stmt::ExprReference::Field { nesting: 0, index })
            if index == s.post_user_id.index
    ));

    let select = fused.body.as_select_unwrap();

    // No routing through User: the fused subquery scans Post directly.
    assert_eq!(select.source.model_id_unwrap(), s.post_model);

    // Projects the FK column (Post.user_id), not Post's PK.
    let Returning::Project(returning) = &select.returning else {
        panic!("expected Returning::Project, got {:?}", select.returning);
    };
    let Expr::Reference(stmt::ExprReference::Field {
        index: ret_index, ..
    }) = returning
    else {
        panic!("expected single-column field projection, got {returning:?}");
    };
    assert_eq!(*ret_index, s.post_user_id.index);

    // The inner filter passes through unchanged: `Post.id == 42`.
    let Some(Expr::BinaryOp(ExprBinaryOp { op, lhs, rhs })) = &select.filter.expr else {
        panic!("expected BinaryOp filter, got {:?}", select.filter.expr);
    };
    assert!(op.is_eq());
    assert!(matches!(
        **lhs,
        Expr::Reference(stmt::ExprReference::Field { index, .. })
            if index == s.post_id.index
    ));
    assert!(matches!(**rhs, Expr::Value(Value::I64(42))));
}

/// `Project` with a non-relation base bails (no lift, no panic) — the lift is
/// only meaningful when the path passes through a relation field.
#[test]
fn project_with_non_relation_base_returns_none() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    // `Project(Ref(Post.id), [0])` — projecting through a scalar PK field, not
    // a relation. The lift can't re-root this; it must return None.
    let expr = Expr::project(Expr::ref_self_field(s.post_id), Projection::single(0));
    let query = Query::new_select(
        s.post_model,
        Expr::eq(
            Expr::ref_self_field(s.post_id),
            Expr::Value(Value::from(1i64)),
        ),
    );

    assert!(lift_in_subquery(&scoped_cx, &expr, &query).is_none());
}

/// `Post.user.name > "M"` cannot move onto `Post.user_id`. The comparison
/// stays in the subquery: `user_id IN (SELECT id FROM user WHERE name > "M")`.
#[test]
fn belongs_to_ordering_on_non_key_stays_in_subquery() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::gt(
        Expr::project(
            Expr::ref_self_field(s.post_user),
            Projection::single(s.user_name.index),
        ),
        "M",
    );

    let lifted = try_lift_relation_path_predicate(&scoped_cx, &expr).expect("lift to succeed");
    assert_ordering_kept_in_subquery(
        &s,
        &lifted,
        s.user_name.index,
        stmt::BinaryOp::Gt,
        Value::String("M".to_string()),
    );
}

/// `Post.user.id > 5` is an ordering comparison on the key itself. It is not
/// rewritten as `Post.user_id > 5`: the predicate stays on the subquery so a
/// `LIMIT` or a second comparison against the same key is preserved.
#[test]
fn belongs_to_ordering_on_key_stays_in_subquery() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::gt(
        Expr::project(
            Expr::ref_self_field(s.post_user),
            Projection::single(s.user_id.index),
        ),
        5i64,
    );

    let lifted = try_lift_relation_path_predicate(&scoped_cx, &expr).expect("lift to succeed");
    assert_ordering_kept_in_subquery(
        &s,
        &lifted,
        s.user_id.index,
        stmt::BinaryOp::Gt,
        Value::I64(5),
    );
}

/// The lifted form is `post.user_id IN (SELECT user.id FROM user WHERE <field> <op> <value>)`.
fn assert_ordering_kept_in_subquery(
    s: &UserPostSchema,
    lifted: &Expr,
    filter_field: usize,
    op: stmt::BinaryOp,
    value: Value,
) {
    let Expr::InSubquery(ExprInSubquery {
        expr: lhs,
        query,
        negated,
        relation_key,
    }) = lifted
    else {
        panic!("expected InSubquery, got {lifted:?}");
    };

    assert!(!negated);
    assert!(*relation_key);
    assert!(matches!(
        &**lhs,
        Expr::Reference(stmt::ExprReference::Field { nesting: 0, index })
            if *index == s.post_user_id.index
    ));

    let select = query.body.as_select_unwrap();
    assert_eq!(select.source.model_id_unwrap(), s.user_model);
    assert!(query.limit.is_none());

    let Returning::Project(returning) = &select.returning else {
        panic!("expected Returning::Project, got {:?}", select.returning);
    };
    assert!(matches!(
        returning,
        Expr::Reference(stmt::ExprReference::Field { index, .. }) if *index == s.user_id.index
    ));

    let Some(Expr::BinaryOp(ExprBinaryOp {
        op: filter_op,
        lhs: filter_lhs,
        rhs: filter_rhs,
    })) = &select.filter.expr
    else {
        panic!(
            "expected the ordering predicate to remain, got {:?}",
            select.filter.expr
        );
    };
    assert_eq!(*filter_op, op);
    assert!(matches!(
        &**filter_lhs,
        Expr::Reference(stmt::ExprReference::Field { index, .. }) if *index == filter_field
    ));
    assert_eq!(**filter_rhs, Expr::Value(value));
}

/// `Post.user.name IN ("a", "b")` moves into the subquery like a comparison:
/// `user_id IN (SELECT id FROM user WHERE name IN ("a", "b"))`. Left in place,
/// the relation path would lower to `NULL` and the filter would match no row.
#[test]
fn belongs_to_in_list_moves_into_subquery() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let list = Expr::list(["a", "b"]);
    let expr = Expr::in_list(
        Expr::project(
            Expr::ref_self_field(s.post_user),
            Projection::single(s.user_name.index),
        ),
        list.clone(),
    );

    let lifted = try_lift_relation_path_predicate(&scoped_cx, &expr).expect("lift to succeed");
    let filter = lifted_user_filter(&s, &lifted);
    assert_eq!(
        filter,
        Expr::in_list(Expr::ref_self_field(s.user_name), list)
    );
}

/// A non-normalized `Post.user.name IS NOT NULL` keeps its subject's
/// re-rooted form and its other fields:
/// `user_id IN (SELECT id FROM user WHERE name IS NOT NULL)`.
#[test]
fn belongs_to_is_not_null_moves_into_subquery() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::is_not_null(Expr::project(
        Expr::ref_self_field(s.post_user),
        Projection::single(s.user_name.index),
    ));

    let lifted = try_lift_relation_path_predicate(&scoped_cx, &expr).expect("lift to succeed");
    let filter = lifted_user_filter(&s, &lifted);
    assert_eq!(filter, Expr::is_not_null(Expr::ref_self_field(s.user_name)));
}

/// A plain `Post.user.name IS NULL` is left to `LiftInSubquery`, which lifts
/// it as the negation of `IS NOT NULL` outside the null-key guard.
#[test]
fn belongs_to_is_null_is_not_lifted_alone() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::is_null(Expr::project(
        Expr::ref_self_field(s.post_user),
        Projection::single(s.user_name.index),
    ));
    assert!(try_lift_relation_path_predicate(&scoped_cx, &expr).is_none());
}

/// `NOT (Post.user IS NULL)` tests the foreign key itself, not a value on the
/// related row, so it is not lifted into a subquery.
#[test]
fn not_is_null_at_relation_is_not_lifted() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::not(Expr::is_null(Expr::ref_self_field(s.post_user)));
    assert!(try_lift_relation_path_predicate(&scoped_cx, &expr).is_none());
}

/// `NOT (Post.user.name IS NULL)`, the normalized `IS NOT NULL`, moves into
/// the subquery whole: `user_id IN (SELECT id FROM user WHERE NOT (name IS
/// NULL))`. Lifting only the inner check would leave the `NOT` outside the
/// membership and match posts without a user.
#[test]
fn belongs_to_not_is_null_moves_into_subquery_whole() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::not(Expr::is_null(Expr::project(
        Expr::ref_self_field(s.post_user),
        Projection::single(s.user_name.index),
    )));

    let lifted = try_lift_relation_path_predicate(&scoped_cx, &expr).expect("lift to succeed");
    let filter = lifted_user_filter(&s, &lifted);
    assert_eq!(
        filter,
        Expr::not(Expr::is_null(Expr::ref_self_field(s.user_name)))
    );
}

/// Any other `NOT` is left for the visitor to descend into, so the negation
/// stays outside the lifted membership.
#[test]
fn belongs_to_not_in_list_is_not_lifted_whole() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::not(Expr::in_list(
        Expr::project(
            Expr::ref_self_field(s.post_user),
            Projection::single(s.user_name.index),
        ),
        Expr::list(["a"]),
    ));
    assert!(try_lift_relation_path_predicate(&scoped_cx, &expr).is_none());
}

/// `Note.user.name IS NULL` through an optional `belongs_to` lifts as the
/// negation of the guarded `IS NOT NULL` membership, so a note without a user
/// matches:
///
/// ```text
/// NOT (user_id IS NOT NULL AND user_id IN (SELECT id FROM user WHERE NOT (name IS NULL)))
/// ```
///
/// Without the guard (non-SQL backends, where membership is two-valued) the
/// negation wraps the membership alone.
#[test]
fn optional_belongs_to_is_null_lifts_as_negated_is_not_null() {
    let app_schema = app::Schema::from_macro([User::schema(), Post::schema(), Note::schema()])
        .expect("schema should build from macro");
    let schema = Builder::new()
        .build(app_schema, &Capability::SQLITE)
        .expect("schema should build");
    let note = schema.app.model(Note::id()).as_root_unwrap();
    let user = schema.app.model(User::id()).as_root_unwrap();
    let field = |model: &app::ModelRoot, name| model.field_by_name(name).unwrap().id;
    let (note_user, note_user_id) = (field(note, "user"), field(note, "user_id"));
    let (user_id, user_name) = (field(user, "id"), field(user, "name"));

    for exclude_nulls in [true, false] {
        let mut stmt: stmt::Statement = Query::new_select(
            Note::id(),
            Expr::is_null(Expr::project(
                Expr::ref_self_field(note_user),
                Projection::single(user_name.index),
            )),
        )
        .into();
        LiftInSubquery::new(ExprContext::new(&schema), exclude_nulls).rewrite(&mut stmt);

        let stmt::Statement::Query(query) = stmt else {
            panic!("expected a query");
        };
        let filter = query.body.as_select_unwrap().filter.expr.clone().unwrap();

        let membership: Expr = ExprInSubquery {
            expr: Box::new(Expr::ref_self_field(note_user_id)),
            query: Box::new({
                let mut query = Query::new_select(
                    User::id(),
                    Expr::not(Expr::is_null(Expr::ref_self_field(user_name))),
                );
                query.body.as_select_mut_unwrap().returning =
                    Returning::Project(Expr::ref_self_field(user_id));
                query
            }),
            negated: false,
            relation_key: true,
        }
        .into();
        let expected = if exclude_nulls {
            Expr::not(Expr::and_from_vec(vec![
                Expr::is_not_null(Expr::ref_self_field(note_user_id)),
                membership,
            ]))
        } else {
            Expr::not(membership)
        };
        assert_eq!(filter, expected, "exclude_nulls = {exclude_nulls}");
    }
}

/// A predicate on a field of the model itself is not lifted.
#[test]
fn in_list_on_own_field_is_not_lifted() {
    let s = UserPostSchema::new();
    let cx = ExprContext::new(&s.schema);
    let post_source: stmt::Source = s.post_model.into();
    let scoped_cx = cx.scope(&post_source);

    let expr = Expr::in_list(Expr::ref_self_field(s.post_id), Expr::list([1i64, 2]));
    assert!(try_lift_relation_path_predicate(&scoped_cx, &expr).is_none());
}

/// The lifted form is `post.user_id IN (SELECT user.id FROM user WHERE <filter>)`;
/// returns `<filter>`.
fn lifted_user_filter(s: &UserPostSchema, lifted: &Expr) -> Expr {
    let Expr::InSubquery(ExprInSubquery {
        expr: lhs,
        query,
        negated: false,
        relation_key: true,
    }) = lifted
    else {
        panic!("expected a relation-key InSubquery, got {lifted:?}");
    };
    assert_eq!(**lhs, Expr::ref_self_field(s.post_user_id));

    let select = query.body.as_select_unwrap();
    assert_eq!(select.source.model_id_unwrap(), s.user_model);
    assert_eq!(
        select.returning,
        Returning::Project(Expr::ref_self_field(s.user_id))
    );
    select.filter.expr.clone().expect("subquery filter")
}
