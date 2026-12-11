use super::Simplify;
use toasty_core::stmt::{self, Expr};

impl Simplify<'_> {
    /// Post-lower rewrites of `starts_with(<expr>, prefix)`.
    pub(super) fn simplify_expr_starts_with(
        &mut self,
        expr: &mut stmt::ExprStartsWith,
    ) -> Option<Expr> {
        match &mut *expr.expr {
            // A decode `Match` as the subject — for example the presence
            // `Match` of an `Option<Embed>` whose inner string field is
            // tested: distribute the prefix test over the arms, as
            // `simplify_expr_binary_op` does for comparisons. A `None` row
            // takes the `null` else branch and drops out.
            Expr::Match(m) if m.subject.is_stable() => {
                let match_expr = expr.expr.take();
                let prefix = expr.prefix.take();
                Some(self.eliminate_match(match_expr, |arm| Expr::starts_with(arm, prefix.clone())))
            }
            _ => None,
        }
    }
}
