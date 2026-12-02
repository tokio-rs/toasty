use crate::stmt::{Expr, Node, Visit, VisitMut};

/// The grouping of an aggregate [`Select`](super::Select).
///
/// A select with a `GroupBy` aggregates its source rows: the returning holds
/// aggregate functions such as `COUNT(*)` and grouping keys. The grouping
/// determines how many rows the select yields:
///
/// - With no keys (implicit grouping, no `GROUP BY` clause), all source rows
///   form one group. The select is a *scalar aggregate* and yields exactly one
///   row, even when no source rows match.
/// - With keys (`GROUP BY a, b`), the select yields one row per distinct key,
///   so no source rows means no output rows.
///
/// # Examples
///
/// ```
/// use toasty_core::stmt::GroupBy;
///
/// assert!(GroupBy::implicit().is_implicit());
/// ```
#[derive(Debug, Default, Clone, PartialEq)]
pub struct GroupBy {
    /// The grouping keys. Empty for implicit grouping.
    pub exprs: Vec<Expr>,
}

impl GroupBy {
    /// Implicit grouping: all source rows form a single group.
    pub fn implicit() -> Self {
        Self { exprs: vec![] }
    }

    /// Returns `true` for implicit grouping (no `GROUP BY` keys).
    pub fn is_implicit(&self) -> bool {
        self.exprs.is_empty()
    }
}

impl Node for GroupBy {
    fn visit<V: Visit>(&self, mut visit: V) {
        visit.visit_group_by(self);
    }

    fn visit_mut<V: VisitMut>(&mut self, mut visit: V) {
        visit.visit_group_by_mut(self);
    }
}
