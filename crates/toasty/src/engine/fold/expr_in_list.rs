use toasty_core::stmt::{self, Expr, Value, ValueSet};

/// Cheap canonicalization for `x IN (..)`: empty list → false, null
/// propagation, literal dedup, equality rewrites.
///
/// Heavyweight rewrites (model-reference → primary-key-reference) live in
/// `simplify/expr_in_list.rs` and run after this fold pass on canonical
/// input.
pub(super) fn fold_expr_in_list(expr: &mut stmt::ExprInList) -> Option<Expr> {
    // `x in ()` → `false`
    if expr.list.is_list_empty() {
        return Some(Expr::Value(Value::Bool(false)));
    }

    // Null propagation, `null in (x, y, z)` → `null`
    if expr.expr.is_value_null() {
        return Some(Expr::null());
    }

    // Deduplicate literal value lists: `x in (1, 1, 2)` → `x in (1, 2)`.
    // Lists carry literal `Value`s only (no symbolic expressions), so value
    // equality is safe — there is no non-determinism to preserve.
    if let Expr::Value(Value::List(values)) = &mut *expr.list {
        let mut seen = ValueSet::new();
        values.retain(|v| seen.insert(v.clone()));
    }

    rewrite_expr_in_list_as_equalities(expr)
}

/// Rewrites a single-item list into an equality, and a list with an item that
/// is not a constant, such as another field, into one equality per item:
/// `x in (1, y)` → `x = 1 or x = y`. An `IN` list that reaches a driver holds
/// constants only.
fn rewrite_expr_in_list_as_equalities(expr: &mut stmt::ExprInList) -> Option<Expr> {
    match &mut *expr.list {
        Expr::Value(Value::List(values)) if values.len() == 1 => {
            Some(Expr::eq(expr.expr.take(), values.remove(0)))
        }
        Expr::List(list) if list.items.len() == 1 => {
            Some(Expr::eq(expr.expr.take(), list.items.remove(0)))
        }
        Expr::List(list) if expr.expr.is_stable() && !list.items.iter().all(Expr::is_value) => {
            let items = std::mem::take(&mut list.items);
            let equalities = items
                .into_iter()
                .map(|item| Expr::eq((*expr.expr).clone(), item));
            Some(Expr::or_from_vec(equalities.collect()))
        }
        _ => None,
    }
}
