use toasty_core::stmt;

use crate::engine::mir;

/// Produces the number of rows `input` affected, as a single `U64` value.
///
/// The input is a write whose driver response reports an affected-row count.
/// Used for a counted delete (`Returning::Count`): the database is not asked
/// for any columns, and the result is the exact count the driver reported. A
/// counted delete the planner folds to a constant (`LIMIT 0`) is planned as
/// `U64(0)` directly and has no `CountRows`.
#[derive(Debug)]
pub(crate) struct CountRows {
    /// The node whose affected-row count is reported.
    pub(crate) input: mir::NodeId,
}

impl CountRows {
    /// The output type: always `U64`.
    pub(crate) const TY: stmt::Type = stmt::Type::U64;
}

impl From<CountRows> for mir::Node {
    fn from(value: CountRows) -> Self {
        mir::Operation::CountRows(value).into()
    }
}
