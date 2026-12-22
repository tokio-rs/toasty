//! Lowered SQL `IN` subqueries.
//!
//! Relation-key membership (`ExprInSubquery::relation_key`) compares keys,
//! and an absent key never matches. A `NULL` in the subquery's result would
//! also make a negated `IN` unknown for every row, so null keys are dropped
//! from the result. An unlimited subquery drops them with a filter:
//!
//! ```text
//! users.id IN (
//!     SELECT documents.user_id FROM documents
//!     WHERE documents.group = ? AND documents.user_id IS NOT NULL
//! )
//! ```
//!
//! A limited one must not: the filter would change which rows the `LIMIT`
//! selects. For documents ordered by position where the first is unlinked,
//! `LIMIT 1` selects that document and so matches no user; filtering first
//! would select the next, linked document instead. The limited query
//! therefore moves into a derived table and the null keys are dropped from
//! its result:
//!
//! ```text
//! users.id IN (
//!     SELECT tbl.column1 FROM (
//!         SELECT documents.user_id AS column1 FROM documents
//!         WHERE documents.group = ? ORDER BY documents.position LIMIT 1
//!     ) AS tbl
//!     WHERE tbl.column1 IS NOT NULL
//! )
//! ```
//!
//! The derived table also satisfies MySQL, which rejects `LIMIT` directly
//! inside an `IN` subquery, so a value membership (`relation_key` unset) is
//! wrapped too.
//!
//! A value membership follows the Option semantics in
//! `docs/dev/design/option-semantics.md`: an absent candidate matches an
//! absent subject. When the single returned column may be null, the absent
//! candidates are dropped from the `IN` as well and, for a subject that may
//! be absent, checked separately on the same (possibly limited) result:
//!
//! ```text
//! items.bio IN (SELECT tbl.column1 FROM (..) AS tbl WHERE tbl.column1 IS NOT NULL)
//!     OR (items.bio IS NULL
//!         AND EXISTS (SELECT tbl.column1 FROM (..) AS tbl WHERE tbl.column1 IS NULL))
//! ```
//!
//! A value membership of a tuple, such as an embedded struct, whose
//! candidates may hold a null component compares component-wise in an
//! `EXISTS` instead, so absent components match each other; see
//! `tuple_membership`.
//!
//! A negated membership whose subject may be absent guards the `IN` with
//! `x IS NOT NULL` inside the negation, so an absent subject that matches no
//! candidate gives `true` instead of SQL's unknown.

use toasty_core::stmt::{self, VisitMut, visit_mut};

use super::option_semantics;

/// Finish the lowered subquery of a SQL `IN`: drop absent keys from a
/// relation-key membership's result, match absent candidates of a value
/// membership against an absent subject, keep a negated membership `false`
/// rather than unknown for an absent subject, and move a limited query into
/// a derived table. The query must return a record.
///
/// Returns the expression replacing `membership`, if it changes shape.
pub(super) fn finish_in_subquery(
    cx: &stmt::ExprContext<'_>,
    membership: &mut stmt::ExprInSubquery,
) -> Option<stmt::Expr> {
    let nullable = nullable_keys(cx, membership.query.body.as_select_unwrap());

    if !membership.relation_key
        && nullable.len() > 1
        && nullable.contains(&true)
        && let stmt::Expr::Record(subject) = &*membership.expr
    {
        let components = subject
            .fields
            .iter()
            .map(|component| {
                (
                    component.clone(),
                    option_semantics::absent(cx, component).is_some(),
                )
            })
            .collect();
        let exists = tuple_membership(&mut membership.query, components, &nullable);
        return Some(if membership.negated {
            stmt::Expr::not(exists)
        } else {
            exists
        });
    }

    let absent_subject = option_semantics::absent(cx, &membership.expr);
    let value_with_absent_candidates = !membership.relation_key && nullable == [true];

    let absent_candidates = (value_with_absent_candidates && absent_subject.is_some()).then(|| {
        let mut query = (*membership.query).clone();
        filter_result(&mut query, |columns| {
            Some(stmt::Expr::is_null(columns[0].clone()))
        });
        stmt::Expr::exists(query)
    });

    if membership.relation_key || value_with_absent_candidates {
        filter_result(&mut membership.query, |columns| {
            present_keys(columns, &nullable)
        });
    } else {
        filter_result(&mut membership.query, |_| None);
    }

    if absent_candidates.is_none() && !(membership.negated && absent_subject.is_some()) {
        return None;
    }

    let negated = std::mem::take(&mut membership.negated);
    Some(option_semantics::membership(
        stmt::Expr::InSubquery(membership.clone()),
        absent_subject,
        absent_candidates,
        negated,
    ))
}

/// Value membership of a tuple whose candidates may hold a null
/// component. A row-value `IN` is unknown when a compared component is null,
/// so the candidates are searched with a component-wise comparison that
/// matches absent with absent:
///
/// ```text
/// EXISTS (SELECT c1, c2 FROM .. WHERE c1 = x AND (c2 = y OR (c2 IS NULL AND y IS NULL)))
/// ```
///
/// `components` pairs each subject component with whether it may be
/// absent; the subject references move one level out, into the subquery.
fn tuple_membership(
    query: &mut stmt::Query,
    components: Vec<(stmt::Expr, bool)>,
    nullable: &[bool],
) -> stmt::Expr {
    let mut query = std::mem::replace(query, stmt::Query::unit());
    filter_result(&mut query, |columns| {
        let comparisons = columns
            .iter()
            .zip(components)
            .zip(nullable)
            .map(
                |((candidate, (mut component, component_may_be_absent)), nullable)| {
                    ShiftOuterReferences { depth: 0 }.visit_expr_mut(&mut component);
                    if *nullable && component_may_be_absent {
                        option_semantics::equal_or_both_absent(candidate.clone(), component)
                    } else {
                        stmt::Expr::eq(candidate.clone(), component)
                    }
                },
            )
            .collect();
        Some(stmt::Expr::and_from_vec(comparisons))
    });

    stmt::Expr::exists(query)
}

/// Filter `query`'s result by `filter`, built from the columns of that
/// result. A limited query moves into a derived table first, so the filter
/// applies after its `LIMIT`/`OFFSET`.
fn filter_result(
    query: &mut stmt::Query,
    filter: impl FnOnce(&[stmt::Expr]) -> Option<stmt::Expr>,
) {
    if query.limit.is_none() {
        let select = query.body.as_select_mut_unwrap();
        let columns = &select
            .returning
            .as_project_unwrap()
            .as_record_unwrap()
            .fields;
        if let Some(filter) = filter(columns) {
            select.add_filter(filter);
        }
        return;
    }

    let inner = std::mem::replace(query, stmt::Query::unit());
    let mut outer = derived_table(inner);
    let columns = &outer
        .returning
        .as_project_unwrap()
        .as_record_unwrap()
        .fields;
    if let Some(filter) = filter(columns) {
        outer.filter = filter.into();
    }

    *query = stmt::Query::new(outer);
}

/// Which of `select`'s returned keys may be null.
fn nullable_keys(cx: &stmt::ExprContext<'_>, select: &stmt::Select) -> Vec<bool> {
    let cx = cx.scope(select);
    select
        .returning
        .as_project_unwrap()
        .as_record_unwrap()
        .fields
        .iter()
        .map(|field| may_be_null(&cx, field))
        .collect()
}

/// An `IS NOT NULL` check on each of `columns` flagged in `nullable`, or
/// `None` when none is flagged.
fn present_keys(columns: &[stmt::Expr], nullable: &[bool]) -> Option<stmt::Expr> {
    let checks: Vec<_> = columns
        .iter()
        .zip(nullable)
        .filter(|(_, nullable)| **nullable)
        .map(|(column, _)| stmt::Expr::is_not_null(column.clone()))
        .collect();
    (!checks.is_empty()).then(|| stmt::Expr::and_from_vec(checks))
}

/// Move a lowered query into a derived table, returning an unfiltered
/// `SELECT` of its record's columns.
///
/// The derived table keeps the query whole, `ORDER BY` and `LIMIT`/`OFFSET`
/// included, so a filter added to the returned select applies to the
/// query's result instead of the rows it scans. Column references inside
/// the query that escape it are shifted one level further out.
fn derived_table(mut query: stmt::Query) -> stmt::Select {
    ShiftOuterReferences { depth: 0 }.visit_stmt_query_mut(&mut query);

    let width = query
        .body
        .as_select_unwrap()
        .returning
        .as_project_unwrap()
        .as_record_unwrap()
        .len();

    let columns = (0..width).map(|column| {
        stmt::Expr::column(stmt::ExprColumn {
            nesting: 0,
            table: 0,
            column,
        })
    });

    stmt::Select {
        returning: stmt::Returning::Project(stmt::Expr::record(columns)),
        source: stmt::Source::Table(stmt::SourceTable::new(
            vec![stmt::TableRef::Derived(stmt::TableDerived {
                subquery: Box::new(query),
            })],
            stmt::TableWithJoins {
                relation: stmt::TableFactor::Table(stmt::SourceTableId(0)),
                joins: vec![],
            },
        )),
        filter: stmt::Filter::default(),
        distinct: false,
        group_by: None,
    }
}

/// Whether a returned key expression can be null. Only a (possibly cast)
/// reference to a non-nullable column is known to be present.
fn may_be_null(cx: &stmt::ExprContext<'_>, expr: &stmt::Expr) -> bool {
    let expr = match expr {
        stmt::Expr::Cast(cast) => &*cast.expr,
        expr => expr,
    };

    match expr {
        stmt::Expr::Reference(expr_reference @ stmt::ExprReference::Column(column))
            if column.nesting == 0 =>
        {
            match cx.resolve_expr_reference(expr_reference) {
                stmt::ResolvedRef::Column(column) => column.nullable,
                _ => true,
            }
        }
        _ => true,
    }
}

/// Moving a query into a derived table nests it one level deeper, so column
/// references that escape it must reach one level further out.
struct ShiftOuterReferences {
    depth: usize,
}

impl VisitMut for ShiftOuterReferences {
    fn visit_stmt_query_mut(&mut self, i: &mut stmt::Query) {
        self.depth += 1;
        visit_mut::visit_stmt_query_mut(self, i);
        self.depth -= 1;
    }

    fn visit_expr_column_mut(&mut self, i: &mut stmt::ExprColumn) {
        // `depth` counts the wrapped query itself, so references resolving
        // inside it have `nesting < depth`.
        if i.nesting >= self.depth {
            i.nesting += 1;
        }
    }
}
