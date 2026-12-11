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
//! wrapped too, without the filter, and keeps its result unchanged.
//!
//! A returned value that decodes through a `Match` (the presence `Match` of
//! an `Option<Embed>`, for instance) has no SQL form. When only one of its
//! branches can produce a non-null value, the subquery returns that branch
//! and keeps only the rows taking it; the other rows return `NULL`, which
//! never matches. For a field `email: Option<Email>` over the column
//! `email`:
//!
//! ```text
//! x IN (SELECT match is_null(contacts.email) { false => contacts.email, _ => NULL }
//!       FROM contacts)
//! x IN (SELECT contacts.email FROM contacts WHERE contacts.email IS NOT NULL)
//! ```
//!
//! A limited query returns the branch's guard as an extra column of its
//! derived table instead, so the rows are filtered after the `LIMIT`.

use toasty_core::stmt::{self, VisitMut, visit_mut};

/// Finish the lowered subquery of a SQL `IN`: drop absent keys from a
/// relation-key membership's result, and move a limited query into a
/// derived table. `query` must return a record.
pub(super) fn finish_in_subquery(
    cx: &stmt::ExprContext<'_>,
    query: &mut stmt::Query,
    relation_key: bool,
) {
    let select = query.body.as_select_mut_unwrap();
    let guards = take_match_guards(
        &mut select
            .returning
            .as_project_mut_unwrap()
            .as_record_mut_unwrap()
            .fields,
    );
    let nullable = if relation_key {
        nullable_keys(cx, select)
    } else {
        vec![]
    };

    if query.limit.is_none() {
        let returning = select.returning.as_project_unwrap().as_record_unwrap();
        let filters = present_keys(&returning.fields, &nullable)
            .into_iter()
            .chain(guards);
        for filter in filters {
            select.add_filter(filter);
        }
        return;
    }

    // Return each guard as an extra column so the outer select can filter
    // on it after the `LIMIT`, then drop it from the outer result.
    let returning = &mut select
        .returning
        .as_project_mut_unwrap()
        .as_record_mut_unwrap()
        .fields;
    let width = returning.len();
    returning.extend(guards);

    let inner = std::mem::replace(query, stmt::Query::unit());
    let mut outer = derived_table(inner);
    let columns = &mut outer
        .returning
        .as_project_mut_unwrap()
        .as_record_mut_unwrap()
        .fields;
    let guards: Vec<_> = columns
        .drain(width..)
        .map(|guard| stmt::Expr::eq(guard, true))
        .collect();
    let filters: Vec<_> = present_keys(columns, &nullable)
        .into_iter()
        .chain(guards)
        .collect();
    if !filters.is_empty() {
        outer.filter = stmt::Expr::and_from_vec(filters).into();
    }

    *query = stmt::Query::new(outer);
}

/// Replace each returned decode `Match` that has one branch able to produce
/// a non-null value with that branch, returning the conditions under which
/// the replaced `Match`es take their branch.
///
/// The other branches return `NULL`, and a `NULL` in the subquery's result
/// never makes `IN` true, so the rows taking them can be dropped. A `Match`
/// with several non-null branches is left in place.
fn take_match_guards(fields: &mut [stmt::Expr]) -> Vec<stmt::Expr> {
    let mut guards = vec![];

    for field in fields {
        // A field selected through the `Match` projects out of it; move the
        // projection into its branches, as simplification would.
        if let stmt::Expr::Project(project) = field
            && let stmt::Expr::Match(m) = &mut *project.base
        {
            for arm in &mut m.arms {
                arm.expr = stmt::Expr::project(arm.expr.take(), project.projection.clone());
            }
            *m.else_expr = stmt::Expr::project(m.else_expr.take(), project.projection.clone());
            *field = project.base.take();
        }

        let stmt::Expr::Match(m) = field else {
            continue;
        };

        if !m.subject.is_stable() {
            continue;
        }

        let live_arms: Vec<_> = m
            .arms
            .iter()
            .enumerate()
            .filter(|(_, arm)| !is_null_branch(&arm.expr))
            .map(|(index, _)| index)
            .collect();
        let else_live = !is_null_branch(&m.else_expr);

        let subject = &*m.subject;
        let (guard, expr) = match (&live_arms[..], else_live) {
            ([index], false) => {
                let arm = &mut m.arms[*index];
                let guard = stmt::Expr::eq(subject.clone(), stmt::Expr::from(arm.pattern.clone()));
                (guard, arm.expr.take())
            }
            ([], true) => {
                let guard = stmt::Expr::and_from_vec(
                    m.arms
                        .iter()
                        .map(|arm| {
                            stmt::Expr::ne(subject.clone(), stmt::Expr::from(arm.pattern.clone()))
                        })
                        .collect(),
                );
                (guard, m.else_expr.take())
            }
            _ => continue,
        };

        guards.push(guard);
        *field = expr;
    }

    guards
}

/// Whether a `Match` branch always evaluates to `NULL`: a null value, or a
/// projection out of one (the shape a decoded `None` takes when a nested
/// field is selected through it).
fn is_null_branch(expr: &stmt::Expr) -> bool {
    match expr {
        stmt::Expr::Project(project) => is_null_branch(&project.base),
        expr => expr.is_value_null(),
    }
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
