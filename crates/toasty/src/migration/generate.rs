use crate::{
    Result,
    db::Capability,
    schema::{db, diff},
};

use super::Snapshot;

/// A generated database migration and the schema snapshot it advances to.
///
/// This is the reusable core of migration generation. It deliberately does not
/// include filenames, history IDs, or persistence decisions; callers own those
/// policies.
#[derive(Debug)]
pub struct Generated {
    /// The migration statements for the target database.
    pub migration: db::Migration,

    /// Snapshot of the schema after the migration is applied.
    pub snapshot: Snapshot,
}

/// Generate a database migration from `previous` to `next`.
///
/// The migration SQL is rendered in the dialect named by `capability.sql`;
/// no database connection is involved. Returns `Ok(None)` when the schemas
/// are equivalent after applying `rename_hints`, and an error when the backend
/// cannot apply the change (see [`toasty_sql::validate_migration`]).
///
/// Table and column comments the target database cannot store are dropped
/// from both schemas before diffing, so they neither produce a migration nor
/// appear in the snapshot.
pub fn generate(
    capability: &Capability,
    previous: &db::Schema,
    next: &db::Schema,
    rename_hints: &diff::RenameHints,
) -> Result<Option<Generated>> {
    let mut effective_previous = previous.clone();
    let mut effective_next = next.clone();

    filter_unsupported_comments(&mut effective_previous, capability);
    filter_unsupported_comments(&mut effective_next, capability);

    let schema_diff = diff::Schema::from(&effective_previous, &effective_next, rename_hints);

    if schema_diff.is_empty() {
        return Ok(None);
    }

    toasty_sql::validate_migration(&schema_diff, capability)?;

    Ok(Some(Generated {
        migration: toasty_sql::generate_migration(&schema_diff, capability),
        snapshot: Snapshot::new(effective_next),
    }))
}

fn filter_unsupported_comments(schema: &mut db::Schema, capability: &Capability) {
    for table in &mut schema.tables {
        if !capability.schema_comments.table {
            table.comment = None;
        }
        if !capability.schema_comments.column {
            for column in &mut table.columns {
                column.comment = None;
            }
        }
    }
}
