mod association;
mod expr_or;
mod in_subquery;
mod include;
mod insert;
mod lift_in_subquery;
mod lift_update_query;
mod option_semantics;
mod paginate;
mod relation;
pub(super) mod relation_expr;
mod relation_path;
mod returning;
mod via_join;

#[cfg(test)]
mod tests;

use std::cell::Cell;

use indexmap::{IndexMap, IndexSet};

use index_vec::IndexVec;
use toasty_core::{
    Result, Schema,
    driver::Capability,
    schema::{
        app::{self, ModelRoot},
        db::ColumnId,
        mapping,
    },
    stmt::{self, IntoExprTarget, VisitMut, visit_mut},
};

use crate::engine::{Engine, HirStatement, hir, simplify::Simplify, upsert};

/// Wrap a nullable single-relation subquery so a missing row passes through as
/// `Null`, while a present row is transformed by `present`. Used when lowering
/// `.include()`/`.select()` of nullable single (`Deferred<Option<_>>` /
/// `Deferred<Option<_>>`) relations that need to project out of the subquery
/// result:
///
/// ```text
///   Let {
///     binding: subquery,
///     body: Match { subject: arg(0), arms: [Null → Null], else: present },
///   }
/// ```
///
/// The subquery result is bound as `arg(0)`; `present` is the expression for a
/// non-null row and may reference that binding (e.g. project a field out of it).
fn map_nullable_single(subquery: stmt::Expr, present: stmt::Expr) -> stmt::Expr {
    stmt::Expr::Let(stmt::ExprLet {
        bindings: vec![subquery],
        body: Box::new(stmt::Expr::match_expr(
            stmt::Expr::arg(0),
            vec![stmt::MatchArm {
                pattern: stmt::Value::Null,
                expr: stmt::Expr::Value(stmt::Value::Null),
            }],
            present,
        )),
    })
}

impl Engine {
    pub(super) fn lower_stmt(&self, mut stmt: stmt::Statement) -> Result<HirStatement> {
        let schema = &self.schema;

        option_semantics::rewrite_none_comparisons(&mut stmt);

        let mut state = LoweringState {
            hir: HirStatement::new(),
            scopes: IndexVec::new(),
            engine: self,
            relations: vec![],
            errors: vec![],
            dependencies: IndexSet::new(),
            insert_stmts: vec![],
            update_returning: IndexMap::new(),
        };

        state.lower_stmt(stmt::ExprContext::new(schema), None, stmt);

        if let Some(err) = state.errors.into_iter().next() {
            return Err(err);
        }

        Ok(state.hir)
    }
}

impl LoweringState<'_> {
    fn lower_stmt(
        &mut self,
        expr_cx: stmt::ExprContext,
        row_index: Option<usize>,
        mut stmt: stmt::Statement,
    ) -> hir::StmtId {
        // App-level rewrites that lowering depends on. `Source::Model { via }`
        // must be converted to a WHERE filter before the lowering walk
        // converts `Source::Model` into `Source::Table`.  The IN-subquery
        // lift fires here too: code paths outside the lowering walk (e.g.
        // `ApplyInsertScope::apply_expr`) see the already-lifted form.
        // `UpdateTarget::Query` is lifted into `UpdateTarget::Model` with
        // the inner query's filter merged onto the outer update before the
        // walk sees the target.  The eq/ne operand rewrite (model→PK,
        // BelongsTo→FK) fires inside the lowering walk itself via
        // `LowerStatement::visit_expr_binary_op_mut`.
        association::RewriteVia::new(expr_cx).rewrite(&mut stmt);
        lift_in_subquery::LiftInSubquery::new(expr_cx, self.engine.capability.sql())
            .rewrite(&mut stmt);
        lift_update_query::LiftUpdateQuery::new().rewrite(&mut stmt);

        // Combine compatible IN subqueries after relation lifting and before
        // the lowering walk extracts them into separate NoSQL statements.
        Simplify::with_context(expr_cx, self.engine.capability).visit_mut(&mut stmt);

        let stmt_id = self.hir.new_statement_info(
            self.dependencies
                .iter()
                .map(|&dep| (dep, hir::DepKind::Statement))
                .collect(),
        );
        let scope_id = self.scopes.push(Scope { stmt_id, row_index });
        let mut collect_dependencies = None;

        // Map the statement
        LowerStatement {
            state: self,
            expr_cx,
            scope_id,
            cx: LoweringContext::Statement,
            collect_dependencies: &mut collect_dependencies,
        }
        .visit_stmt_mut(&mut stmt);

        self.engine.simplify_stmt(&mut stmt);

        let stmt_info = &mut self.hir[stmt_id];
        stmt_info.stmt = Some(Box::new(stmt));

        self.scopes.pop();

        debug_assert!(collect_dependencies.is_none());

        stmt_id
    }
}

struct LowerStatement<'a, 'b> {
    /// Lowering state. This is the state that is constant throughout the entire
    /// lowering process.
    state: &'a mut LoweringState<'b>,

    /// Expression context in which the statement is being lowered
    expr_cx: stmt::ExprContext<'a>,

    /// Identifier to the current scope (stored in `scopes` on LoweringState)
    scope_id: ScopeId,

    /// Current lowering context
    cx: LoweringContext<'a>,

    /// Track dependencies here.
    collect_dependencies: &'a mut Option<IndexSet<hir::StmtId>>,
}

#[derive(Debug)]
struct LoweringState<'a> {
    /// Lowered assignments for updates whose returning expressions are active.
    /// Sub-statements that load relations use assigned constants instead of
    /// reading them from the update's returned row.
    update_returning: IndexMap<hir::StmtId, stmt::Assignments>,
    /// Database engine handle
    engine: &'a Engine,

    /// Statements to be executed by the database, though they may still be
    /// broken down into multiple sub-statements.
    hir: HirStatement,

    /// Scope state
    scopes: IndexVec<ScopeId, Scope>,

    /// Planning a query can require walking relations to maintain data
    /// consistency. This field tracks the current relation edge being traversed
    /// so the planner doesn't walk it backwards.
    relations: Vec<app::FieldId>,

    /// All new statements should include these as part of its dependencies
    dependencies: IndexSet<hir::StmtId>,

    /// INSERT statements currently being lowered, outermost first. A
    /// `belongs_to` returning-load subquery depends on these so it executes
    /// after enclosing inserts (a nested create inserts children before the
    /// parent, and the loaded row may be the parent's).
    insert_stmts: Vec<hir::StmtId>,

    /// Tracks errors that occurred while lowering the statement
    errors: Vec<crate::Error>,
}

#[derive(Debug, Clone, Copy)]
enum LoweringContext<'a> {
    /// Lowering an insertion statement
    Insert(&'a [ColumnId], Option<usize>),

    /// Lowering a value row being inserted
    InsertRow(&'a stmt::Expr),

    /// Lowering the returning clause of a statement. Optionally carries the
    /// parent INSERT's row index when visiting a per-row returning expression.
    Returning(Option<usize>),

    /// All other lowering cases
    Statement,
}

#[derive(Debug)]
struct Scope {
    /// Identifier of the statement in the lowering state
    stmt_id: hir::StmtId,

    /// If the statement is called from an insert's values (i.e. the parent
    /// statement is an insert), this tracks the row index
    row_index: Option<usize>,
}

index_vec::define_index_type! {
    struct ScopeId = u32;

    // Same as the default, which calls the deprecated `u32::max_value()`.
    MAX_INDEX = u32::MAX as usize;
}

/// A collection operator on a `Vec<scalar>` field.
///
/// `Append`, `Remove`, `Pop`, and `RemoveAt` are all collection operators:
/// they target a single-column `Vec<scalar>` field and carry operator
/// operands (a list of elements, a single element, an index, or nothing).
/// Whether the operand is a list or a scalar is a per-operator encoding
/// detail — the unifying property is that none carries a *field value*
/// that decomposes across columns, so none needs the `model_to_table`
/// substitution that `Set` flows through.
enum CollectionOp<'a> {
    Append(&'a mut stmt::Expr),
    Remove(&'a mut stmt::Expr),
    Pop,
    RemoveAt(&'a mut stmt::Expr),
}

/// Arithmetic assignment operator on a numeric scalar field.
///
/// `Add` and `Subtract` carry a value to combine atomically with the
/// current column value (`col = col ± expr`). Like collection ops, they
/// target a single-column primitive field and skip the `model_to_table`
/// substitution.
enum ArithmeticOp {
    Add,
    Subtract,
}

impl LowerStatement<'_, '_> {
    /// Lower a `Set` assignment — the only assignment that carries a whole
    /// *field value*.
    ///
    /// The field may span multiple columns (embedded structs decompose
    /// across columns; enums into a discriminant plus variant columns), so
    /// this resolves the field mapping and, for each impacted column,
    /// substitutes the lowered value into that column's `model_to_table`
    /// template before emitting the column-level write.
    fn lower_set_assignment(
        &mut self,
        out: &mut stmt::Assignments,
        mapping: &mapping::Model,
        projection: &stmt::Projection,
        expr: &mut stmt::Expr,
    ) {
        self.visit_expr_mut(expr);

        let Some(field) = mapping.resolve_field_mapping(projection) else {
            self.state
                .errors
                .push(crate::Error::invalid_statement(format!(
                    "invalid assignment projection: {projection:?}"
                )));
            return;
        };

        for (column, lowering_idx) in field.columns() {
            let mut lowering_expr = mapping.model_to_table[lowering_idx].clone();

            // Substitute the field reference in the column's lowering
            // template with the lowered value.
            lowering_expr.substitute(AssignmentInput {
                assignment_projection: projection.clone(),
                value: expr,
            });

            self.visit_expr_mut(&mut lowering_expr);

            out.set(column, lowering_expr);
        }
    }

    /// Lower a collection operator (`Append` / `Remove` / `Pop` /
    /// `RemoveAt`) on a `Vec<scalar>` field.
    ///
    /// `Vec<scalar>` fields always resolve to a single primitive column, so
    /// this skips the `model_to_table` substitution that `lower_set_assignment`
    /// performs — the operands are operator arguments, not a field value,
    /// and for a single-column field `model_to_table` is identity anyway.
    ///
    /// `Append` is supported on every backend; the removal operators are
    /// gated by per-backend capability flags and emit a clear error where
    /// the native form is not available. On document collections the
    /// removal operators are rejected outright: the per-backend renderings
    /// are native-array forms that do not apply to a document column.
    fn lower_collection_op(
        &mut self,
        out: &mut stmt::Assignments,
        mapping: &mapping::Model,
        projection: &stmt::Projection,
        op: CollectionOp,
    ) {
        let Some(field) = mapping.resolve_field_mapping(projection) else {
            self.state
                .errors
                .push(crate::Error::invalid_statement(format!(
                    "invalid assignment projection: {projection:?}"
                )));
            return;
        };

        let Some(prim) = field.as_primitive() else {
            self.state
                .errors
                .push(crate::Error::invalid_statement(format!(
                    "collection operator on non-primitive field: {projection:?}"
                )));
            return;
        };

        // `Append` is universally supported; the removal operators are
        // gated per backend and rejected on document collections, where
        // the capability flags speak for the native-array renderings only.
        let cap = self.capability();
        let is_document = self
            .expr_cx
            .schema()
            .mapping
            .document_column_ty(prim.column)
            .is_some();
        let unsupported = match &op {
            CollectionOp::Append(_) => None,
            CollectionOp::Remove(_) if is_document || !cap.vec_remove => Some("stmt::remove"),
            CollectionOp::Pop if is_document || !cap.vec_pop => Some("stmt::pop"),
            CollectionOp::RemoveAt(_) if is_document || !cap.vec_remove_at => {
                Some("stmt::remove_at")
            }
            _ => None,
        };

        if let Some(op_name) = unsupported {
            let target = if is_document {
                "document collections"
            } else {
                "this backend"
            };
            self.state
                .errors
                .push(crate::Error::invalid_statement(format!(
                    "{op_name} is not yet supported on {target}"
                )));
            return;
        }

        match op {
            CollectionOp::Append(expr) => {
                self.visit_expr_mut(expr);
                let mut value = expr.take();

                // A document collection's append operand (a list of elements,
                // matching the column's document type) lowers through the
                // same schema-directed cast a `Set` picks up from
                // `model_to_table`; `Append` bypasses that template, so the
                // cast is applied here.
                let schema = self.expr_cx.schema();
                if let Some(doc_ty) = schema.mapping.document_column_ty(prim.column) {
                    let column_ty = &schema.db.column(prim.column).ty;
                    value = stmt::Expr::cast_from(value, doc_ty, column_ty);
                }

                out.append(prim.column, value);
            }
            CollectionOp::Remove(expr) => {
                self.visit_expr_mut(expr);
                out.remove(prim.column, expr.take());
            }
            CollectionOp::Pop => {
                out.pop(prim.column);
            }
            CollectionOp::RemoveAt(expr) => {
                self.visit_expr_mut(expr);
                out.remove_at(prim.column, expr.take());
            }
        }
    }

    /// Lower an arithmetic assignment operator (`Add` / `Subtract`) on a
    /// scalar numeric field. Mirrors `lower_collection_op`: single primitive
    /// column, no `model_to_table` substitution needed.
    fn lower_arithmetic_op(
        &mut self,
        out: &mut stmt::Assignments,
        mapping: &mapping::Model,
        projection: &stmt::Projection,
        op: ArithmeticOp,
        expr: &mut stmt::Expr,
    ) {
        let Some(field) = mapping.resolve_field_mapping(projection) else {
            self.state
                .errors
                .push(crate::Error::invalid_statement(format!(
                    "invalid assignment projection: {projection:?}"
                )));
            return;
        };

        let Some(prim) = field.as_primitive() else {
            self.state
                .errors
                .push(crate::Error::invalid_statement(format!(
                    "arithmetic operator on non-primitive field: {projection:?}"
                )));
            return;
        };

        self.visit_expr_mut(expr);
        let value = expr.take();
        match op {
            ArithmeticOp::Add => out.add(prim.column, value),
            ArithmeticOp::Subtract => out.subtract(prim.column, value),
        }
    }

    /// Dispatch a single owned assignment to the matching per-kind lowering
    /// helper. `Batch` first folds via [`fold_batch`] and then recurses on
    /// the folded result. A residual `Batch` (from a non-composable pair)
    /// is unsupported today; see #717.
    fn lower_owned_assignment(
        &mut self,
        out: &mut stmt::Assignments,
        mapping: &mapping::Model,
        projection: &stmt::Projection,
        assignment: stmt::Assignment,
    ) {
        match assignment {
            stmt::Assignment::Set(mut expr) => {
                self.lower_set_assignment(out, mapping, projection, &mut expr);
            }
            stmt::Assignment::Append(mut expr) => {
                self.lower_collection_op(out, mapping, projection, CollectionOp::Append(&mut expr));
            }
            stmt::Assignment::Remove(mut expr) => {
                self.lower_collection_op(out, mapping, projection, CollectionOp::Remove(&mut expr));
            }
            stmt::Assignment::Pop => {
                self.lower_collection_op(out, mapping, projection, CollectionOp::Pop);
            }
            stmt::Assignment::RemoveAt(mut expr) => {
                self.lower_collection_op(
                    out,
                    mapping,
                    projection,
                    CollectionOp::RemoveAt(&mut expr),
                );
            }
            stmt::Assignment::Add(mut expr) => {
                self.lower_arithmetic_op(out, mapping, projection, ArithmeticOp::Add, &mut expr);
            }
            stmt::Assignment::Subtract(mut expr) => {
                self.lower_arithmetic_op(
                    out,
                    mapping,
                    projection,
                    ArithmeticOp::Subtract,
                    &mut expr,
                );
            }
            stmt::Assignment::Batch(entries) => {
                let folded = fold_batch(entries);
                if matches!(folded, stmt::Assignment::Batch(_)) {
                    todo!("non-composable batch shape on {projection:?}: {folded:#?}")
                }
                self.lower_owned_assignment(out, mapping, projection, folded);
            }
            stmt::Assignment::Insert(_) => {
                // `Insert` only applies to has-many relation fields, which
                // `plan_stmt_update_relations` consumes before table-level
                // lowering runs.
                todo!("Insert assignment is not produced for table lowering; got {assignment:#?}")
            }
        }
    }
}

/// Fold a `Batch` of column-level ops on the same field into a single
/// equivalent assignment, applied left-to-right via [`compose_assignment`].
///
/// The result is a non-`Batch` assignment when every pair composes; if any
/// pair is not algebraically reducible (today: `Pop`/`Remove`/`RemoveAt`
/// interleaved with other ops, or non-literal `Append` concat), the
/// residual is returned as a `Batch` so the caller can error with the full
/// shape for diagnostics.
fn fold_batch(entries: Vec<stmt::Assignment>) -> stmt::Assignment {
    let mut iter = entries.into_iter();
    let mut acc = iter.next().expect("batch is non-empty");
    for next in iter {
        acc = compose_assignment(acc, next);
    }
    acc
}

/// Compose two assignments on the same field into a single equivalent
/// assignment, in execution order. Returns the un-composed pair as a
/// `Batch` when the combination is not algebraically reducible — the
/// caller treats a residual `Batch` as an unsupported shape.
fn compose_assignment(acc: stmt::Assignment, next: stmt::Assignment) -> stmt::Assignment {
    use stmt::Assignment::*;
    match (acc, next) {
        // `Set` clobbers everything that came before it.
        (_, Set(v)) => Set(v),

        // Arithmetic following `Set` rewrites the stored value.
        (Set(v), Add(x)) => Set(stmt::Expr::add(v, x)),
        (Set(v), Subtract(x)) => Set(stmt::Expr::sub(v, x)),

        // Arithmetic on arithmetic: combine operands. With `Subtract` as
        // the outer op, subsequent operand signs flip
        // (col - a + b = col - (a - b); col - a - b = col - (a + b)).
        (Add(a), Add(x)) => Add(stmt::Expr::add(a, x)),
        (Add(a), Subtract(x)) => Add(stmt::Expr::sub(a, x)),
        (Subtract(a), Add(x)) => Subtract(stmt::Expr::sub(a, x)),
        (Subtract(a), Subtract(x)) => Subtract(stmt::Expr::add(a, x)),

        // Two literal-list `Append`s concatenate. Non-literal Append
        // shapes fall through to a residual `Batch`.
        (Append(a), Append(b)) => try_concat_list_literals_to_assignment(a, b),

        // A `Batch` accumulator absorbs the next entry as a tail. Arises
        // when a previous compose failed to reduce a pair; collecting the
        // rest preserves the full shape for the caller's error message.
        (Batch(mut tail), next) => {
            tail.push(next);
            Batch(tail)
        }

        // Not composable today — return as a residual `Batch`.
        (acc, next) => Batch(vec![acc, next]),
    }
}

/// Concatenate two list-shaped expressions if both are literals (either
/// `Expr::List` or `Expr::Value(Value::List)`). Returns a residual `Batch`
/// containing the original pair if either expression is not a literal.
fn try_concat_list_literals_to_assignment(a: stmt::Expr, b: stmt::Expr) -> stmt::Assignment {
    use stmt::Assignment::{Append, Batch};
    if !is_list_literal(&a) || !is_list_literal(&b) {
        return Batch(vec![Append(a), Append(b)]);
    }
    let mut items = take_list_items(a).expect("checked is_list_literal");
    items.extend(take_list_items(b).expect("checked is_list_literal"));
    Append(stmt::Expr::list_from_vec(items))
}

fn is_list_literal(e: &stmt::Expr) -> bool {
    matches!(
        e,
        stmt::Expr::List(_) | stmt::Expr::Value(stmt::Value::List(_))
    )
}

fn take_list_items(e: stmt::Expr) -> Option<Vec<stmt::Expr>> {
    match e {
        stmt::Expr::List(list) => Some(list.items),
        stmt::Expr::Value(stmt::Value::List(values)) => {
            Some(values.into_iter().map(stmt::Expr::from).collect())
        }
        _ => None,
    }
}

impl LowerStatement<'_, '_> {
    fn new_dependency(&mut self, stmt: impl Into<stmt::Statement>) -> hir::StmtId {
        let row_index = match self.cx {
            LoweringContext::Insert(_, row_index) => row_index,
            LoweringContext::Returning(row_index) => row_index,
            _ => None,
        };

        let stmt_id = self.state.lower_stmt(self.expr_cx, row_index, stmt.into());

        if let Some(dependencies) = &mut self.collect_dependencies {
            dependencies.insert(stmt_id);
        }

        self.curr_stmt_info()
            .add_dep(stmt_id, hir::DepKind::Statement);

        stmt_id
    }

    fn collect_dependencies(
        &mut self,
        f: impl FnOnce(&mut LowerStatement<'_, '_>),
    ) -> IndexSet<hir::StmtId> {
        let old = self.collect_dependencies.replace(IndexSet::new());
        f(self);
        std::mem::replace(self.collect_dependencies, old).unwrap()
    }

    fn track_dependency(&mut self, dependency: hir::StmtId) {
        self.curr_stmt_info()
            .add_dep(dependency, hir::DepKind::Statement);
    }

    fn with_dependencies(
        &mut self,
        mut dependencies: IndexSet<hir::StmtId>,
        f: impl FnOnce(&mut LowerStatement<'_, '_>),
    ) {
        // Dependencies should stack
        dependencies.extend(&self.state.dependencies);

        let old = std::mem::replace(&mut self.state.dependencies, dependencies);
        f(self);
        self.state.dependencies = old;
    }
}

impl visit_mut::VisitMut for LowerStatement<'_, '_> {
    fn visit_stmt_mut(&mut self, stmt: &mut stmt::Statement) {
        if let stmt::Statement::Query(query) = stmt
            && matches!(
                &query.limit,
                Some(stmt::Limit::Cursor(cursor)) if cursor.after.is_some()
            )
        {
            self.curr_stmt_info().has_pagination_cursor = true;
        }

        visit_mut::visit_stmt_mut(self, stmt);
    }

    fn visit_order_by_expr_mut(&mut self, node: &mut stmt::OrderByExpr) {
        // First, run the default visitor to lower sub-expressions
        self.visit_expr_mut(&mut node.expr);

        // A field of an embedded struct lowers to a projection into the
        // embed's record. Collapse it so the cast handling below sees the
        // field's decode cast.
        node.expr = collapse_projections(node.expr.take());

        // An embedded newtype field lowers to a single-element record,
        // one layer per newtype in the chain. Unwrap them so the ordering
        // applies to the underlying column — otherwise the eq synthesis
        // below would hit the record-vs-record arm of
        // `lower_comparison`, which drains the operand records and
        // would leave an empty record behind.
        while let stmt::Expr::Record(rec) = &mut node.expr
            && rec.len() == 1
        {
            node.expr = rec.fields.pop().unwrap();
        }

        // Reuse binary-op lowering: synthesize `expr == expr` so that
        // cast conversions are applied, then keep the LHS result.
        let mut lhs = node.expr.clone();
        let mut rhs = node.expr.take();
        self.lower_comparison(stmt::BinaryOp::Eq, &mut lhs, &mut rhs);
        node.expr = lhs;
    }

    fn visit_assignments_mut(&mut self, i: &mut stmt::Assignments) {
        let mut lowered = stmt::Assignments::default();
        let mapping = self.mapping_unwrap();
        let assignments = std::mem::take(i);
        for (projection, assignment) in assignments {
            self.lower_owned_assignment(&mut lowered, mapping, &projection, assignment);
        }
        *i = lowered;
    }

    fn visit_expr_set_op_mut(&mut self, i: &mut stmt::ExprSetOp) {
        todo!("stmt={i:#?}");
    }

    fn visit_expr_binary_op_mut(&mut self, i: &mut stmt::ExprBinaryOp) {
        // App-level operand rewrite for `eq` / `ne` (`Reference::Model` →
        // primary-key field, `BelongsTo` → foreign-key field).  Must fire
        // before the operands are walked, since walking lowers the field
        // references into column references and the rewrite has nothing to
        // match on.  Nested binary ops are handled by the recursive walk
        // through `visit_expr_mut`.
        if i.op.is_eq() || i.op.is_ne() {
            self.rewrite_eq_operand(&mut i.lhs);
            self.rewrite_eq_operand(&mut i.rhs);
        }

        stmt::visit_mut::visit_expr_binary_op_mut(self, i);
    }

    fn visit_expr_in_list_mut(&mut self, i: &mut stmt::ExprInList) {
        // App-level operand rewrite: `Reference::Model { nesting } IN list`
        // becomes `<pk_field> IN list`.  Must fire before the LHS is walked,
        // since walking lowers the model reference into something the rewrite
        // can no longer match on.
        self.rewrite_in_list_model_operand(i);

        stmt::visit_mut::visit_expr_in_list_mut(self, i);
    }

    fn visit_expr_mut(&mut self, expr: &mut stmt::Expr) {
        self.plan_typed_record_relations(expr);
        match expr {
            stmt::Expr::BinaryOp(e) => {
                self.visit_expr_binary_op_mut(e);

                if let Some(lowered) = self.lower_expr_binary_op(e.op, &mut e.lhs, &mut e.rhs) {
                    *expr = lowered;
                }
            }
            // App-level rewrite: an OR covering every variant of an enum
            // via `IsVariant` is a tautology.  Must fire before the children
            // walk lowers the `IsVariant` nodes into discriminant
            // comparisons, since the rewrite pattern-matches on
            // `Expr::IsVariant`.
            stmt::Expr::Or(e) if expr_or::is_variant_tautology_or(self.expr_cx.schema(), e) => {
                *expr = true.into();
            }
            stmt::Expr::InList(_) => {
                self.lower_in_list(expr);
            }
            stmt::Expr::Not(e)
                if matches!(
                    *e.expr,
                    stmt::Expr::InList(_)
                        | stmt::Expr::Between(_)
                        | stmt::Expr::Like(_)
                        | stmt::Expr::StartsWith(_)
                ) =>
            {
                let holds_when_absent = self.lower_negated_predicate(&mut e.expr);

                // If the inner is still an InList (not yet rewritten because
                // the gate is off or the list shape doesn't qualify), leave
                // `Not(InList)` alone and let the SQL serializer render
                // `NOT IN`. Otherwise, rewrite `NOT (x = ANY(arr))` into the
                // canonical `x <> ALL(arr)` form.
                if self.supports_any_rewrite()
                    && let stmt::Expr::AnyOp(any) = e.expr.as_mut()
                    && any.op == stmt::BinaryOp::Eq
                {
                    let stmt::Expr::Not(not) = expr.take() else {
                        unreachable!()
                    };
                    let stmt::Expr::AnyOp(any) = *not.expr else {
                        unreachable!()
                    };
                    *expr = stmt::Expr::all_op(*any.lhs, stmt::BinaryOp::Ne, *any.rhs);
                }

                if let Some(holds_when_absent) = holds_when_absent {
                    *expr = stmt::Expr::or(holds_when_absent, expr.take());
                }
            }
            // Lowered as a negated membership, so the presence checks can
            // account for the negation.
            stmt::Expr::Not(e) if matches!(&*e.expr, stmt::Expr::InSubquery(membership) if !membership.negated) =>
            {
                let stmt::Expr::InSubquery(mut membership) = e.expr.take() else {
                    unreachable!()
                };
                membership.negated = true;
                *expr = membership.into();
                self.visit_expr_mut(expr);
            }
            stmt::Expr::InSubquery(e) => {
                if self.capability().sql() {
                    self.visit_expr_in_subquery_mut(e);

                    self.lower_in_subquery_operands(
                        &mut e.expr,
                        e.query.returning_mut_unwrap().as_project_mut_unwrap(),
                    );

                    let returning = e.query.returning_mut_unwrap().as_project_mut_unwrap();

                    if !returning.is_record() {
                        *returning = stmt::Expr::record([returning.take()]);
                    }

                    if let Some(finished) = in_subquery::finish_in_subquery(&self.expr_cx, e) {
                        *expr = finished;
                    }
                } else {
                    self.visit_expr_mut(&mut e.expr);

                    let source_id = self.scope_stmt_id();
                    let target_id = self.scope_statement(|child| {
                        child.visit_stmt_query_mut(&mut e.query);
                    });

                    // The subquery must be executable without parent context:
                    // no `Arg::Ref` (which would reach back into a parent
                    // scope) and no `back_refs` (columns the parent must
                    // batch-load on its behalf). `Arg::Sub` is fine — it's a
                    // forward dependency on the subquery's own child, which
                    // the planner chains in execution order.
                    let target_stmt_info = &self.state.hir[target_id];
                    debug_assert!(
                        target_stmt_info
                            .args
                            .iter()
                            .all(|arg| matches!(arg, hir::Arg::Sub { .. })),
                        "TODO: sub-statement references parent scope"
                    );
                    debug_assert!(target_stmt_info.back_refs.is_empty(), "TODO");

                    self.track_dependency(target_id);

                    self.lower_in_subquery_operands(
                        &mut e.expr,
                        e.query.returning_mut_unwrap().as_project_mut_unwrap(),
                    );

                    let stmt::Expr::InSubquery(e) = expr.take() else {
                        panic!()
                    };

                    let mut stmt: stmt::Statement = (*e.query).into();

                    // Post-lower simplify. The sub-statement detaches into its
                    // own HIR entry (`new_sub_statement`), so the parent's
                    // post-lower simplify never sees it — without this, raw
                    // lowered shapes (e.g. an embedded-field path, lowered to
                    // `Project(Record([column]), [i])`) reach the driver.
                    self.state.engine.simplify_stmt(&mut stmt);

                    let arg = self.new_sub_statement(source_id, target_id, Box::new(stmt));

                    *expr = option_semantics::candidate_list_membership(
                        &self.expr_cx,
                        *e.expr,
                        arg,
                        e.relation_key,
                        e.negated,
                    );
                }
            }
            stmt::Expr::IsVariant(e) => {
                // Look up the enum model and variant directly via VariantId
                let enum_model = self
                    .schema()
                    .app
                    .model(e.variant.model)
                    .as_embedded_enum_unwrap();
                let has_data = enum_model.has_data_variants();
                let disc_value = enum_model.variants[e.variant.index].discriminant.clone();

                // Lower the inner expression
                self.visit_expr_mut(&mut e.expr);

                let lowered_expr = collapse_projections(e.expr.take());

                // Emit the appropriate comparison
                *expr = match lowered_expr {
                    // Data-carrying, lowered to the enum's decode: compare
                    // the decode's subject, the discriminant column, rather
                    // than distributing a `project([0])` over the arms — a
                    // unit variant's arm is the bare discriminant, which
                    // cannot be projected into.
                    stmt::Expr::Match(decode) if has_data => {
                        stmt::Expr::eq(*decode.subject, stmt::Expr::Value(disc_value))
                    }
                    // Data-carrying, in value form: project([0]) to extract
                    // the discriminant from the record.
                    lowered_expr if has_data => stmt::Expr::eq(
                        stmt::Expr::project(lowered_expr, [0usize]),
                        stmt::Expr::Value(disc_value),
                    ),
                    // Unit-only: compare directly
                    lowered_expr => stmt::Expr::eq(lowered_expr, stmt::Expr::Value(disc_value)),
                };
            }
            stmt::Expr::Variant(e) => {
                // The selected variant's payload. The base lowers to the
                // enum's decode — a `Match` on the discriminant column whose
                // arms hold `Record([disc, field columns...])` — and the
                // selection takes the matching arm's fields, discriminant
                // dropped, so the projections above it index the variant's
                // fields directly. No check is emitted here: the predicate
                // carries its own `is_variant` guard, lowered separately.
                let disc_value = self
                    .schema()
                    .app
                    .model(e.variant.model)
                    .as_embedded_enum_unwrap()
                    .variants[e.variant.index]
                    .discriminant
                    .clone();

                self.visit_expr_mut(&mut e.base);

                *expr = variant_payload(e.base.take(), &disc_value);
            }
            stmt::Expr::Project(project)
                if let stmt::Expr::Incoming(stmt::ExprIncoming::Model(model)) =
                    project.base.as_ref() =>
            {
                let (table, column) = {
                    let mapping = self.schema().mapping_for(*model);
                    let mapped = mapping
                        .resolve_field_mapping(&project.projection)
                        .expect("incoming upsert field must map to a column");
                    let mut columns = mapped.columns();
                    let (column, _) = columns
                        .next()
                        .expect("incoming upsert field has no database column");
                    assert!(
                        columns.next().is_none(),
                        "incoming() does not yet support column-expanded embedded fields"
                    );
                    (mapping.table, column)
                };
                debug_assert_eq!(table, column.table);
                *project.base = stmt::ExprIncoming::table(table).into();
                project.projection = stmt::Projection::from_index(column.index);
            }
            // A null-check on an optional `belongs_to` path checks its foreign
            // key.
            stmt::Expr::IsNull(e)
                if self.cx.is_statement()
                    && let Some(key) = self.relation_key(&e.expr) =>
            {
                *expr = self.lower_relation_null_check(key, e.negated);
            }
            // A null-check on an `Option<Embed>` field reduces to a null-check on
            // the embed's head column instead of distributing the check over
            // every flattened column. The head column is `NULL` for `None`, so
            // for `Account::fields().contact().is_none()` (an `Option<enum>`)
            // this emits `contact IS NULL` rather than checking each variant
            // column. Normalization expands `.is_some()` to `Not(IsNull(..))`,
            // so the surrounding `Not` yields `contact IS NOT NULL`. Scalar
            // `Option` and non-nullable fields fall through to the normal
            // reference lowering below.
            //
            // Only fires for WHERE-clause predicates (`Statement` context),
            // where a field reference lowers to a column. The `model_to_table`
            // encode wraps `is_not_null(field)` over the head column too; in the
            // `InsertRow` encode context the field reference must resolve to the
            // row value (and `is_null` then folds), so this rewrite must not
            // intercept it. (The UPDATE encode substitutes the value before
            // re-visiting, so the inner is no longer a field reference there.)
            stmt::Expr::IsNull(e) => {
                let negated = e.negated;
                let head_column = match &*e.expr {
                    stmt::Expr::Reference(stmt::ExprReference::Field { nesting, index })
                        if self.cx.is_statement() =>
                    {
                        // The head column whose null-ness is the option's
                        // none-ness: a struct embed's presence column, or an
                        // enum embed's (nullable) discriminant column. A
                        // non-nullable embed's `is_null` is already folded to
                        // `false` in simplify, so reaching here implies nullable.
                        self.mapping_at_unwrap(*nesting)
                            .fields
                            .get(*index)
                            .and_then(|f| match f {
                                mapping::Field::Struct(fs) => fs.presence.map(|p| p.index),
                                mapping::Field::Enum(fe) => Some(fe.discriminant.column.index),
                                _ => None,
                            })
                            .map(|column| (*nesting, column))
                    }
                    _ => None,
                };

                if let Some((nesting, column)) = head_column {
                    let mut col_ref = stmt::Expr::column(stmt::ExprColumn {
                        nesting,
                        table: 0,
                        column,
                    });
                    self.visit_expr_mut(&mut col_ref);
                    *expr = if negated {
                        stmt::Expr::is_not_null(col_ref)
                    } else {
                        stmt::Expr::is_null(col_ref)
                    };
                } else {
                    stmt::visit_mut::visit_expr_mut(self, expr);
                }
            }
            stmt::Expr::Reference(expr_reference) => {
                match expr_reference {
                    stmt::ExprReference::Field { nesting, index } => {
                        *expr = self.lower_expr_field(*nesting, *index);
                        self.visit_expr_mut(expr);
                    }
                    stmt::ExprReference::Model { .. } => todo!(),
                    stmt::ExprReference::Column(expr_column) => {
                        if expr_column.nesting > 0 {
                            let source_id = self.scope_stmt_id();
                            let target_id = self.resolve_stmt_id(expr_column.nesting);

                            // A relation subquery can use a constant assigned by
                            // the enclosing update without reading its returned row.
                            if let Some(update_assignments) =
                                self.state.update_returning.get(&target_id)
                                && let Some(stmt::Assignment::Set(assigned_value)) =
                                    update_assignments.get(&[expr_column.column])
                                && assigned_value.is_const()
                            {
                                *expr = assigned_value.clone();
                                return;
                            }

                            // the current scope ID should also be the top of the stack
                            debug_assert_eq!(self.state.scopes.len(), self.scope_id + 1);

                            // The statement is not independent. Walk up the
                            // scope stack until the referened target statement
                            // and flag any intermediate statements as also not
                            // indepdnendent.
                            for scope in self.state.scopes.iter().rev() {
                                if scope.stmt_id == target_id {
                                    break;
                                }

                                self.state.hir[scope.stmt_id].independent = false;
                            }

                            let position = self.new_ref(source_id, target_id, *expr_reference);

                            // Using ExprArg as a placeholder. It will be rewritten
                            // later.
                            *expr = stmt::Expr::arg(position);
                        }
                    }
                }
            }
            stmt::Expr::Stmt(_) => {
                let stmt::Expr::Stmt(mut expr_stmt) = expr.take() else {
                    panic!()
                };

                // Expr::Stmt subqueries are valid in returning expressions (e.g.,
                // INCLUDE preloading) and in VALUES bodies of batch queries.
                debug_assert!(
                    self.cx.is_returning() || matches!(self.cx, LoweringContext::Statement),
                    "cx={:#?}",
                    self.cx,
                );

                // For now, we assume nested sub-statements cannot be executed on the
                // target database. Eventually, we will need to make this smarter.
                let source_id = self.scope_stmt_id();
                let target_id = self.scope_statement(|child| {
                    visit_mut::visit_expr_stmt_mut(child, &mut expr_stmt);
                });

                // Post-lower simplify. The sub-statement detaches into its own
                // HIR entry (`new_sub_statement`), so the parent statement's
                // post-lowering simplify never sees it — the heavyweight rules
                // (e.g. the schema-directed `#[document]` cast folding) must
                // run here.
                self.state.engine.simplify_stmt(&mut *expr_stmt.stmt);

                *expr = self.new_sub_statement(source_id, target_id, expr_stmt.stmt);

                if self.state.hir[target_id].independent {
                    self.curr_stmt_info()
                        .add_dep(target_id, hir::DepKind::Statement);
                }
            }
            stmt::Expr::Exists(_) if !self.capability().sql() => {
                let stmt::Expr::Exists(mut expr_exists) = expr.take() else {
                    panic!()
                };

                // Extract the EXISTS subquery into a sub-statement so the
                // executor can evaluate the condition in memory.
                let source_id = self.scope_stmt_id();
                let target_id = self.scope_statement(|child| {
                    child.visit_stmt_query_mut(&mut expr_exists.subquery);
                });

                let mut stmt = stmt::Statement::Query(*expr_exists.subquery);
                // Post-lower simplify. The sub-statement detaches into its own
                // HIR entry (`new_sub_statement`), so the parent statement's
                // post-lowering simplify never sees it — the heavyweight rules
                // must run here.
                self.state.engine.simplify_stmt(&mut stmt);

                let arg = self.new_sub_statement(source_id, target_id, Box::new(stmt));

                if self.state.hir[target_id].independent {
                    self.curr_stmt_info()
                        .add_dep(target_id, hir::DepKind::Statement);
                }

                // The sub-statement result is a list of rows. Wrap it in
                // a single-row VALUES query so the evaluator unwraps the
                // outer list, letting EXISTS check the inner row count.
                let mut subquery = stmt::Query::values(arg);
                subquery.single = true;
                *expr = stmt::Expr::Exists(stmt::ExprExists {
                    subquery: Box::new(subquery),
                });
            }
            _ => {
                // Recurse down the statement tree
                stmt::visit_mut::visit_expr_mut(self, expr);
            }
        }
    }

    fn visit_insert_target_mut(&mut self, i: &mut stmt::InsertTarget) {
        match i {
            stmt::InsertTarget::Scope(_) => todo!("stmt={i:#?}"),
            stmt::InsertTarget::Model(model_id) => {
                let mapping = self.schema().mapping_for(model_id);
                *i = stmt::InsertTable {
                    table: mapping.table,
                    columns: mapping.columns.clone(),
                }
                .into();
            }
            _ => todo!(),
        }
    }

    fn visit_update_target_mut(&mut self, i: &mut stmt::UpdateTarget) {
        match i {
            stmt::UpdateTarget::Query(_) => todo!("update_target={i:#?}"),
            stmt::UpdateTarget::Model(model_id) => {
                let table_id = self.schema().table_id_for(model_id);
                *i = stmt::UpdateTarget::table(table_id);
            }
            stmt::UpdateTarget::Table(_) => {}
        }
    }

    fn visit_expr_stmt_mut(&mut self, i: &mut stmt::ExprStmt) {
        // Delegate to the default visitor which dispatches to
        // visit_stmt_insert_mut, visit_stmt_query_mut, etc.
        stmt::visit_mut::visit_expr_stmt_mut(self, i);
    }

    fn visit_returning_mut(&mut self, i: &mut stmt::Returning) {
        if let stmt::Returning::Model { include } = i {
            // Start from the schema's pre-computed default returning — every
            // Deferred fields, top-level or nested, are already `Null`.
            // `process_top_level_includes` then splices loaded forms in for
            // the fields named by include paths (and for every deferred field
            // when this is an `INSERT ... RETURNING`).
            let mut returning = self.mapping_unwrap().default_returning.clone();
            let mut include_paths = std::mem::take(include);
            let is_insert = self.cx.is_insert();

            self.prepare_model_returning_for_context(&mut returning, &mut include_paths, is_insert);
            self.process_top_level_includes(returning.as_record_mut_unwrap(), &include_paths);

            *i = stmt::Returning::Project(returning);
        }

        if self.model().is_some()
            && let stmt::Returning::Project(value) = i
        {
            // Expand relation projections while they still refer to app fields.
            // The normal returning pass replaces them with mapped expressions.
            self.lower_returning().process_projected_returning(value);
        }

        // For multi-row INSERT returning, visit each row with its row index so
        // that sub-statements (e.g., child INSERTs for HasOne relations) capture
        // the correct parent row index via scope_statement.
        if matches!(&self.cx, LoweringContext::Insert(..))
            && let stmt::Returning::Expr(stmt::Expr::List(list)) = i
        {
            for (index, item) in list.items.iter_mut().enumerate() {
                self.lower_returning_for_row(index).visit_expr_mut(item);
            }
            return;
        }

        stmt::visit_mut::visit_returning_mut(&mut self.lower_returning(), i);
    }

    fn visit_stmt_delete_mut(&mut self, stmt: &mut stmt::Delete) {
        // Create a new expr scope for the statement, and lower all parts
        // *except* the source field (since it is borrowed).
        let mut lower = self.scope_expr(&stmt.from);

        // Before lowering, handle cascading deletes
        lower.plan_stmt_delete_relations(stmt);

        lower.visit_filter_mut(&mut stmt.filter);

        if let Some(order_by) = &mut stmt.order_by {
            lower.visit_order_by_mut(order_by);
        }

        if let Some(limit) = &mut stmt.limit {
            lower.visit_limit_mut(limit);
        }

        if let Some(expr) = &mut stmt.condition.expr {
            lower.visit_expr_mut(expr);
        }

        if let Some(returning) = &mut stmt.returning {
            lower.visit_returning_mut(returning);
        }

        lower.apply_lowering_filter_constraint(&mut stmt.filter);

        self.visit_source_mut(&mut stmt.from);
    }

    fn visit_stmt_insert_mut(&mut self, stmt: &mut stmt::Insert) {
        // First, if an insertion scope is specified, lower the scope to be just "model"
        self.apply_insert_scope(&mut stmt.target, &mut stmt.source);

        let sql = self.state.engine.capability.sql();
        if let Err(err) = upsert::normalize(stmt, !sql) {
            self.state.errors.push(err);
            return;
        }

        self.state.insert_stmts.push(self.scope_stmt_id());

        // Create a new expr scope for the statement, and lower all parts
        // *except* the target field (since it is borrowed).
        let mut lower = self.lower_insert(&stmt.target);

        if let Some(upsert) = &mut stmt.upsert {
            if let stmt::UpsertTarget::Fields(fields) = &upsert.target {
                let mapping = lower.mapping_unwrap();
                let mut columns = Vec::new();
                for field in fields {
                    let mapped = mapping
                        .resolve_field_mapping(field)
                        .expect("upsert target must map to database columns");
                    columns.extend(mapped.columns().map(|(column, _)| column));
                }
                upsert.target = stmt::UpsertTarget::Columns(columns);
            }
            if upsert.action == stmt::UpsertAction::Update {
                let version = lower.inject_version_increment(&mut upsert.shared);
                if !sql && let Some(projection) = version {
                    upsert.defaults.set(projection, stmt::Value::U64(0));
                }
            }
            lower.visit_assignments_mut(&mut upsert.shared);
            lower.visit_assignments_mut(&mut upsert.defaults);
            lower.visit_assignments_mut(&mut upsert.update_defaults);
        }

        // Returning lowering rewrites `Model` to `Project`, so preserve the
        // caller's original request for insert relation planning.
        let returns_model = stmt
            .returning
            .as_ref()
            .is_some_and(stmt::Returning::is_model);
        if let Some(returning) = &mut stmt.returning {
            lower.visit_returning_mut(returning);
        }

        // Preprocess the insertion source (values usually)
        // `DO NOTHING RETURNING` legitimately produces zero rows. Keep its
        // returning clause as a projection over the database result so the
        // normal single-statement boundary can turn an empty list into
        // `Value::Null` (and therefore `Option::None`). Converting it to an
        // expression would project row zero eagerly and panic on conflict.
        let preserve_returning_projection = stmt
            .upsert
            .as_ref()
            .is_some_and(|upsert| upsert.action == stmt::UpsertAction::Ignore);
        lower.preprocess_insert_values(
            &mut stmt.source,
            &mut stmt.returning,
            preserve_returning_projection,
            returns_model,
        );

        // Lower the insertion source
        lower.visit_stmt_query_mut(&mut stmt.source);

        if let Some(returning) = &mut stmt.returning {
            lower.visit_returning_mut(returning);
            if stmt.upsert.is_none() {
                lower.constantize_insert_returning(returning, &stmt.source);
            }

            if stmt.source.single
                && let stmt::Returning::Expr(expr) = &returning
            {
                // Not strictly true, but there is nothing that needs to
                // return a list at this point for a "single" query. If this
                // is ever needed, remove the assertion.
                debug_assert!(!expr.is_list());
            }
        }

        self.visit_insert_target_mut(&mut stmt.target);

        let popped = self.state.insert_stmts.pop();
        debug_assert_eq!(popped, Some(self.scope_stmt_id()));
    }

    fn visit_stmt_query_mut(&mut self, stmt: &mut stmt::Query) {
        let mut lower = self.scope_expr(&stmt.body);

        if let Some(with) = &mut stmt.with {
            lower.visit_with_mut(with);
        }

        if let Some(order_by) = &mut stmt.order_by {
            lower.visit_order_by_mut(order_by);
        }

        if let Some(limit) = &mut stmt.limit {
            lower.visit_limit_mut(limit);
        }

        self.visit_expr_set_mut(&mut stmt.body);

        self.rewrite_offset_after_as_filter(stmt);
    }

    fn visit_stmt_select_mut(&mut self, stmt: &mut stmt::Select) {
        let mut lower = self.scope_expr(&stmt.source);

        lower.visit_filter_mut(&mut stmt.filter);
        if let Some(group_by) = &mut stmt.group_by {
            lower.visit_group_by_mut(group_by);
        }
        lower.visit_returning_mut(&mut stmt.returning);
        lower.apply_lowering_filter_constraint(&mut stmt.filter);

        self.visit_source_mut(&mut stmt.source);
    }

    fn visit_stmt_update_mut(&mut self, stmt: &mut stmt::Update) {
        let mut lower = self.scope_expr(&stmt.target);

        let mut returning_changed = false;

        // Before lowering children, convert the "Changed" returning statement
        // to an expression referencing changed fields.
        if let Some(returning) = &mut stmt.returning
            && returning.is_changed()
        {
            returning_changed = true;

            if let Some(model) = lower.model() {
                let mapping = lower.mapping_unwrap();

                // Step 1 — build a mask of all primitives being changed by
                // OR-ing each assigned field's coverage mask together.
                let mut changed_bits = stmt::PathFieldSet::new();
                for projection in stmt.assignments.keys() {
                    if let Some(mf) = mapping.resolve_field_mapping(projection) {
                        changed_bits |= mf.field_mask();
                    }
                }

                // Step 2 — build the returning expression.
                *returning = stmt::Returning::Project(build_update_returning(
                    model.id,
                    None,
                    &mapping.fields,
                    &changed_bits,
                ));
            }
        }

        // Plan relations
        lower.plan_stmt_update_relations(
            &mut stmt.assignments,
            &stmt.filter,
            &mut stmt.returning,
            returning_changed,
        );

        // A versionable model bumps its OCC counter on every update. The
        // instance path sets the counter explicitly in generated code,
        // alongside the `version == <last read>` condition — only it knows the
        // value the caller last loaded. A query-based update leaves the counter
        // unset, so the engine injects the relative `version = version + 1`
        // here. Upsert conflict updates use the same injection helper from the
        // insert lowering path.
        //
        // Injecting after the `Changed` returning projection is built above
        // keeps the engine-managed counter out of the returning clause. A
        // relative `+1` is not constantizable; leaving it in the returning
        // would force a per-row read-back that the multi-row DynamoDB transact
        // path cannot serve. The counter still advances in the database — a
        // query update just doesn't read it back (it discards its result).
        let _ = lower.inject_version_increment(&mut stmt.assignments);

        lower.visit_assignments_mut(&mut stmt.assignments);
        lower.visit_filter_mut(&mut stmt.filter);

        if let Some(expr) = &mut stmt.condition.expr {
            lower.visit_expr_mut(expr);
        }

        if let Some(returning) = &mut stmt.returning {
            let update_stmt_id = lower.scope_stmt_id();
            // Relation subqueries may replace references to this update with
            // constants from assignments lowered to column indices.
            lower
                .state
                .update_returning
                .insert(update_stmt_id, std::mem::take(&mut stmt.assignments));
            if returning_changed {
                lower.process_update_embedded_relations(returning);
            }
            lower.visit_returning_mut(returning);
            // Restore assignments after relation loads finish lowering.
            stmt.assignments = lower
                .state
                .update_returning
                .swap_remove(&update_stmt_id)
                .expect("update assignments registered while lowering returning");
            // Use the lowered assignments (which are now column-indexed)
            returning::constantize_update_returning(lower.expr_cx, returning, &stmt.assignments);
        }

        self.visit_update_target_mut(&mut stmt.target);
    }

    fn visit_source_mut(&mut self, stmt: &mut stmt::Source) {
        if let stmt::Source::Model(source_model) = stmt {
            debug_assert!(source_model.via.is_none(), "TODO");

            let table_id = self.schema().table_id_for(source_model.id);
            *stmt = stmt::Source::table(table_id);
        }
    }

    fn visit_values_mut(&mut self, stmt: &mut stmt::Values) {
        if self.cx.is_insert()
            && let Some(mapping) = self.mapping()
        {
            for row in &mut stmt.rows {
                let mut lowered = mapping.model_to_table.clone();
                self.lower_insert_row(row)
                    .visit_expr_record_mut(&mut lowered);

                *row = lowered.into();
            }

            return;
        }

        visit_mut::visit_values_mut(self, stmt);
    }
}

impl<'a, 'b> LowerStatement<'a, 'b> {
    /// App-level operand rewrite for `eq` and `ne` binary ops.
    ///
    /// `Reference::Model { nesting }` becomes a reference to the model's
    /// primary-key field; a `BelongsTo` field reference becomes a reference
    /// to the relation's foreign-key field; a path to a `belongs_to` inside
    /// an embedded type becomes the projection of its key field(s). All
    /// rewrites only match on app-level shapes; after the surrounding
    /// lowering walk converts the references to columns, this method has
    /// nothing to rewrite.
    ///
    /// Must fire before the operand's children are visited, since lowering
    /// otherwise replaces the field reference with a column reference and
    /// the rewrite has no app-level shape to match on.
    fn rewrite_eq_operand(&self, operand: &mut stmt::Expr) {
        let stmt::Expr::Reference(expr_reference) = operand else {
            self.rewrite_embedded_relation_operand(operand);
            return;
        };

        match &*expr_reference {
            stmt::ExprReference::Model { nesting } => {
                let nesting = *nesting;
                let model = self
                    .expr_cx
                    .resolve_expr_reference(expr_reference)
                    .as_model_unwrap();

                *operand = key_field_refs(nesting, model.primary_key.fields.iter().copied());
            }
            stmt::ExprReference::Field { nesting, .. } => {
                let nesting = *nesting;
                let field = self
                    .expr_cx
                    .resolve_expr_reference(expr_reference)
                    .as_field_unwrap();

                match &field.ty {
                    app::FieldTy::Primitive(_) | app::FieldTy::Embedded(_) => {}
                    app::FieldTy::Has(_) | app::FieldTy::Via(_) => todo!(),
                    app::FieldTy::BelongsTo(rel) => {
                        *operand = key_field_refs(
                            nesting,
                            rel.foreign_key.fields.iter().map(|fk| fk.source),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// The foreign key of the `belongs_to` relation that `operand` ends at:
    /// a field reference for a single-column key, a record of them for a
    /// composite key.
    fn relation_key(&self, operand: &stmt::Expr) -> Option<stmt::Expr> {
        let stmt::Expr::Reference(reference @ stmt::ExprReference::Field { nesting, .. }) = operand
        else {
            return self.embedded_relation_key(operand);
        };
        let app::FieldTy::BelongsTo(rel) = &self
            .expr_cx
            .resolve_expr_reference(reference)
            .as_field_unwrap()
            .ty
        else {
            return None;
        };

        Some(key_field_refs(
            *nesting,
            rel.foreign_key.fields.iter().map(|fk| fk.source),
        ))
    }

    /// Lowers a null check on an optional `belongs_to` path to null checks on
    /// each part of its foreign `key`. The relation is absent when any part
    /// is absent, since loading it requires the whole key.
    fn lower_relation_null_check(&mut self, key: stmt::Expr, negated: bool) -> stmt::Expr {
        let parts = match key {
            stmt::Expr::Record(record) => record.fields,
            key => vec![key],
        };
        let mut lowered = if negated {
            stmt::Expr::and_from_vec(parts.into_iter().map(stmt::Expr::is_not_null).collect())
        } else {
            stmt::Expr::or_from_vec(parts.into_iter().map(stmt::Expr::is_null).collect())
        };

        self.visit_expr_mut(&mut lowered);
        lowered
    }

    /// Substitute the projection of the relation's key field(s) for a path
    /// ending at a `belongs_to` inside an embedded type, in place. The
    /// analogue of `rewrite_eq_operand`'s `BelongsTo` arm for relations
    /// inside embedded types; a path continuing into the relation's target
    /// is a predicate on the target, lifted by `LiftInSubquery` before
    /// lowering. The key expression keeps the path's variant selections, so
    /// the `is_variant` guards the typed layer fixed next to the comparison
    /// still scope it (see `relation_expr::resolve`).
    ///
    /// Returns whether the operand was substituted.
    fn rewrite_embedded_relation_operand(&self, operand: &mut stmt::Expr) -> bool {
        let Some(key) = self.embedded_relation_key(operand) else {
            return false;
        };

        *operand = key;
        true
    }

    /// The foreign key of the `belongs_to` inside an embedded type that the
    /// path `operand` ends at.
    fn embedded_relation_key(&self, operand: &stmt::Expr) -> Option<stmt::Expr> {
        relation_expr::resolve(&self.expr_cx, operand)
            .filter(|relation| relation.is_endpoint())
            .and_then(|relation| relation.key_expr())
    }

    /// App-level rewrite for the LHS of an `IN`-list expression:
    /// `Reference::Model { nesting } IN list` becomes `<pk_field> IN list`,
    /// and `<embedded-relation-path> IN list` becomes
    /// `<key projection> IN list`. The list holds model values, which the
    /// typed layer already reduced to their keys.
    ///
    /// Must fire before the LHS is walked, since walking lowers the model
    /// reference into a column reference and the rewrite has nothing to
    /// match on.
    fn rewrite_in_list_model_operand(&self, expr: &mut stmt::ExprInList) {
        if self.rewrite_embedded_relation_operand(&mut expr.expr) {
            return;
        }

        let (nesting, pk_field_id) = {
            let stmt::Expr::Reference(expr_ref @ stmt::ExprReference::Model { nesting }) =
                &*expr.expr
            else {
                return;
            };
            let nesting = *nesting;
            let model = self
                .expr_cx
                .resolve_expr_reference(expr_ref)
                .as_model_unwrap();
            let [pk_field_id] = &model.primary_key.fields[..] else {
                todo!()
            };
            (nesting, *pk_field_id)
        };

        let schema = self.expr_cx.schema();
        let pk = schema.app.field(pk_field_id);

        // Sanity-check the RHS shape against the PK type.
        match &mut *expr.list {
            stmt::Expr::List(expr_list) => {
                for item in &mut expr_list.items {
                    match item {
                        stmt::Expr::Value(value) => {
                            assert!(value.is_a(&schema.app, &pk.ty.as_primitive_unwrap().ty));
                        }
                        _ => todo!("{item:#?}"),
                    }
                }
            }
            stmt::Expr::Value(stmt::Value::List(values)) => {
                for value in values {
                    assert!(value.is_a(&schema.app, &pk.ty.as_primitive_unwrap().ty));
                }
            }
            _ => todo!("expr={expr:#?}"),
        }

        *expr.expr = stmt::Expr::ref_field(nesting, pk.id());
    }

    fn lower_expr_binary_op(
        &mut self,
        op: stmt::BinaryOp,
        lhs: &mut stmt::Expr,
        rhs: &mut stmt::Expr,
    ) -> Option<stmt::Expr> {
        self.lower_comparison(op, lhs, rhs).or_else(|| {
            self.cx
                .is_statement()
                .then(|| option_semantics::comparison(&self.expr_cx, op, lhs, rhs))
                .flatten()
        })
    }

    /// Lowers the operands of `lhs <op> rhs` without the Option semantics for
    /// operands that may be absent, which [`Self::lower_expr_binary_op`] adds.
    fn lower_comparison(
        &mut self,
        op: stmt::BinaryOp,
        lhs: &mut stmt::Expr,
        rhs: &mut stmt::Expr,
    ) -> Option<stmt::Expr> {
        match (&mut *lhs, &mut *rhs) {
            (stmt::Expr::Value(stmt::Value::Null), _)
            | (_, stmt::Expr::Value(stmt::Value::Null)) => {
                option_semantics::none_comparison(op, lhs, rhs)
            }
            // Record-vs-record decomposition for eq/ne. Embedded fields lower
            // to record expressions, so a comparison like
            // `Record([cast(col, T)]) == Record([val])` only exposes the
            // cast (and the cast-stripping rule below) once the record is
            // split per-element. Recurse into each pair so cast handling
            // fires.
            //
            // Mirrors the two record shapes handled in `simplify_expr_binary_op`:
            // both sides `Expr::Record`, or one side folded to
            // `Expr::Value(Value::Record)`.
            (stmt::Expr::Record(lhs_rec), stmt::Expr::Record(rhs_rec))
                if (op.is_eq() || op.is_ne()) && lhs_rec.len() == rhs_rec.len() =>
            {
                Some(self.combine_record_op(
                    op,
                    std::mem::take(&mut lhs_rec.fields),
                    std::mem::take(&mut rhs_rec.fields),
                ))
            }
            (stmt::Expr::Record(rec), stmt::Expr::Value(stmt::Value::Record(val_rec)))
            | (stmt::Expr::Value(stmt::Value::Record(val_rec)), stmt::Expr::Record(rec))
                if (op.is_eq() || op.is_ne()) && rec.len() == val_rec.len() =>
            {
                let val_exprs = std::mem::take(&mut val_rec.fields)
                    .into_iter()
                    .map(stmt::Expr::Value)
                    .collect();
                Some(self.combine_record_op(op, std::mem::take(&mut rec.fields), val_exprs))
            }
            (stmt::Expr::Cast(expr_cast), other) | (other, stmt::Expr::Cast(expr_cast)) => {
                // Expand decodes of embedded values into guarded comparisons so
                // each cast operand can use the database's stored type.
                if expr_is_enum_decode(other) {
                    let comparison = stmt::Expr::binary_op(lhs.clone(), op, rhs.clone());
                    let mut expanded_comparison = comparison.clone();
                    Simplify::with_context(self.expr_cx, self.capability())
                        .visit_expr_mut(&mut expanded_comparison);
                    // Simplification also expands optional struct decodes.
                    // Revisit only after it makes progress to prevent recursion.
                    if expanded_comparison != comparison {
                        self.visit_expr_mut(&mut expanded_comparison);
                        return Some(expanded_comparison);
                    }
                    return None;
                }

                let target_ty = self.capability().native_type_for(&expr_cast.ty);
                self.cast_expr(lhs, &target_ty);
                self.cast_expr(rhs, &target_ty);
                None
            }
            _ => None,
        }
    }

    /// Combines per-element comparisons of two record-shaped operands into a
    /// single boolean expression: AND for `eq`, OR for `ne`. Each pair is
    /// recursed through `lower_expr_binary_op` so any inner cast handling
    /// fires as if the comparison had been written elementwise.
    fn combine_record_op(
        &mut self,
        op: stmt::BinaryOp,
        lhs_fields: Vec<stmt::Expr>,
        rhs_fields: Vec<stmt::Expr>,
    ) -> stmt::Expr {
        let comparisons: Vec<_> = lhs_fields
            .into_iter()
            .zip(rhs_fields)
            .map(|(mut l, mut r)| {
                self.lower_expr_binary_op(op, &mut l, &mut r)
                    .unwrap_or_else(|| stmt::Expr::binary_op(l, op, r))
            })
            .collect();

        if op.is_eq() {
            stmt::Expr::and_from_vec(comparisons)
        } else {
            stmt::Expr::or_from_vec(comparisons)
        }
    }

    /// Lower the LHS and RHS of an `IN (subquery)` in place. When both sides
    /// are records of equal arity (as produced for composite-key FK
    /// comparisons) the per-element lowering is applied pair-wise so
    /// element-level transforms (NULLs, casts) still fire while the
    /// surrounding `IN` is preserved. Otherwise a single binary-op lowering
    /// is applied across both sides.
    fn lower_in_subquery_operands(&mut self, lhs: &mut stmt::Expr, rhs: &mut stmt::Expr) {
        if let (stmt::Expr::Record(lhs_rec), stmt::Expr::Record(rhs_rec)) = (&mut *lhs, &mut *rhs)
            && lhs_rec.len() == rhs_rec.len()
        {
            for (l, r) in lhs_rec.fields.iter_mut().zip(rhs_rec.fields.iter_mut()) {
                let maybe_res = self.lower_comparison(stmt::BinaryOp::Eq, l, r);
                assert!(maybe_res.is_none(), "TODO");
            }
        } else {
            let maybe_res = self.lower_comparison(stmt::BinaryOp::Eq, lhs, rhs);
            assert!(maybe_res.is_none(), "TODO");
        }
    }

    /// Lowers the `IN` list `expr` in place.
    fn lower_in_list(&mut self, expr: &mut stmt::Expr) {
        let stmt::Expr::InList(e) = expr else {
            unreachable!()
        };
        self.visit_expr_in_list_mut(e);
        self.reshape_in_list(expr);
    }

    /// Rewrites the `IN` list `expr`, whose operands are lowered, into the
    /// shape the target database takes.
    fn reshape_in_list(&mut self, expr: &mut stmt::Expr) {
        let stmt::Expr::InList(e) = expr else {
            unreachable!()
        };

        if let Some(lowered) = self.lower_expr_in_list(&mut e.expr, &mut e.list) {
            *expr = lowered;
        }

        // PostgreSQL-style: `x IN (a, b, c)` → `x = ANY($1)` with the
        // list bound as a single array param.
        if let stmt::Expr::InList(e) = expr
            && self.supports_any_rewrite()
            && in_list_is_value_list(e)
        {
            let stmt::Expr::InList(e) = expr.take() else {
                unreachable!()
            };
            *expr = stmt::Expr::any_op(*e.expr, stmt::BinaryOp::Eq, *e.list);
        }
    }

    /// Lowers a predicate under `NOT` in place, returning the condition under
    /// which the negation holds because the predicate's subject is absent.
    /// The condition is taken once the operands are lowered and before an
    /// `IN` list changes shape.
    fn lower_negated_predicate(&mut self, predicate: &mut stmt::Expr) -> Option<stmt::Expr> {
        if let stmt::Expr::InList(e) = predicate {
            self.visit_expr_in_list_mut(e);
        } else {
            self.visit_expr_mut(predicate);
        }

        let holds_when_absent = self
            .cx
            .is_statement()
            .then(|| option_semantics::negation_holds_when_absent(&self.expr_cx, predicate))
            .flatten();

        if matches!(predicate, stmt::Expr::InList(_)) {
            self.reshape_in_list(predicate);
        }

        holds_when_absent
    }

    fn lower_expr_in_list(
        &mut self,
        expr: &mut stmt::Expr,
        list: &mut stmt::Expr,
    ) -> Option<stmt::Expr> {
        if in_list_requires_equality_expansion(expr)
            && let Some(items) = take_in_list_items(list)
        {
            return Some(self.expand_in_list_equalities(expr, items));
        }

        if let stmt::Expr::Map(map) = list {
            self.lower_mapped_in_list(expr, map);
            return None;
        }

        if matches!(expr, stmt::Expr::Cast(_)) {
            self.lower_cast_in_list(expr, list);
            return None;
        }

        assert_lowered_in_list(expr, list);
        None
    }

    fn expand_in_list_equalities(
        &mut self,
        expr: &stmt::Expr,
        items: Vec<stmt::Expr>,
    ) -> stmt::Expr {
        let equalities = items.into_iter().map(|mut item| {
            let mut expr = expr.clone();
            self.lower_expr_binary_op(stmt::BinaryOp::Eq, &mut expr, &mut item)
                .unwrap_or_else(|| stmt::Expr::eq(expr, item))
        });

        stmt::Expr::or_from_vec(equalities.collect())
    }

    fn lower_mapped_in_list(&mut self, expr: &mut stmt::Expr, map: &mut stmt::ExprMap) {
        assert!(map.base.is_arg(), "TODO");

        let lowered = self.lower_comparison(stmt::BinaryOp::Eq, expr, &mut map.map);
        assert!(lowered.is_none(), "TODO");
    }

    fn lower_cast_in_list(&mut self, expr: &mut stmt::Expr, list: &mut stmt::Expr) {
        let stmt::Expr::Cast(cast) = expr else {
            unreachable!()
        };
        let target_ty = self.capability().native_type_for(&cast.ty);

        self.cast_expr(expr, &target_ty);

        match list {
            stmt::Expr::List(list) => {
                for item in &mut list.items {
                    self.cast_expr(item, &target_ty);
                }
            }
            stmt::Expr::Value(stmt::Value::List(items)) => {
                for item in items {
                    *item = target_ty
                        .cast(self.expr_cx.schema(), item.take())
                        .expect("failed to cast value");
                }
            }
            stmt::Expr::Arg(_) => {
                let arg = list.take();
                let cast = stmt::Expr::cast(stmt::Expr::arg(0), target_ty);
                *list = stmt::Expr::map(arg, cast);
            }
            _ => todo!("expr={expr:#?}; list={list:#?}"),
        }
    }

    fn apply_lowering_filter_constraint(&self, _filter: &mut stmt::Filter) {}

    fn lower_expr_field(&self, nesting: usize, index: usize) -> stmt::Expr {
        match self.cx {
            LoweringContext::Statement
            | LoweringContext::Returning(_)
            | LoweringContext::Insert(..) => {
                // Upsert update assignments are visited in the surrounding
                // Insert context. Their field references read the stored row;
                // proposed-row values use Expr::Incoming instead. Inserted
                // value rows use the separate InsertRow branch below.
                let mapping = self.mapping_at_unwrap(nesting);
                mapping.table_to_model.lower_expr_reference(nesting, index)
            }
            LoweringContext::InsertRow(row) => {
                // If nesting > 0, this references a parent scope, not the current row
                if nesting > 0 {
                    // Use Statement context to properly handle cross-statement references
                    let mapping = self.mapping_at_unwrap(nesting);
                    mapping.table_to_model.lower_expr_reference(nesting, index)
                } else {
                    row.entry(index).unwrap().to_expr()
                }
            }
        }
    }

    /// Returns the ArgId for the new reference
    fn new_ref(
        &mut self,
        source_id: hir::StmtId,
        target_id: hir::StmtId,
        mut expr_reference: stmt::ExprReference,
    ) -> usize {
        let stmt::ExprReference::Column(expr_column) = &mut expr_reference else {
            todo!()
        };

        // First, get the nesting so we can resolve the target statmeent
        let nesting = expr_column.nesting;

        // We only track references that point to statements being executed by
        // separate operations. References within the same operation are handled
        // by the target database.
        debug_assert!(nesting != 0, "expr_reference={expr_reference:#?}");

        // Set the nesting to zero as the stored ExprReference will be used from
        // the context of the *target* statement.
        expr_column.nesting = 0;

        let target = &mut self.state.hir[target_id];

        // The `batch_load_index` is the index for this reference in the row
        // returned from the target statement's ExecStatement operation. This
        // ExecStatement operation batch loads all records needed to execute
        // the full root statement.
        let (back_ref_column, _) = target
            .back_refs
            .entry(source_id)
            .or_default()
            .exprs
            .insert_full(expr_reference);

        // Create an argument for inputing the expr reference's value into the statement.
        let source = &mut self.state.hir[source_id];

        // See if an arg already exists
        for (i, arg) in source.args.iter().enumerate() {
            let hir::Arg::Ref {
                target_expr_ref, ..
            } = arg
            else {
                continue;
            };

            if *target_expr_ref == expr_reference {
                return i;
            }
        }

        let arg = source.args.len();

        source.args.push(hir::Arg::Ref {
            target_expr_ref: expr_reference,
            stmt_id: target_id,
            back_ref_column,
            nesting,
            data_load_input: Cell::new(None),
            returning_input: Cell::new(None),
            batch_load_index: if let Some(row_index) = self.state.scopes[self.scope_id].row_index {
                debug_assert_eq!(1, nesting, "TODO");
                Cell::new(Some(row_index))
            } else {
                Cell::new(None)
            },
        });

        arg
    }

    fn new_statement_info(&mut self) -> hir::StmtId {
        // Ambient dependencies and the ones inherited from the enclosing
        // statement are completion edges; `Effect` edges are never inherited.
        let mut deps: IndexMap<hir::StmtId, hir::DepKind> = self
            .state
            .dependencies
            .iter()
            .map(|&stmt_id| (stmt_id, hir::DepKind::Statement))
            .collect();

        for (&stmt_id, &kind) in &self.curr_stmt_info().deps {
            if kind == hir::DepKind::Statement {
                deps.insert(stmt_id, kind);
            }
        }

        self.state.hir.new_statement_info(deps)
    }

    /// Create a new sub-statement. Returns the argument position
    fn new_sub_statement(
        &mut self,
        source_id: hir::StmtId,
        target_id: hir::StmtId,
        stmt: Box<stmt::Statement>,
    ) -> stmt::Expr {
        self.state.hir[target_id].stmt = Some(stmt);
        self.new_dependency_arg(source_id, target_id)
    }

    /// Create a new argument on a dependent statement
    fn new_dependency_arg(&mut self, source_id: hir::StmtId, target_id: hir::StmtId) -> stmt::Expr {
        let source = &mut self.state.hir[source_id];
        let arg = source.args.len();
        source.args.push(hir::Arg::Sub {
            stmt_id: target_id,
            returning: self.cx.is_returning(),
            input: Cell::new(None),
            batch_load_index: Cell::new(None),
        });

        stmt::Expr::arg(arg)
    }

    /// Run the canonical pipeline (pre-lower simplify, lowering walk, post-lower
    /// simplify) on a synthesized sub-statement and stitch it onto the parent
    /// as an `Expr::Arg`.
    ///
    /// Used at sites where lowering itself synthesizes a new statement to embed
    /// in the parent's `Returning` (include subqueries, child inserts for
    /// relation planning).  Equivalent to a recursive `lower_stmt` call that
    /// passes through the `Expr::Stmt` arm in `visit_expr_mut`, but expressed
    /// directly so the synthesized statement does not have to round-trip
    /// through an `Expr::Stmt` placeholder.
    fn lower_sub_stmt(&mut self, stmt: stmt::Statement) -> stmt::Expr {
        let source_id = self.scope_stmt_id();
        let mut stmt = Box::new(stmt);

        let target_id = self.scope_statement(|child| {
            // A `LIMIT` here caps rows per parent row (`.include(...).limit(n)`),
            // but the planner batch-loads every parent's children with one
            // query, where a `LIMIT` would cap the whole batch. Move it off the
            // statement before anything else can see it.
            child.take_per_parent_limit(&mut stmt);
            // Via-association rewrite: `Source::Model { via }` becomes an
            // explicit WHERE filter so the lowering walk only sees rewritten
            // sources.  The IN-subquery lift fires next so non-walk code
            // paths see the lifted form.  The eq/ne operand rewrite
            // (model→PK, BelongsTo→FK) fires inside the lowering walk via
            // `LowerStatement::visit_expr_binary_op_mut`.
            association::RewriteVia::new(child.expr_cx).rewrite(&mut stmt);
            lift_in_subquery::LiftInSubquery::new(
                child.expr_cx,
                child.state.engine.capability.sql(),
            )
            .rewrite(&mut stmt);
            // Combine compatible IN subqueries before the lowering walk
            // extracts them into separate NoSQL statements.
            Simplify::with_context(child.expr_cx, child.state.engine.capability)
                .visit_mut(&mut *stmt);
            // Lowering walk.
            child.visit_stmt_mut(&mut stmt);
            // Post-lower simplify: heavyweight rules on the lowered tree.
            child.state.engine.simplify_stmt(&mut *stmt);
        });

        // Sub-statements built via this helper always live in the parent's
        // Returning clause (include subqueries, child inserts for relation
        // planning).  Force the new `Arg::Sub`'s `returning` flag accordingly:
        // `plan_nested_merge` keys off `returning: true` to discover include
        // subqueries, and the line-399 `Expr::Stmt` arm gets the same flag
        // because it fires during the parent's Returning walk.
        let saved_cx = std::mem::replace(&mut self.cx, LoweringContext::Returning(None));
        let arg = self.new_sub_statement(source_id, target_id, stmt);
        self.cx = saved_cx;

        if self.state.hir[target_id].independent {
            self.curr_stmt_info()
                .add_dep(target_id, hir::DepKind::Statement);
        }

        arg
    }

    /// Moves a returning sub-statement's `LIMIT` off the statement and onto
    /// [`hir::StatementInfo::per_parent_limit`] and
    /// [`hir::StatementInfo::per_parent_offset`], where `NestedMerge` applies
    /// them per parent row while merging.
    fn take_per_parent_limit(&mut self, stmt: &mut stmt::Statement) {
        let stmt::Statement::Query(query) = stmt else {
            return;
        };
        let Some(limit) = query.limit.take() else {
            return;
        };
        let stmt::Limit::Offset(limit_offset) = limit else {
            todo!("cursor pagination on an `.include(...)` query")
        };
        let limit = as_include_limit_literal(&limit_offset.limit, "limit");
        let offset = limit_offset
            .offset
            .as_ref()
            .map(|offset| as_include_limit_literal(offset, "offset"));

        let stmt_info = self.curr_stmt_info();
        stmt_info.per_parent_limit = Some(limit);
        stmt_info.per_parent_offset = offset;
    }

    fn schema(&self) -> &'b Schema {
        &self.state.engine.schema
    }

    fn capability(&self) -> &Capability {
        self.state.engine.capability()
    }

    /// Both flags must be true to rewrite `IN (...)` into `= ANY(<array>)`:
    /// the dialect must accept the predicate, and the bind layer must accept
    /// a single array-valued parameter.
    fn supports_any_rewrite(&self) -> bool {
        let cap = self.capability();
        cap.bind_list_param && cap.predicate_match_any
    }

    fn field(&self, id: impl Into<app::FieldId>) -> &'b app::Field {
        self.schema().app.field(id.into())
    }

    fn model(&self) -> Option<&'a ModelRoot> {
        self.expr_cx.target().as_model()
    }

    #[track_caller]
    fn model_unwrap(&self) -> &'a ModelRoot {
        self.expr_cx.target().as_model_unwrap()
    }

    fn mapping(&self) -> Option<&'b mapping::Model> {
        self.model()
            .map(|model| self.state.engine.schema.mapping_for(model))
    }

    #[track_caller]
    fn mapping_unwrap(&self) -> &'b mapping::Model {
        self.state.engine.schema.mapping_for(self.model_unwrap())
    }

    #[track_caller]
    fn mapping_at_unwrap(&self, nesting: usize) -> &'b mapping::Model {
        let model = self.expr_cx.target_at(nesting).as_model_unwrap();
        self.state.engine.schema.mapping_for(model)
    }

    fn curr_stmt_info(&mut self) -> &mut hir::StatementInfo {
        let stmt_id = self.scope_stmt_id();
        &mut self.state.hir[stmt_id]
    }

    /// Returns the `StmtId` for the Statement at the **current** scope.
    fn scope_stmt_id(&self) -> hir::StmtId {
        self.state.scopes[self.scope_id].stmt_id
    }

    /// Get the StmtId for the specified nesting level
    fn resolve_stmt_id(&self, nesting: usize) -> hir::StmtId {
        debug_assert!(
            self.scope_id >= nesting,
            "invalid nesting; nesting={nesting:#?}; scopes={:#?}",
            self.state.scopes
        );
        self.state.scopes[self.scope_id - nesting].stmt_id
    }

    /// Plan a sub-statement that is able to reference the parent statement
    fn scope_statement(&mut self, f: impl FnOnce(&mut LowerStatement<'_, '_>)) -> hir::StmtId {
        let stmt_id = self.new_statement_info();
        let row_index = match &self.cx {
            LoweringContext::Insert(_, row_index) => *row_index,
            LoweringContext::Returning(row_index) => *row_index,
            _ => None,
        };
        let scope_id = self.state.scopes.push(Scope { stmt_id, row_index });
        let mut dependencies = None;

        let mut lower = LowerStatement {
            state: self.state,
            expr_cx: self.expr_cx,
            scope_id,
            cx: LoweringContext::Statement,
            collect_dependencies: &mut dependencies,
        };

        f(&mut lower);

        debug_assert!(dependencies.is_none());
        self.state.scopes.pop();
        stmt_id
    }

    fn scope_expr<'child>(
        &'child mut self,
        target: impl IntoExprTarget<'child>,
    ) -> LowerStatement<'child, 'b> {
        LowerStatement {
            state: self.state,
            expr_cx: self.expr_cx.scope(target),
            scope_id: self.scope_id,
            cx: self.cx,
            collect_dependencies: self.collect_dependencies,
        }
    }

    fn lower_insert<'child>(
        &'child mut self,
        target: &'child stmt::InsertTarget,
    ) -> LowerStatement<'child, 'b> {
        let columns = match target {
            stmt::InsertTarget::Scope(_) => {
                panic!("InsertTarget::Scope should already have been lowered by this point")
            }
            stmt::InsertTarget::Model(model_id) => &self.schema().mapping_for(model_id).columns,
            stmt::InsertTarget::Table(insert_table) => &insert_table.columns,
        };

        LowerStatement {
            state: self.state,
            expr_cx: self.expr_cx.scope(target),
            scope_id: self.scope_id,
            cx: LoweringContext::Insert(columns, None),
            collect_dependencies: self.collect_dependencies,
        }
    }

    fn lower_insert_with_row(&mut self, row: usize, f: impl FnOnce(&mut Self)) {
        let LoweringContext::Insert(_, maybe_row) = &mut self.cx else {
            todo!()
        };
        debug_assert!(maybe_row.is_none());
        *maybe_row = Some(row);
        f(self);

        let LoweringContext::Insert(_, maybe_row) = &mut self.cx else {
            todo!()
        };
        debug_assert_eq!(Some(row), *maybe_row);
        *maybe_row = None;
    }

    fn lower_insert_row<'child>(
        &'child mut self,
        row: &'child stmt::Expr,
    ) -> LowerStatement<'child, 'b> {
        LowerStatement {
            state: self.state,
            expr_cx: self.expr_cx,
            scope_id: self.scope_id,
            cx: LoweringContext::InsertRow(row),
            collect_dependencies: self.collect_dependencies,
        }
    }

    fn lower_returning(&mut self) -> LowerStatement<'_, 'b> {
        LowerStatement {
            state: self.state,
            expr_cx: self.expr_cx,
            scope_id: self.scope_id,
            cx: LoweringContext::Returning(None),
            collect_dependencies: self.collect_dependencies,
        }
    }

    fn lower_returning_for_row<'child>(
        &'child mut self,
        row_index: usize,
    ) -> LowerStatement<'child, 'b> {
        LowerStatement {
            state: self.state,
            expr_cx: self.expr_cx,
            scope_id: self.scope_id,
            cx: LoweringContext::Returning(Some(row_index)),
            collect_dependencies: self.collect_dependencies,
        }
    }

    fn cast_expr(&mut self, expr: &mut stmt::Expr, target_ty: &stmt::Type) {
        assert!(!target_ty.is_list(), "TODO");
        match expr {
            stmt::Expr::Cast(expr_cast) => {
                // TODO: verify that this is actually a correct cast.
                // Remove the cast - the inner expression is already the right type
                *expr = expr_cast.expr.take();
            }
            stmt::Expr::Value(value) => {
                // Cast the value to target_ty using existing cast method
                let casted = target_ty
                    .cast(self.expr_cx.schema(), value.take())
                    .expect("failed to cast value");
                *value = casted;
            }
            stmt::Expr::Project(expr_project) => {
                // A projection into an embedded field's lowered record —
                // e.g. the key of a relation stored in an embedded type, as
                // the LHS of a lifted FK IN-subquery. Collapse the
                // projection and recurse; the collapsed entry is typically
                // the column's decode cast, which the Cast arm strips.
                let Some(entry) = expr_project.base.entry(&expr_project.projection) else {
                    todo!("cast_expr: cannot collapse projection: {expr_project:#?}")
                };
                *expr = entry.to_expr();
                self.cast_expr(expr, target_ty);
            }
            stmt::Expr::Arg(_) => {
                // Create a cast expression for the arg
                let base = expr.take();
                *expr = stmt::Expr::cast(base, target_ty.clone());
            }
            _ => todo!("cast_expr: cannot cast {expr:#?} to {target_ty:?}"),
        }
    }
}

impl LoweringContext<'_> {
    fn is_insert(&self) -> bool {
        matches!(self, LoweringContext::Insert { .. })
    }

    fn is_insert_without_row(&self) -> bool {
        matches!(self, Self::Insert(_, None))
    }

    fn is_insert_with_row(&self) -> bool {
        matches!(self, Self::Insert(_, Some(_)))
    }

    fn is_returning(&self) -> bool {
        matches!(self, LoweringContext::Returning(_))
    }

    fn is_statement(&self) -> bool {
        matches!(self, LoweringContext::Statement)
    }
}

/// Build a scalar-or-record expression of field references for a key
/// (primary or foreign): a single `ref_field` for a single-column key, a
/// `Record` of `ref_field`s for a composite key. Used both for the
/// eq-operand rewrite (where the surrounding `==` decomposes pair-wise via
/// `lower_expr_binary_op`'s `Record == Record` handler) and for composite
/// FK IN-subquery comparisons (where the tuple LHS pairs with a tuple
/// projection on the RHS).
/// Whether an expression is an embedded-enum decode — a `Match` over the
/// discriminant, possibly under a projection selecting a record slot.
fn expr_is_enum_decode(expr: &stmt::Expr) -> bool {
    match expr {
        stmt::Expr::Match(_) => true,
        stmt::Expr::Project(project) => expr_is_enum_decode(&project.base),
        _ => false,
    }
}

/// Collapse projections into a lowered record — an embed lowers to
/// `Record([..])` of its fields' expressions — so the expression at the
/// projected position is exposed. Stops at a projection that cannot be
/// collapsed (a base that is not a record).
fn collapse_projections(mut expr: stmt::Expr) -> stmt::Expr {
    while let stmt::Expr::Project(project) = &expr {
        let Some(entry) = project.base.entry(&project.projection) else {
            break;
        };
        expr = entry.to_expr();
    }
    expr
}

/// The payload of a lowered enum value as the variant with discriminant
/// `disc_value`: the variant's field expressions, without the discriminant.
///
/// A lowered enum is its decode `Match` — possibly under projections into
/// the lowered record of an enclosing embed, which collapse to expose it —
/// or, for a value row, the encoded record itself. Slot 0 of an arm's record
/// (and of a value record) is the discriminant; a unit variant's arm is the
/// bare discriminant and has an empty payload.
fn variant_payload(lowered: stmt::Expr, disc_value: &stmt::Value) -> stmt::Expr {
    match collapse_projections(lowered) {
        stmt::Expr::Match(match_expr) => {
            let arm = match_expr
                .arms
                .into_iter()
                .find(|arm| arm.pattern == *disc_value)
                .expect("enum decode has an arm per variant");

            match arm.expr {
                stmt::Expr::Record(record) => stmt::Expr::record(record.fields.into_iter().skip(1)),
                _ => stmt::Expr::record(Vec::<stmt::Expr>::new()),
            }
        }
        stmt::Expr::Value(stmt::Value::Record(record))
            if record.fields.first() == Some(disc_value) =>
        {
            stmt::Expr::record(record.fields.into_iter().skip(1).map(stmt::Expr::Value))
        }
        stmt::Expr::Value(_) => stmt::Expr::error("value is not the selected variant"),
        lowered => todo!("variant selection on lowered expression {lowered:#?}"),
    }
}

pub(super) fn key_field_refs(
    nesting: usize,
    fields: impl ExactSizeIterator<Item = app::FieldId>,
) -> stmt::Expr {
    scalar_or_record(fields.map(|field| stmt::Expr::ref_field(nesting, field)))
}

fn scalar_or_record(mut fields: impl ExactSizeIterator<Item = stmt::Expr>) -> stmt::Expr {
    if fields.len() == 1 {
        fields.next().unwrap()
    } else {
        stmt::Expr::record(fields)
    }
}

/// Input implementation for assignment substitution.
///
/// Provides assignment values when substituting field references in `model_to_table`
/// expressions. Handles projections automatically for embedded fields.
struct AssignmentInput<'a> {
    assignment_projection: stmt::Projection,
    value: &'a stmt::Expr,
}

impl stmt::Input for AssignmentInput<'_> {
    fn resolve_ref(
        &mut self,
        expr_reference: &stmt::ExprReference,
        expr_projection: &stmt::Projection,
    ) -> Option<stmt::Expr> {
        let stmt::ExprReference::Field { nesting: 0, index } = expr_reference else {
            return None;
        };

        let assignment_steps = self.assignment_projection.as_slice();

        if *index != assignment_steps[0] {
            return None;
        }

        let remaining_steps = &assignment_steps[1..];

        // The assignment value sits at `remaining_steps` below the field;
        // a template projection outside that subtree refers to a sibling
        // this assignment does not cover.
        let inner_steps = expr_projection.as_slice().strip_prefix(remaining_steps)?;

        if inner_steps.is_empty() {
            Some(self.value.clone())
        } else {
            // The column's encode template projects into variant-field
            // positions of the assignment value. When a mixed enum is updated
            // to a unit (or otherwise shorter) variant, the value record is
            // narrower than a sibling variant's column expects, so the
            // projection falls out of bounds and `entry` returns `None`. Those
            // references live inside a discriminant-guarded match arm that is
            // unreachable for this value, so resolving them to `null` is safe —
            // the simplifier drops the dead arm.
            Some(
                self.value
                    .entry(&stmt::Projection::from(inner_steps))
                    .map(|e| e.to_expr())
                    .unwrap_or_else(stmt::Expr::null),
            )
        }
    }
}

/// Builds the returning expression for a `Returning::Changed` update.
///
/// Iterates `mapping_fields` using `changed_bits` to determine what to include:
///
/// - Relation fields → null placeholder (populated during relation planning)
/// - Field whose `field_mask` is fully covered by `changed_bits` → emit
///   `project(ref_self_field, sub_projection)` (constantized later; project
///   omitted when `sub_projection` is identity)
/// - Field only partially covered → recurse to build a nested `SparseRecord`
///
/// `root_field_id` controls how the self-field reference is constructed:
/// - `None` at the top level: derived per-iteration as `{ model_id, i }`, since
///   each model field is its own root.
/// - `Some(id)` when recursing into an embedded type: fixed throughout, because
///   all sub-field expressions project from the same top-level ancestor field.
fn build_update_returning(
    model_id: app::ModelId,
    root_field_id: Option<app::FieldId>,
    mapping_fields: &[mapping::Field],
    changed_bits: &stmt::PathFieldSet,
) -> stmt::Expr {
    let mut exprs = vec![];
    let mut field_set = stmt::PathFieldSet::new();

    for (i, mf) in mapping_fields.iter().enumerate() {
        let intersection = changed_bits.clone() & mf.field_mask();

        if intersection.is_empty() {
            continue;
        }

        field_set.insert(i);

        if mf.is_relation() {
            // Relation field: null placeholder for the relation planner to fill
            // in via set_returning_field.
            exprs.push(stmt::Expr::null());
        } else {
            let root_field_id = root_field_id.unwrap_or(app::FieldId {
                model: model_id,
                index: i,
            });

            if intersection == mf.field_mask() {
                // Full coverage: all primitives in this field are being updated.
                // Emit a projected field reference; the lowering + constantize
                // pipeline will substitute the assignment value.
                let base = stmt::Expr::ref_self_field(root_field_id);
                let expr = if mf.sub_projection().is_identity() {
                    base
                } else {
                    stmt::Expr::project(base, mf.sub_projection().clone())
                };
                exprs.push(expr);
            } else {
                // Partial embedded update: only some sub-fields are changing.
                // Recurse to build a nested SparseRecord. The lowering pipeline
                // resolves each reference to the correct column, and the simplifier
                // folds project(record([...]), [i]) → column_ref.
                let emb_mapping = mf.as_struct().unwrap();
                exprs.push(build_update_returning(
                    model_id,
                    Some(root_field_id),
                    &emb_mapping.fields,
                    &intersection,
                ));
            }
        }
    }

    stmt::Expr::cast(
        stmt::ExprRecord::from_vec(exprs),
        stmt::Type::SparseRecord(field_set),
    )
}

/// Returns whether `IN` must use the same per-value lowering as equality.
fn in_list_requires_equality_expansion(expr: &stmt::Expr) -> bool {
    match expr {
        stmt::Expr::Match(_) => true,
        stmt::Expr::Record(record) => record.fields.iter().any(|field| !field.is_column()),
        _ => false,
    }
}

/// Takes the expressions from a literal `IN` list.
fn take_in_list_items(list: &mut stmt::Expr) -> Option<Vec<stmt::Expr>> {
    match list {
        stmt::Expr::List(list) => Some(std::mem::take(&mut list.items)),
        stmt::Expr::Value(stmt::Value::List(items)) => Some(
            std::mem::take(items)
                .into_iter()
                .map(stmt::Expr::Value)
                .collect(),
        ),
        _ => None,
    }
}

/// Asserts that both operands have reached a driver-level `IN` form.
fn assert_lowered_in_list(expr: &stmt::Expr, list: &stmt::Expr) {
    match expr {
        stmt::Expr::Record(record) => {
            assert!(record.fields.iter().all(stmt::Expr::is_column));
        }
        stmt::Expr::Reference(reference) => assert!(reference.is_column()),
        stmt::Expr::Project(_) => {}
        _ => todo!("expr={expr:#?}; list={list:#?}"),
    }

    match list {
        stmt::Expr::Value(stmt::Value::List(_)) => {}
        stmt::Expr::List(list) => {
            assert!(list.items.iter().all(stmt::Expr::is_value));
        }
        _ => panic!("invalid; should have been caught earlier"),
    }
}

/// True when an `IN` list is a candidate for the `= ANY($1)` rewrite:
///
/// - The lhs is scalar (not a `Record`). Composite-key `IN` would need a PG
///   row-array bind which the current driver doesn't support.
/// - The list is a constant collection of scalar values. Lists containing
///   references, sub-statements, or record values stay as expanded `IN`.
fn in_list_is_value_list(e: &stmt::ExprInList) -> bool {
    if matches!(*e.expr, stmt::Expr::Record(_)) {
        return false;
    }
    let scalar = |v: &stmt::Value| !matches!(v, stmt::Value::Record(_) | stmt::Value::List(_));
    match &*e.list {
        stmt::Expr::Value(stmt::Value::List(items)) => items.iter().all(scalar),
        stmt::Expr::List(list) => list
            .items
            .iter()
            .all(|i| matches!(i, stmt::Expr::Value(v) if scalar(v))),
        _ => false,
    }
}

/// Reads an include's `LIMIT` or `OFFSET` operand as a row count. Panics on any
/// other shape — an invariant violation that the include builder prevents.
fn as_include_limit_literal(expr: &stmt::Expr, what: &str) -> usize {
    let n = match expr {
        stmt::Expr::Value(stmt::Value::I64(n)) | stmt::Expr::Static(stmt::Value::I64(n)) => *n,
        expr => panic!("include {what} must be an i64 literal; got {expr:#?}"),
    };
    usize::try_from(n).unwrap_or_else(|_| panic!("include {what} must be non-negative"))
}
