use toasty_core::{
    driver::Capability, schema::db::TableId, stmt, stmt::ExprContext, stmt::ValueSet,
};

use crate::engine::simplify;

use super::Exec;

impl Exec<'_> {
    /// Bind a key-value row filter to its operation's input values.
    ///
    /// Returns `false` when the bound filter matches no row, so the caller
    /// can skip the driver call. A filter that binds to `true` is removed.
    pub(super) fn bind_row_filter(
        &self,
        filter: &mut Option<stmt::Expr>,
        input: &[stmt::Value],
        table: TableId,
    ) -> bool {
        let Some(expr) = filter else {
            return true;
        };

        expr.substitute(input);

        // Bound inputs can reduce the filter to a constant, e.g. an empty
        // candidate list turns `x IN ()` into `false`.
        let db_table = self.engine.schema.db.table(table);
        let cx = self.engine.expr_cx_for(db_table);
        simplify::simplify_expr(cx, self.engine.capability, expr);

        if expr.is_unsatisfiable() {
            return false;
        }

        if expr.is_true() {
            *filter = None;
        }

        true
    }

    /// Split a composite filter into individual key predicates.
    ///
    /// Recognizes these forms and decomposes them:
    /// - `ANY(MAP(Value::List([v1, v2, ...]), pred))` — substitutes each vi
    ///   into pred
    /// - `InList(expr, Value::List([v1, v2, ...]))` — produces `expr == vi`
    ///   for each value
    ///
    /// For any other form (including a single equality), simplifies and returns
    /// it as a single-element vec (or empty if unsatisfiable).
    ///
    /// Each returned predicate has been simplified and is guaranteed
    /// satisfiable.
    pub(super) fn split_filter(&self, filter: stmt::Expr, table: TableId) -> Vec<stmt::Expr> {
        let db_table = self.engine.schema.db.table(table);
        let cx = self.engine.expr_cx_for(db_table);

        let capability = self.engine.capability;
        match filter {
            stmt::Expr::Any(any) => Self::split_filter_any_map(*any.expr, cx, capability),
            stmt::Expr::InList(in_list) => {
                Self::split_filter_in_list(*in_list.expr, *in_list.list, cx, capability)
            }
            mut other => {
                simplify::simplify_expr(cx, self.engine.capability, &mut other);
                if other.is_unsatisfiable() {
                    vec![]
                } else {
                    vec![other]
                }
            }
        }
    }

    /// `ANY(MAP(Value::List([v1, v2, ...]), pred))` — substitutes each value
    /// into the predicate template.
    ///
    /// Duplicate values are collapsed: each kv-layer fan-out becomes one
    /// driver call per partition key, and a downstream `HashIndex` build
    /// over the merged rows requires unique keys.
    fn split_filter_any_map(
        map_expr: stmt::Expr,
        cx: ExprContext<'_>,
        capability: &Capability,
    ) -> Vec<stmt::Expr> {
        let stmt::Expr::Map(map) = map_expr else {
            unreachable!()
        };
        let stmt::Expr::Value(stmt::Value::List(items)) = *map.base else {
            unreachable!()
        };

        let mut seen = ValueSet::with_capacity(items.len());
        items
            .into_iter()
            .filter(|item| !is_absent_key(item))
            .filter(|item| seen.insert(item.clone()))
            .filter_map(|item| {
                let mut pred = *map.map.clone();
                // Unpack Record fields so arg(i) binds to field i.
                match item {
                    stmt::Value::Record(r) => pred.substitute(&r.fields[..]),
                    item => pred.substitute([item]),
                }
                simplify::simplify_expr(cx, capability, &mut pred);
                (!pred.is_unsatisfiable()).then_some(pred)
            })
            .collect()
    }

    /// `InList(expr, Value::List([v1, v2, ...]))` — produces `expr == vi` for
    /// each value.
    ///
    /// Duplicate values are collapsed; see `split_filter_any_map`.
    fn split_filter_in_list(
        expr: stmt::Expr,
        list: stmt::Expr,
        cx: ExprContext<'_>,
        capability: &Capability,
    ) -> Vec<stmt::Expr> {
        let stmt::Expr::Value(stmt::Value::List(values)) = list else {
            unreachable!()
        };

        let mut seen = ValueSet::with_capacity(values.len());
        values
            .into_iter()
            .filter(|v| !is_absent_key(v))
            .filter(|v| seen.insert(v.clone()))
            .filter_map(|v| {
                let mut pred = stmt::Expr::binary_op(expr.clone(), stmt::BinaryOp::Eq, v);
                simplify::simplify_expr(cx, capability, &mut pred);
                (!pred.is_unsatisfiable()).then_some(pred)
            })
            .collect()
    }
}

/// Whether a key value is absent: null itself, or a composite key with any
/// null component. An absent key identifies no row, and key-value drivers
/// reject null key attributes, so key lookups skip it.
pub(super) fn is_absent_key(value: &stmt::Value) -> bool {
    match value {
        stmt::Value::Null => true,
        stmt::Value::Record(record) => record.fields.iter().any(is_absent_key),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate as toasty;
    use crate::{
        engine::{Engine, exec::VarStore},
        schema::Model,
    };
    use toasty_core::{
        Connection,
        driver::{ExecResponse, Operation},
        schema::{
            Schema,
            app::ModelId,
            db::{AppliedMigration, Migration},
        },
        stmt::{self, Expr, ExprInSubquery, Query, Returning, Value},
    };

    use super::*;

    #[derive(Debug)]
    struct DummyConnection;

    #[async_trait::async_trait]
    impl Connection for DummyConnection {
        async fn exec(
            &mut self,
            _schema: &Arc<Schema>,
            _operation: Operation,
        ) -> crate::Result<ExecResponse> {
            unreachable!()
        }

        async fn push_schema(&mut self, _schema: &Schema) -> crate::Result<()> {
            unreachable!()
        }

        async fn applied_migrations(&mut self) -> crate::Result<Vec<AppliedMigration>> {
            unreachable!()
        }

        async fn apply_migration(
            &mut self,
            _id: u64,
            _name: &str,
            _migration: &Migration,
        ) -> crate::Result<()> {
            unreachable!()
        }
    }

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct User {
        #[key]
        id: String,
        #[has_one]
        profile: toasty::Deferred<Option<Profile>>,
    }

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Profile {
        #[key]
        id: String,
        #[unique]
        user_id: Option<String>,
        #[belongs_to(key = user_id, references = id)]
        user: toasty::Deferred<Option<User>>,
    }

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    struct Item {
        #[key]
        id: String,
        alias: Option<String>,
    }

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    #[key(partition = id, local = revision)]
    struct Source {
        id: String,
        revision: i64,
        #[has_one]
        document: toasty::Deferred<Option<Document>>,
    }

    #[derive(Debug, toasty::Model)]
    #[allow(dead_code)]
    #[index(source_id, source_revision)]
    struct Document {
        #[key]
        id: String,
        source_id: Option<String>,
        source_revision: Option<i64>,
        #[belongs_to(key = [source_id, source_revision], references = [id, revision])]
        source: toasty::Deferred<Option<Source>>,
    }

    fn ddb_engine() -> Engine {
        let app = toasty_core::schema::app::Schema::from_macro([
            User::schema(),
            Profile::schema(),
            Item::schema(),
            Source::schema(),
            Document::schema(),
        ])
        .unwrap();
        let schema = toasty_core::schema::Builder::new()
            .build(app, &Capability::DYNAMODB)
            .unwrap();
        Engine::new(Arc::new(schema), &Capability::DYNAMODB)
    }

    fn exec_for<'a>(engine: &'a Engine, conn: &'a mut DummyConnection) -> Exec<'a> {
        Exec {
            engine,
            connection: conn,
            vars: VarStore::new(0, engine.schema.clone()),
            in_transaction: false,
        }
    }

    fn field(index: usize) -> Expr {
        Expr::Reference(stmt::ExprReference::Field { nesting: 0, index })
    }

    fn col(index: usize) -> Expr {
        Expr::Reference(stmt::ExprReference::Column(stmt::ExprColumn {
            nesting: 0,
            table: 0,
            column: index,
        }))
    }

    fn lower_filter(engine: &Engine, model: ModelId, filter: Expr) -> Expr {
        let hir = engine
            .lower_stmt(Query::new_select(model, filter).into())
            .unwrap();
        let lowered = hir
            .root()
            .stmt()
            .as_query()
            .unwrap()
            .body
            .as_select_unwrap()
            .filter
            .expr
            .clone()
            .expect("expected lowered filter");
        // Verify the lowered HIR plans cleanly for KV execution.
        engine.plan_hir_statement(hir).unwrap();
        lowered
    }

    #[test]
    fn bind_row_filter_preserves_null_in_scalar_in_list() {
        let engine = ddb_engine();
        let item_table = engine.schema.mapping.model(Item::id()).table;

        // Scalar value membership: Item.alias IN (SELECT Item.alias FROM Item)
        let mut subquery = Query::new_select(Item::id(), true);
        subquery.body.as_select_mut_unwrap().returning = Returning::Project(field(1));
        let filter = Expr::in_subquery(field(1), subquery);

        let lowered = lower_filter(&engine, Item::id(), filter);
        assert!(
            matches!(lowered, Expr::InList(_)),
            "expected scalar IN subquery to lower to InList, got {lowered:?}"
        );

        let mut conn = DummyConnection;
        let exec = exec_for(&engine, &mut conn);

        let mut bound = Some(lowered);
        let input = [Value::List(vec![Value::from("a"), Value::Null])];
        assert!(exec.bind_row_filter(&mut bound, &input, item_table));
        assert_eq!(
            bound,
            Some(Expr::in_list(
                col(1),
                Value::List(vec![Value::from("a"), Value::Null]),
            ))
        );
    }

    #[test]
    fn kv_relation_key_membership_excludes_absent_keys_in_lowering() {
        let engine = ddb_engine();
        let user_table = engine.schema.mapping.model(User::id()).table;

        let make_rel_in = |negated: bool| -> Expr {
            let mut subquery = Query::new_select(Profile::id(), true);
            subquery.body.as_select_mut_unwrap().returning = Returning::Project(field(1));
            Expr::InSubquery(ExprInSubquery {
                expr: Box::new(field(0)),
                query: Box::new(subquery),
                negated,
                relation_key: true,
            })
        };

        let positive = lower_filter(&engine, User::id(), make_rel_in(false));
        assert!(
            matches!(positive, Expr::Any(_)),
            "expected positive relation-key IN to lower to Any(Map(...)), got {positive:?}"
        );

        let negated = lower_filter(&engine, User::id(), make_rel_in(true));
        assert!(
            matches!(negated, Expr::Not(ref inner) if matches!(*inner.expr, Expr::Any(_))),
            "expected negated relation-key IN to lower to Not(Any(Map(...))), got {negated:?}"
        );

        let mut conn = DummyConnection;
        let exec = exec_for(&engine, &mut conn);

        // Positive with only Null matches no row.
        let mut bound = Some(positive.clone());
        assert!(!exec.bind_row_filter(&mut bound, &[Value::List(vec![Value::Null])], user_table,));

        // Positive with ["u1", Null] drops the absent key.
        let mut bound = Some(positive.clone());
        assert!(exec.bind_row_filter(
            &mut bound,
            &[Value::List(vec![Value::from("u1"), Value::Null])],
            user_table,
        ));
        assert_eq!(bound, Some(Expr::eq(col(0), "u1")));

        // Negated with only Null matches every row (filter removed).
        let mut bound = Some(negated.clone());
        assert!(exec.bind_row_filter(&mut bound, &[Value::List(vec![Value::Null])], user_table,));
        assert_eq!(bound, None);

        // Negated with ["u1", Null] excludes only "u1" and stays two-valued.
        let mut bound = Some(negated.clone());
        assert!(exec.bind_row_filter(
            &mut bound,
            &[Value::List(vec![Value::from("u1"), Value::Null])],
            user_table,
        ));
        assert_eq!(bound, Some(Expr::ne(col(0), "u1")));

        // Negated with ["u1", Null, "u2"] excludes "u1" and "u2" without Null.
        let mut bound = Some(negated);
        assert!(exec.bind_row_filter(
            &mut bound,
            &[Value::List(vec![
                Value::from("u1"),
                Value::Null,
                Value::from("u2"),
            ])],
            user_table,
        ));
        assert_eq!(
            bound,
            Some(Expr::not(Expr::in_list(
                col(0),
                Value::List(vec![Value::from("u1"), Value::from("u2")]),
            )))
        );
    }

    #[test]
    fn kv_composite_relation_key_membership_excludes_absent_keys() {
        let engine = ddb_engine();
        let source_table = engine.schema.mapping.model(Source::id()).table;

        let make_rel_in = |negated: bool| -> Expr {
            let mut subquery = Query::new_select(Document::id(), true);
            subquery.body.as_select_mut_unwrap().returning =
                Returning::Project(Expr::record([field(1), field(2)]));
            Expr::InSubquery(ExprInSubquery {
                expr: Box::new(Expr::record([field(0), field(1)])),
                query: Box::new(subquery),
                negated,
                relation_key: true,
            })
        };

        let positive = lower_filter(&engine, Source::id(), make_rel_in(false));
        let negated = lower_filter(&engine, Source::id(), make_rel_in(true));

        let mut conn = DummyConnection;
        let exec = exec_for(&engine, &mut conn);

        let present = Value::record_from_vec(vec![Value::from("s1"), Value::from(1i64)]);
        let partial_null_right = Value::record_from_vec(vec![Value::from("s2"), Value::Null]);
        let partial_null_left = Value::record_from_vec(vec![Value::Null, Value::from(2i64)]);

        // Positive keeps only the complete key.
        let mut bound = Some(positive);
        assert!(exec.bind_row_filter(
            &mut bound,
            &[Value::List(vec![
                present,
                partial_null_right.clone(),
                partial_null_left.clone(),
            ])],
            source_table,
        ));
        assert_eq!(
            bound,
            Some(Expr::and(Expr::eq(col(0), "s1"), Expr::eq(col(1), 1i64)))
        );

        // Negated with only incomplete composite keys matches every row.
        let mut bound = Some(negated);
        assert!(exec.bind_row_filter(
            &mut bound,
            &[Value::List(vec![partial_null_right, partial_null_left])],
            source_table,
        ));
        assert_eq!(bound, None);
    }

    #[test]
    fn split_filter_skips_absent_keys() {
        let engine = ddb_engine();
        let source_table = engine.schema.mapping.model(Source::id()).table;
        let item_table = engine.schema.mapping.model(Item::id()).table;

        let mut conn = DummyConnection;
        let exec = exec_for(&engine, &mut conn);

        // ANY(MAP(...)) skips records with any null component.
        let any_map = Expr::any(Expr::map(
            Value::List(vec![
                Value::record_from_vec(vec![Value::from("s1"), Value::from(1i64)]),
                Value::record_from_vec(vec![Value::from("s2"), Value::Null]),
                Value::Null,
            ]),
            Expr::and(
                Expr::eq(col(0), Expr::arg(0)),
                Expr::eq(col(1), Expr::arg(1)),
            ),
        ));
        let split = exec.split_filter(any_map, source_table);
        assert_eq!(
            split,
            vec![Expr::and(Expr::eq(col(0), "s1"), Expr::eq(col(1), 1i64))]
        );

        // InList skips null key values.
        let in_list = Expr::in_list(
            col(0),
            Value::List(vec![Value::from("i1"), Value::Null, Value::from("i1")]),
        );
        let split = exec.split_filter(in_list, item_table);
        assert_eq!(split, vec![Expr::eq(col(0), "i1")]);
    }
}
