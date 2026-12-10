//! Lowering of `ORDER BY` keys.
//!
//! A sort key is an expression over the queried model. Most keys lower like
//! any other expression; the cast handling in [`LowerStatement::lower_order_by_key`]
//! then makes sure the database orders by the stored column.
//!
//! A key that reads a field through a single-valued relation — a
//! `belongs_to`, or a `has_one` — orders by a value of another table. On SQL
//! backends it lowers to a correlated scalar subquery that selects the value
//! from the related row:
//!
//! ```text
//! -- Post::all().order_by(Post::fields().user().name().asc())
//! SELECT ... FROM posts AS tbl_1_0
//! ORDER BY (
//!     SELECT tbl_2_0.name AS column1 FROM users AS tbl_2_0
//!     WHERE tbl_2_0.id = tbl_1_0.user_id
//! ) ASC
//! ```
//!
//! A row without a related row (a `NULL` foreign key, or a missing `has_one`)
//! sorts like a `NULL` value. A path through several relations nests one
//! subquery per relation.
//!
//! The subquery is emitted in fully-lowered form: it runs inside the
//! statement that orders by it, so it is not a separate statement of the
//! execution plan, and its reference to the ordered row stays a column
//! reference one level out.
//!
//! A key through a `has_many` relation has no single value, and other
//! backends cannot run the subquery; such keys are rejected instead of
//! sorting by nothing.

use toasty_core::{
    schema::app,
    stmt::{self, VisitMut},
};

use super::{LowerStatement, collapse_projections, relation_expr};

/// The keys that correlate a related row with the row being ordered, as
/// app-level expressions.
struct RelationKeys {
    /// The related model.
    target: app::ModelId,
    /// The key on the ordered model (`posts.user_id`).
    host: stmt::Expr,
    /// The matching key on the related model (`users.id`).
    target_key: stmt::Expr,
    /// The sort key, relative to the related model (`users.name`).
    value: stmt::Expr,
}

impl LowerStatement<'_, '_> {
    /// Lower one `ORDER BY` key in place.
    pub(super) fn lower_order_by_key(&mut self, expr: &mut stmt::Expr) {
        match self.relation_keys(expr) {
            Ok(Some(keys)) => {
                *expr = self.lower_relation_order_by_key(keys);
                return;
            }
            Ok(None) => {}
            Err(err) => {
                self.state.errors.push(err);
                return;
            }
        }

        if let Err(err) = self.reject_nested_relation_paths(expr) {
            self.state.errors.push(err);
            return;
        }

        // First, run the default visitor to lower sub-expressions
        self.visit_expr_mut(expr);

        // A field of an embedded struct lowers to a projection into the
        // embed's record. Collapse it so the cast handling below sees the
        // field's decode cast.
        *expr = collapse_projections(expr.take());

        // An embedded newtype field lowers to a single-element record,
        // one layer per newtype in the chain. Unwrap them so the ordering
        // applies to the underlying column — otherwise the eq synthesis
        // below would hit the record-vs-record arm of
        // `lower_expr_binary_op`, which drains the operand records and
        // would leave an empty record behind.
        while let stmt::Expr::Record(rec) = expr
            && rec.len() == 1
        {
            *expr = rec.fields.pop().unwrap();
        }

        // Reuse binary-op lowering: synthesize `expr == expr` so that
        // cast conversions are applied, then keep the LHS result.
        let mut lhs = expr.clone();
        let mut rhs = expr.take();
        self.lower_expr_binary_op(stmt::BinaryOp::Eq, &mut lhs, &mut rhs);
        *expr = lhs;
    }

    /// Resolve a sort key that reads a field through a relation. Returns
    /// `None` when `expr` is not such a path.
    fn relation_keys(&self, expr: &stmt::Expr) -> crate::Result<Option<RelationKeys>> {
        let Some(relation) = relation_expr::resolve(&self.expr_cx, expr) else {
            return Ok(None);
        };

        let field = relation.field;
        let Some(value) = relation.target_expr() else {
            return Err(crate::Error::unsupported_feature(format!(
                "ordering by the relation `{}` itself; order by one of its fields instead",
                field.name
            )));
        };

        if !self.capability().sql() {
            return Err(crate::Error::unsupported_feature(format!(
                "ordering by a field of the relation `{}` is only supported on SQL databases",
                field.name
            )));
        }

        let app = &self.schema().app;
        let (host, target_key) = match (relation.embedded(), &field.ty) {
            (Some(belongs_to), _) => (
                relation
                    .key_expr()
                    .expect("an embedded relation has a key expression"),
                super::key_field_refs(0, belongs_to.foreign_key.fields.iter().map(|fk| fk.target)),
            ),
            (None, app::FieldTy::BelongsTo(belongs_to)) => (
                super::key_field_refs(0, belongs_to.foreign_key.fields.iter().map(|fk| fk.source)),
                super::key_field_refs(0, belongs_to.foreign_key.fields.iter().map(|fk| fk.target)),
            ),
            (None, app::FieldTy::Has(has)) if has.is_one() => {
                let pair = has.pair(app);
                (
                    super::key_field_refs(0, pair.foreign_key.fields.iter().map(|fk| fk.target)),
                    super::key_field_refs(0, pair.foreign_key.fields.iter().map(|fk| fk.source)),
                )
            }
            _ => {
                return Err(crate::Error::unsupported_feature(format!(
                    "ordering by a field of the relation `{}`: only `belongs_to` and \
                     `has_one` relations have a single value to order by",
                    field.name
                )));
            }
        };

        Ok(Some(RelationKeys {
            target: relation.target,
            host,
            target_key,
            value,
        }))
    }

    /// Build the correlated scalar subquery that reads the sort key from the
    /// related row.
    fn lower_relation_order_by_key(&mut self, keys: RelationKeys) -> stmt::Expr {
        let RelationKeys {
            target,
            mut host,
            mut target_key,
            mut value,
        } = keys;

        // The ordered row's key, read from inside the subquery: lower it
        // here, then reach one level out.
        self.visit_expr_mut(&mut host);
        host = collapse_projections(host);
        stmt::visit_mut::for_each_expr_mut(&mut host, |expr| {
            if let stmt::Expr::Reference(stmt::ExprReference::Column(column)) = expr {
                column.nesting += 1;
            }
        });

        let model = self.schema().app.model(target).as_root_unwrap();
        let table = self.schema().table_id_for(target);

        let mut lower = self.scope_expr(model);

        // The sort key may itself walk another relation; it lowers the same
        // way, one subquery further in.
        lower.lower_order_by_key(&mut value);

        lower.visit_expr_mut(&mut target_key);
        let filter = lower
            .lower_expr_binary_op(stmt::BinaryOp::Eq, &mut target_key, &mut host)
            .unwrap_or_else(|| stmt::Expr::eq(target_key, host));

        let select = stmt::Select {
            returning: stmt::Returning::Project(stmt::Expr::record([value])),
            source: stmt::Source::table(table),
            filter: filter.into(),
            distinct: false,
            group_by: None,
        };

        stmt::Expr::stmt(stmt::Query::new(select))
    }

    /// A relation path inside a larger sort expression (`user.name IS NULL`)
    /// is not lowered to a subquery; reject it rather than order by `NULL`.
    fn reject_nested_relation_paths(&self, expr: &stmt::Expr) -> crate::Result<()> {
        struct Find<'a, 'b, 'c> {
            lower: &'a LowerStatement<'b, 'c>,
            found: Option<String>,
        }

        impl stmt::Visit for Find<'_, '_, '_> {
            fn visit_expr(&mut self, expr: &stmt::Expr) {
                if self.found.is_some() {
                    return;
                }

                if matches!(
                    expr,
                    stmt::Expr::Reference(_) | stmt::Expr::Project(_) | stmt::Expr::Variant(_)
                ) && let Some(relation) = relation_expr::resolve(&self.lower.expr_cx, expr)
                {
                    self.found = Some(relation.field.name.to_string());
                    return;
                }

                stmt::visit::visit_expr(self, expr);
            }

            fn visit_expr_stmt(&mut self, _: &stmt::ExprStmt) {
                // A nested statement has its own scope.
            }
        }

        let mut find = Find {
            lower: self,
            found: None,
        };
        stmt::Visit::visit_expr(&mut find, expr);

        match find.found {
            Some(name) => Err(crate::Error::unsupported_feature(format!(
                "ordering by an expression over a field of the relation `{name}`; \
                 order by the field itself instead"
            ))),
            None => Ok(()),
        }
    }
}
