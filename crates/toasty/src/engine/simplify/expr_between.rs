use super::Simplify;
use crate::engine::stored_operand;
use toasty_core::stmt::{self, BinaryOp, Expr};

impl Simplify<'_> {
    /// Post-lower rewrites of `<expr> BETWEEN low AND high` whose subject is
    /// a column decode, the range form of the rules `simplify_expr_binary_op`
    /// applies to comparisons.
    pub(super) fn simplify_expr_between(&mut self, expr: &mut stmt::ExprBetween) -> Option<Expr> {
        match &mut *expr.expr {
            Expr::Match(m) if m.subject.is_stable() => {
                let match_expr = expr.expr.take();
                let (low, high) = (expr.low.take(), expr.high.take());
                Some(self.eliminate_match(match_expr, |arm| {
                    Expr::between(arm, low.clone(), high.clone())
                }))
            }
            Expr::Cast(cast) if cast.from.is_none() && cast.expr.is_column() => {
                self.strip_decode_cast_between(cast, &mut expr.low, &mut expr.high)
            }
            _ => None,
        }
    }

    /// Converts constant bounds to the type the column is stored in. A bound
    /// the column cannot hold decides its side of the range, which leaves at
    /// most a comparison with the other bound.
    fn strip_decode_cast_between(
        &mut self,
        cast: &mut stmt::ExprCast,
        low: &mut Expr,
        high: &mut Expr,
    ) -> Option<Expr> {
        let (Expr::Value(low), Expr::Value(high)) = (low, high) else {
            return None;
        };
        let column = stored_operand::decoded_column(&self.cx, cast)?;
        let stored = |bound: &stmt::Value| stored_operand::to_stored(&self.cx, &column.ty, bound);

        if let (Some(low), Some(high)) = (stored(low), stored(high)) {
            return Some(Expr::between(cast.expr.take(), low, high));
        }

        let low = self.strip_decode_cast_comparison(BinaryOp::Ge, &mut cast.clone(), low)?;
        let high = self.strip_decode_cast_comparison(BinaryOp::Le, cast, high)?;
        Some(Expr::and(low, high))
    }
}
