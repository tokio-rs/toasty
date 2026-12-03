use toasty_core::stmt;

use crate::engine::mir;

/// A constant value.
///
/// Used to inject static data into the operation graph, such as literal values
/// from the query or pre-computed results. Usually a list of rows standing in
/// for a statement's data load; a statement whose result is a single value
/// (a counted delete folded to `0`) uses a scalar.
#[derive(Debug)]
pub(crate) struct Const {
    /// The constant rows.
    pub(crate) value: stmt::Value,

    /// The type of this constant.
    pub(crate) ty: stmt::Type,
}

impl From<Const> for mir::Node {
    fn from(value: Const) -> Self {
        mir::Operation::Const(value).into()
    }
}
