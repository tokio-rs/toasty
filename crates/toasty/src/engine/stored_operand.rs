//! Values compared against a column, converted to the type the column is
//! stored in.
//!
//! A column whose type differs from its field type reads through a decode
//! cast, `cast(col, <field ty>)`. Comparisons strip that cast so the database
//! compares the stored form directly, which requires converting the other
//! operand to the column's own type (`Column::ty`). That type reflects any
//! `#[column(type = ...)]` override, so it can differ from the driver's
//! default storage for the field type: a `Uuid` stored as text, or an `i64`
//! stored in a narrower integer.

use toasty_core::{
    schema::db::Column,
    stmt::{self, BinaryOp, Expr, ResolvedRef, Type, Value},
};

/// The column a decode cast reads, if its operand is a column reference.
pub(super) fn decoded_column<'a>(
    cx: &stmt::ExprContext<'a>,
    cast: &stmt::ExprCast,
) -> Option<&'a Column> {
    match cx.resolve_expr_reference(cast.expr.as_expr_reference()?) {
        ResolvedRef::Column(column) => Some(column),
        _ => None,
    }
}

/// Converts `value` to `ty`, or returns `None` when `value` is an integer
/// outside the range of the integer type `ty`.
///
/// # Panics
///
/// Panics when the conversion fails for any other reason.
pub(super) fn to_stored(cx: &stmt::ExprContext<'_>, ty: &Type, value: &Value) -> Option<Value> {
    match ty.cast(cx.schema(), value.clone()) {
        Ok(stored) => Some(stored),
        Err(_) if is_integer(value) && ty.is_numeric() => None,
        Err(err) => panic!("failed to cast value: {err}"),
    }
}

/// Converts the candidates of a membership test to `ty`, dropping integers
/// outside its range: no stored value equals them.
pub(super) fn to_stored_list(cx: &stmt::ExprContext<'_>, ty: &Type, items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .filter_map(|item| to_stored(cx, ty, item))
        .collect()
}

/// The result of `cast <op> value` when `value` is an integer outside the
/// range of `ty`, the integer type the decoded column is stored in. Returns
/// `None` when `value` is within range or `op` is not a comparison.
///
/// Every present value lies on the same side of `value`, and an absent one
/// differs from it and orders before it (see
/// `docs/dev/design/option-semantics.md`). The result is therefore constant,
/// except that ordering against a value below the range tells absent from
/// present values.
pub(super) fn out_of_range_comparison(
    cx: &stmt::ExprContext<'_>,
    op: BinaryOp,
    cast: &stmt::ExprCast,
    ty: &Type,
    value: &Value,
) -> Option<Expr> {
    if to_stored(cx, ty, value).is_some() {
        return None;
    }

    let below_range = value.to_i64().is_some_and(|value| value < 0);
    let nullable = decoded_column(cx, cast).is_none_or(|column| column.nullable);

    match op {
        BinaryOp::Eq => Some(false.into()),
        BinaryOp::Ne => Some(true.into()),
        BinaryOp::Lt | BinaryOp::Le if below_range && nullable => {
            Some(Expr::is_null((*cast.expr).clone()))
        }
        BinaryOp::Gt | BinaryOp::Ge if below_range && nullable => {
            Some(Expr::is_not_null((*cast.expr).clone()))
        }
        BinaryOp::Lt | BinaryOp::Le => Some((!below_range).into()),
        BinaryOp::Gt | BinaryOp::Ge => Some(below_range.into()),
        BinaryOp::Add | BinaryOp::Sub => None,
    }
}

fn is_integer(value: &Value) -> bool {
    value.to_i64().is_some() || value.to_u64().is_some()
}
