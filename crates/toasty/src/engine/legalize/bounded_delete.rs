//! Legalization rule: express a bounded delete as a primary-key subquery on
//! backends without a native delete limit.
//!
//! A bounded delete carries `ORDER BY` / `LIMIT` on the `DELETE` itself.
//! MySQL and MariaDB render that natively (`DELETE ... ORDER BY ... LIMIT n`).
//! PostgreSQL has no delete limit, and SQLite's depends on the optional
//! `SQLITE_ENABLE_UPDATE_DELETE_LIMIT` build flag. For those backends the
//! bound moves into a same-statement subquery that selects at most `n`
//! complete primary keys:
//!
//! ```sql
//! DELETE FROM runs
//! WHERE created_at < $1
//!   AND id IN (SELECT id FROM runs WHERE created_at < $1 ORDER BY ... LIMIT $2);
//! ```
//!
//! The outer delete keeps the original predicate, so a key selected by the
//! subquery is only deleted if its row still matches. Every primary-key
//! column takes part, so the subquery identifies at most `n` rows.

use toasty_core::{
    driver::{Capability, Dialect},
    schema::Schema,
    stmt,
};

pub(super) fn statement(schema: &Schema, capability: &Capability, stmt: &mut stmt::Statement) {
    let stmt::Statement::Delete(delete) = stmt else {
        return;
    };

    if delete.limit.is_none() || native_delete_limit(capability) {
        return;
    }

    let source = delete
        .from
        .as_table()
        .expect("bounded delete must target a table after lowering");
    let [stmt::TableRef::Table(table_id)] = &source.tables[..] else {
        panic!("bounded delete must target exactly one table; source={source:#?}");
    };

    let table = schema.db.table(*table_id);
    let key_columns: Vec<stmt::Expr> = table
        .primary_key
        .columns
        .iter()
        .map(|column| stmt::Expr::column(stmt::ExprReference::column(0, column.index)))
        .collect();

    // The subquery always projects a record (`SELECT a, b`); the outer
    // operand is the bare column for a single-column key, a row value
    // otherwise.
    let key = match &key_columns[..] {
        [column] => column.clone(),
        _ => stmt::Expr::record(key_columns.iter().cloned()),
    };

    let mut select = stmt::Select::new(delete.from.clone(), delete.filter.clone());
    select.returning = stmt::Returning::Project(stmt::Expr::record(key_columns));

    let mut keys = stmt::Query::new(select);
    keys.order_by = delete.order_by.take();
    keys.limit = delete.limit.take();

    delete.filter = stmt::Filter::and(delete.filter.take(), stmt::Expr::in_subquery(key, keys));
}

/// Whether the backend renders `ORDER BY` / `LIMIT` on a single-table
/// `DELETE` directly.
fn native_delete_limit(capability: &Capability) -> bool {
    matches!(capability.sql, Some(Dialect::Mysql | Dialect::MariaDb))
}
