use toasty_core::stmt::{self, Expr};

use crate::engine::simplify::Simplify;

impl Simplify<'_> {
    /// Post-lower rewrites of `<expr> IN (subquery)`. A `Match` the subquery
    /// returns is resolved while lowering (`lower/in_subquery.rs`).
    pub(super) fn simplify_expr_in_subquery(
        &mut self,
        expr: &mut stmt::ExprInSubquery,
    ) -> Option<stmt::Expr> {
        // A `WITH` clause may carry side effects that must still run.
        if expr.query.with.is_some() {
            return None;
        }

        // `x in (empty_query)` → `false`, `x not in (empty_query)` → `true`
        if self.stmt_query_is_empty(&expr.query) {
            return Some(stmt::Expr::from(expr.negated));
        }

        match &*expr.expr {
            // A decode `Match` as the subject — for example the presence
            // `Match` of an `Option<Embed>`: distribute membership over the
            // arms, as `simplify_expr_in_list` does for lists. A `None` row
            // takes the `null` else branch and drops out.
            Expr::Match(m) if m.subject.is_stable() => {
                let match_expr = expr.expr.take();
                let query = &expr.query;
                let negated = expr.negated;
                let relation_key = expr.relation_key;
                Some(self.eliminate_match(match_expr, |arm| {
                    stmt::ExprInSubquery {
                        expr: Box::new(arm),
                        query: query.clone(),
                        negated,
                        relation_key,
                    }
                    .into()
                }))
            }
            _ => None,
        }
    }
}
