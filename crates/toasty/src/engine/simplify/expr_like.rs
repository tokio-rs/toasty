use super::Simplify;
use toasty_core::stmt::{self, Expr};

impl Simplify<'_> {
    /// Post-lower rewrites of `<expr> LIKE pattern` (and `ILIKE`).
    pub(super) fn simplify_expr_like(&mut self, expr: &mut stmt::ExprLike) -> Option<Expr> {
        match &mut *expr.expr {
            // A decode `Match` as the subject — for example the presence
            // `Match` of an `Option<Embed>` whose inner string field is
            // matched: distribute the pattern match over the arms, as
            // `simplify_expr_binary_op` does for comparisons. A `None` row
            // takes the `null` else branch and drops out.
            Expr::Match(m) if m.subject.is_stable() => {
                let match_expr = expr.expr.take();
                let pattern = expr.pattern.take();
                let escape = expr.escape;
                let case_insensitive = expr.case_insensitive;
                Some(self.eliminate_match(match_expr, |arm| {
                    stmt::ExprLike {
                        expr: Box::new(arm),
                        pattern: Box::new(pattern.clone()),
                        escape,
                        case_insensitive,
                    }
                    .into()
                }))
            }
            _ => None,
        }
    }
}
