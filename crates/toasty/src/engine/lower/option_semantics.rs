//! Option semantics for application predicates.
//!
//! An application predicate compares options the way Rust does (see
//! `docs/dev/design/option-semantics.md`): `None` equals `None`, differs
//! from every present value and orders before it, and every predicate is
//! `true` or `false`. SQL instead leaves a comparison with `NULL` unknown,
//! and a surrounding `NOT` keeps it unknown. This module holds every rule
//! that closes the gap, one entry point per construct:
//!
//! - comparisons: [`rewrite_none_comparisons`] and [`none_comparison`] for a
//!   literal `None` operand, [`comparison`] and [`holds_when_absent`] for
//!   operands that may be absent
//! - memberships: [`membership`], [`candidate_list_membership`] and
//!   [`equal_or_both_absent`]
//! - negated predicates: [`negation_holds_when_absent`]
//!
//! All rules apply during lowering. Presence checks need what lowering
//! produces: the column an operand reads, whose nullability says whether it
//! may be absent, and the lowered subquery of an `in_query`. A comparison
//! with a literal `None` is the one exception to waiting for the walk: the
//! first simplification folds `x = NULL` to `NULL`, so such comparisons are
//! rewritten on the application statement as lowering starts. Statements
//! the engine builds while lowering keep SQL's null propagation.

use toasty_core::stmt::{self, Expr, Value, VisitMut};

/// Rewrites the comparisons against a literal `None` in an application
/// statement into presence checks:
///
/// - `x = None` becomes `x IS NULL` and `x != None` becomes `x IS NOT NULL`
/// - `x <= None` becomes `x IS NULL` and `x > None` becomes `x IS NOT NULL`
/// - `x < None` becomes `false` and `x >= None` becomes `true`
/// - `x BETWEEN a AND b` with a bound that is or may be `None` becomes
///   `x >= a AND x <= b`, each side rewritten as above
/// - `x IN (None, a, ..)` becomes `x IS NULL OR x IN (a, ..)`
pub(super) fn rewrite_none_comparisons(stmt: &mut stmt::Statement) {
    NoneComparisons.visit_stmt_mut(stmt);
}

struct NoneComparisons;

impl VisitMut for NoneComparisons {
    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        stmt::visit_mut::visit_expr_mut(self, expr);

        let rewritten = match expr {
            Expr::BinaryOp(e) => none_comparison(e.op, &mut e.lhs, &mut e.rhs),
            Expr::Between(e) => split_between(e),
            Expr::InList(e) => in_list_none(e),
            _ => None,
        };

        if let Some(rewritten) = rewritten {
            *expr = rewritten;
        }
    }
}

/// `lhs <op> rhs` as a presence check when a side is a literal `None`, as
/// listed on [`rewrite_none_comparisons`]. `None` when neither side is, or
/// the comparison has no such form.
pub(super) fn none_comparison(op: stmt::BinaryOp, lhs: &mut Expr, rhs: &mut Expr) -> Option<Expr> {
    use stmt::BinaryOp::*;

    let (op, operand) = match (&*lhs, &*rhs) {
        (_, Expr::Value(Value::Null)) => (op, lhs),
        (Expr::Value(Value::Null), _) => (op.commute()?, rhs),
        _ => return None,
    };

    match op {
        Eq | Le => Some(Expr::is_null(operand.take())),
        Ne | Gt => Some(Expr::not(Expr::is_null(operand.take()))),
        Lt | Ge if operand.is_stable() => Some((op == Ge).into()),
        Lt | Ge | Add | Sub => None,
    }
}

/// Splits a range into two comparisons unless both bounds are present
/// constants. A bound such as another field may be absent, which the
/// comparisons account for.
fn split_between(between: &mut stmt::ExprBetween) -> Option<Expr> {
    let is_present = |bound: &Expr| matches!(bound, Expr::Value(value) if !value.is_null());
    if !between.expr.is_stable() || (is_present(&between.low) && is_present(&between.high)) {
        return None;
    }

    let bound = |op, bound: &mut Expr| {
        let mut expr = (*between.expr).clone();
        let mut bound = bound.take();
        none_comparison(op, &mut expr, &mut bound)
            .unwrap_or_else(|| Expr::binary_op(expr, op, bound))
    };
    let low = bound(stmt::BinaryOp::Ge, &mut between.low);
    let high = bound(stmt::BinaryOp::Le, &mut between.high);

    Some(Expr::and(low, high))
}

fn in_list_none(in_list: &mut stmt::ExprInList) -> Option<Expr> {
    if !in_list.expr.is_stable() || !remove_none_items(&mut in_list.list) {
        return None;
    }

    let is_null = Expr::is_null((*in_list.expr).clone());
    if list_is_empty(&in_list.list) {
        return Some(is_null);
    }

    Some(Expr::or_from_vec(vec![
        is_null,
        Expr::InList(in_list.clone()),
    ]))
}

/// Removes the `None` items of a literal list, returning whether there were
/// any.
fn remove_none_items(list: &mut Expr) -> bool {
    match list {
        Expr::Value(Value::List(items)) => remove_matching(items, Value::is_null),
        Expr::List(list) => remove_matching(&mut list.items, Expr::is_value_null),
        _ => false,
    }
}

fn remove_matching<T>(items: &mut Vec<T>, is_none: impl Fn(&T) -> bool) -> bool {
    let len = items.len();
    items.retain(|item| !is_none(item));
    items.len() != len
}

fn list_is_empty(list: &Expr) -> bool {
    match list {
        Expr::Value(Value::List(items)) => items.is_empty(),
        Expr::List(list) => list.items.is_empty(),
        _ => false,
    }
}

/// `operand IS NULL` for a lowered operand that may be absent: a reference
/// to a nullable column of the current statement, possibly cast, or a record
/// holding such references, which is absent when any part is. `None` when
/// the operand is always present or its presence is not known from its
/// shape.
pub(super) fn absent(cx: &stmt::ExprContext<'_>, operand: &Expr) -> Option<Expr> {
    match operand {
        Expr::Record(record) => {
            let checks: Vec<_> = record
                .fields
                .iter()
                .filter_map(|field| absent(cx, field))
                .collect();
            (!checks.is_empty()).then(|| Expr::or_from_vec(checks))
        }
        Expr::Cast(cast) => absent(cx, &cast.expr),
        Expr::Project(_) => match super::collapse_projections(operand.clone()) {
            Expr::Project(_) => None,
            collapsed => absent(cx, &collapsed),
        },
        Expr::Reference(reference @ stmt::ExprReference::Column(column))
            if column.nesting == 0 && column_is_nullable(cx, reference) =>
        {
            Some(Expr::is_null(operand.clone()))
        }
        _ => None,
    }
}

fn column_is_nullable(cx: &stmt::ExprContext<'_>, reference: &stmt::ExprReference) -> bool {
    match cx.resolve_expr_reference(reference) {
        stmt::ResolvedRef::Column(column) => column.nullable,
        _ => true,
    }
}

/// `lhs <op> rhs` on lowered operands, with the presence rules of
/// [`holds_when_absent`]. `None` when no rule applies.
pub(super) fn comparison(
    cx: &stmt::ExprContext<'_>,
    op: stmt::BinaryOp,
    lhs: &mut Expr,
    rhs: &mut Expr,
) -> Option<Expr> {
    let holds = holds_when_absent(cx, op, lhs, rhs)?;
    Some(Expr::or(Expr::binary_op(lhs.take(), op, rhs.take()), holds))
}

/// The extra condition under which `lhs <op> rhs` holds because a side is
/// absent, for lowered operands. An absent value equals an absent value,
/// differs from every present value and orders before it, while SQL leaves
/// each case with an absent side unknown:
///
/// - `x = y`: both sides are absent
/// - `x != y`: exactly one side is absent
/// - `x < y`: only `x` is absent; `x <= y`: `x` is absent
/// - `x > y`: only `y` is absent; `x >= y`: `y` is absent
///
/// `None` for arithmetic and when no such case can arise.
pub(super) fn holds_when_absent(
    cx: &stmt::ExprContext<'_>,
    op: stmt::BinaryOp,
    lhs: &Expr,
    rhs: &Expr,
) -> Option<Expr> {
    use stmt::BinaryOp::*;

    let only_absent = |operand: &Expr, other: &Expr| {
        let operand_absent = absent(cx, operand)?;
        Some(match absent(cx, other) {
            Some(other_absent) => Expr::and(operand_absent, Expr::not(other_absent)),
            None => operand_absent,
        })
    };

    match op {
        Eq => Some(Expr::and(absent(cx, lhs)?, absent(cx, rhs)?)),
        Ne => match (only_absent(lhs, rhs), only_absent(rhs, lhs)) {
            (Some(lhs_only), Some(rhs_only)) => Some(Expr::or(lhs_only, rhs_only)),
            (lhs_only, rhs_only) => lhs_only.or(rhs_only),
        },
        Lt => only_absent(lhs, rhs),
        Le => absent(cx, lhs),
        Gt => only_absent(rhs, lhs),
        Ge => absent(cx, rhs),
        Add | Sub => None,
    }
}

/// A membership test with the presence rules, given `present_membership`,
/// the database's test against the present candidates, and `absent_match`,
/// whether an absent candidate exists. For a subject that may be absent:
///
/// ```text
/// (x IS NOT NULL AND <present membership>) OR (x IS NULL AND <absent match>)
/// ```
///
/// The `IS NOT NULL` guard only matters under negation, where it turns the
/// unknown answer for an absent subject into `false`, so it is added only
/// there.
pub(super) fn membership(
    present_membership: Expr,
    absent_subject: Option<Expr>,
    absent_match: Option<Expr>,
    negated: bool,
) -> Expr {
    let matches = match absent_subject {
        None => present_membership,
        Some(absent) => {
            let present_membership = if negated {
                Expr::and(Expr::not(absent.clone()), present_membership)
            } else {
                present_membership
            };
            match absent_match {
                Some(absent_match) => Expr::or(present_membership, Expr::and(absent, absent_match)),
                None => present_membership,
            }
        }
    };

    if negated { Expr::not(matches) } else { matches }
}

/// Membership of `subject` in `candidates`, the list a key-value subquery
/// returns. An absent candidate never matches in `IN`, so for a value
/// membership whose subject may be absent, absent candidates are checked
/// separately:
///
/// ```text
/// x IN candidates OR (x IS NULL AND ANY(MAP(candidates, $0 IS NULL)))
/// ```
pub(super) fn candidate_list_membership(
    cx: &stmt::ExprContext<'_>,
    subject: Expr,
    candidates: Expr,
    relation_key: bool,
    negated: bool,
) -> Expr {
    let absent_subject = absent(cx, &subject);
    let absent_candidate = (!relation_key && absent_subject.is_some())
        .then(|| Expr::any(Expr::map(candidates.clone(), Expr::is_null(Expr::arg(0)))));

    membership(
        Expr::in_list(subject, candidates),
        absent_subject,
        absent_candidate,
        negated,
    )
}

/// `lhs = rhs` where an absent value equals an absent value, for operands
/// that may both be absent.
pub(super) fn equal_or_both_absent(lhs: Expr, rhs: Expr) -> Expr {
    Expr::or(
        Expr::eq(lhs.clone(), rhs.clone()),
        Expr::and(Expr::is_null(lhs), Expr::is_null(rhs)),
    )
}

/// The extra condition under which `NOT predicate` holds because the
/// predicate's lowered subject is absent. A range or string match, and a
/// membership in a literal list of present candidates, is `false` for an
/// absent subject, so its negation is `true`; SQL leaves both unknown.
/// `None` for other predicates and for a subject that is always present.
pub(super) fn negation_holds_when_absent(
    cx: &stmt::ExprContext<'_>,
    predicate: &Expr,
) -> Option<Expr> {
    let subject = match predicate {
        Expr::InList(e) if list_is_present(&e.list) => &e.expr,
        Expr::Between(e) => &e.expr,
        Expr::Like(e) => &e.expr,
        Expr::StartsWith(e) => &e.expr,
        _ => return None,
    };
    absent(cx, subject)
}

/// Whether a lowered candidate list is literal and holds no absent value,
/// in any part of a record.
fn list_is_present(list: &Expr) -> bool {
    match list {
        Expr::Value(Value::List(items)) => items.iter().all(value_is_present),
        Expr::List(list) => list
            .items
            .iter()
            .all(|item| matches!(item, Expr::Value(value) if value_is_present(value))),
        _ => false,
    }
}

fn value_is_present(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Record(record) => record.iter().all(value_is_present),
        _ => true,
    }
}
