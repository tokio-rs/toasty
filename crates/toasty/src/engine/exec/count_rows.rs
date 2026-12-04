use crate::{
    Result,
    engine::{exec::Exec, mir},
};
use toasty_core::{
    driver::{ExecResponse, Rows},
    stmt,
};

impl Exec<'_> {
    pub(super) async fn exec_count_rows(
        &mut self,
        action: &mir::CountRows,
    ) -> Result<ExecResponse> {
        let response = self.vars.load(action.input).await?;

        // The input is a delete sent without a RETURNING clause, so the driver
        // reports an affected-row count. Deletes the planner folds to a
        // constant (`LIMIT 0`) never reach this node.
        let Rows::Count(count) = response.values else {
            unreachable!("counted delete input must be a row count");
        };

        Ok(ExecResponse::from_rows(Rows::Value(stmt::Value::U64(
            count,
        ))))
    }
}
