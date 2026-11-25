use std::{borrow::Cow, collections::HashSet};

use toasty_core::{
    driver::{Capability, Dialect},
    schema::{
        db::{Column, ColumnId, Migration, Schema, Table, TableId, Type, TypeEnum},
        diff,
    },
};

mod aurora_dsql;

use crate::Serializer;
use crate::stmt::{
    AlterColumnChanges, AlterTable, AlterTableAction, DdlOptions, DropTable, Name, Statement,
};

/// Returns `true` if a named enum change is handled at the type level and
/// should not produce column-level DDL.
fn is_named_enum_type_only_change(
    previous: &Column,
    next: &Column,
    renamed_types: &HashSet<(&str, &str)>,
) -> bool {
    if previous.name != next.name
        || previous.comment != next.comment
        || previous.nullable != next.nullable
        || previous.primary_key != next.primary_key
        || previous.auto_increment != next.auto_increment
    {
        return false;
    }

    // A scalar ↔ array change is a real column type change, so both sides
    // must have the same shape.
    let same_shape = matches!(
        (&previous.storage_ty, &next.storage_ty),
        (Type::Enum(_), Type::Enum(_)) | (Type::List(_), Type::List(_))
    );

    if !same_shape {
        return false;
    }

    matches!(
        (
            previous.storage_ty.named_enum(),
            next.storage_ty.named_enum(),
        ),
        (
            Some(TypeEnum { name: Some(a), .. }),
            Some(TypeEnum { name: Some(b), .. }),
        ) if a == b || renamed_types.contains(&(a.as_str(), b.as_str()))
    )
}

/// Whether a table keeps its primary key: the same columns in the same order,
/// apart from column renames. The key is created with the table and keeps
/// working across these renames, so its index needs no DDL then.
fn primary_key_unchanged(previous: &Table, next: &Table, columns: &[diff::Column<'_>]) -> bool {
    let name_after = |id: ColumnId| {
        columns
            .iter()
            .find_map(|item| match item {
                diff::Column::Alter { previous, next } if previous.id == id => Some(&next.name),
                _ => None,
            })
            .unwrap_or(&previous.columns[id.index].name)
    };
    previous.primary_key.columns.len() == next.primary_key.columns.len()
        && previous
            .primary_key
            .columns
            .iter()
            .zip(&next.primary_key.columns)
            .all(|(p, n)| *name_after(*p) == next.columns[n.index].name)
}

/// Generates the SQL [`Migration`] for a schema diff in the dialect named by
/// `capability.sql`. PostgreSQL gets one batch; other dialects get breakpoint
/// markers so drivers can execute one statement at a time.
///
/// For [`Capability::AURORA_DSQL`] (selected by its `driver_name`), every
/// statement is its own step, indexes
/// are built with `CREATE INDEX ASYNC`, and identity columns get
/// `CACHE 65536`. Call [`validate_migration`] first: this function does not
/// check that the backend can apply the diff.
///
/// # Panics
///
/// Panics if `capability.sql` is `None`.
pub fn generate_migration(schema_diff: &diff::Schema<'_>, capability: &Capability) -> Migration {
    let dialect = capability
        .sql
        .expect("cannot generate a SQL migration for a non-SQL capability");

    let dsql = aurora_dsql::is_aurora_dsql(capability);
    let statements = if dsql {
        MigrationStatement::from_diff_with(
            schema_diff,
            &aurora_dsql::MIGRATION_CAPABILITY,
            &aurora_dsql::DDL_OPTIONS,
        )
    } else {
        MigrationStatement::from_diff(schema_diff, capability)
    };

    let sql_strings: Vec<String> = statements
        .iter()
        .map(|stmt| Serializer::new(dialect, stmt.schema()).serialize(stmt.statement()))
        .collect();

    if dsql {
        // Aurora DSQL runs one DDL statement per transaction.
        return Migration::new_sql_with_breakpoints(&sql_strings);
    }

    match dialect {
        Dialect::Postgresql => Migration::new_sql(sql_strings.join("\n")),
        Dialect::Sqlite | Dialect::Mysql | Dialect::MariaDb => {
            Migration::new_sql_with_breakpoints(&sql_strings)
        }
    }
}

/// Checks that the backend described by `capability` can apply a schema diff,
/// before any migration is generated, written, or run.
///
/// Returns [`toasty_core::Error::unsupported_feature`] naming the first change
/// [`Capability::AURORA_DSQL`] cannot apply (for example, a column type
/// change). Every diff is accepted for the other backends.
pub fn validate_migration(
    schema_diff: &diff::Schema<'_>,
    capability: &Capability,
) -> toasty_core::Result<()> {
    if aurora_dsql::is_aurora_dsql(capability) {
        return aurora_dsql::validate_migration(schema_diff);
    }
    Ok(())
}

/// A migration step pairing a DDL [`Statement`] with the [`Schema`] it applies against.
///
/// Each `MigrationStatement` carries a snapshot of the schema at the point where
/// the statement should be serialized. This is necessary because rename and
/// recreation operations modify the schema as they go.
pub struct MigrationStatement<'a> {
    statement: Statement,
    schema: Cow<'a, Schema>,
}

impl<'a> MigrationStatement<'a> {
    fn new(statement: Statement, schema: Cow<'a, Schema>) -> Self {
        MigrationStatement { statement, schema }
    }

    /// Generates migration statements from a [`diff::Schema`].
    ///
    /// Walks the diff's type, table, column, and index changes and produces
    /// the corresponding DDL statements. Type changes (CREATE TYPE, ALTER
    /// TYPE) are emitted before table changes. On databases that lack
    /// `ALTER COLUMN` support (e.g. SQLite), column type changes trigger a
    /// full table recreation sequence.
    pub fn from_diff(schema_diff: &'a diff::Schema<'a>, capability: &Capability) -> Vec<Self> {
        Self::from_diff_with(schema_diff, capability, &DdlOptions::default())
    }

    /// Generates migration statements from a [`diff::Schema`], rendering DDL
    /// with driver [`DdlOptions`].
    pub fn from_diff_with(
        schema_diff: &'a diff::Schema<'a>,
        capability: &Capability,
        options: &DdlOptions,
    ) -> Vec<Self> {
        let mut result = Vec::new();
        let types_diff = schema_diff.types();
        let renamed_types: HashSet<(&str, &str)> = types_diff
            .iter()
            .filter_map(|item| match item {
                diff::Type::Rename { previous, next } => Some((
                    previous.name.as_deref().expect("named enum type"),
                    next.name.as_deref().expect("named enum type"),
                )),
                _ => None,
            })
            .collect();

        // Emit enum type changes before table changes (tables may reference
        // newly created types).
        if capability.named_enum_types {
            for item in types_diff.iter() {
                match item {
                    diff::Type::Create(ty) => {
                        result.push(Self::new(
                            Statement::create_enum_type(ty),
                            Cow::Borrowed(schema_diff.next()),
                        ));
                    }
                    diff::Type::Rename { previous, next } => {
                        result.push(Self::new(
                            Statement::rename_type(
                                previous.name.as_deref().expect("named enum type"),
                                next.name.as_deref().expect("named enum type"),
                            ),
                            Cow::Borrowed(schema_diff.previous()),
                        ));
                    }
                    diff::Type::AddVariants { ty, added } => {
                        let type_name = ty.name.as_deref().expect("named enum type");
                        for variant in added {
                            result.push(Self::new(
                                Statement::alter_type_add_value(type_name, variant),
                                Cow::Borrowed(schema_diff.next()),
                            ));
                        }
                    }
                }
            }
        }

        for table in schema_diff.tables().iter() {
            match table {
                diff::Table::Create(table) => {
                    result.push(Self::new(
                        Statement::create_table_with(table, capability, options),
                        Cow::Borrowed(schema_diff.next()),
                    ));
                    if capability.schema_comments.table
                        && let Some(comment) = table.comment.as_deref()
                    {
                        result.push(Self::new(
                            Statement::set_table_comment(table.name.as_str(), Some(comment)),
                            Cow::Borrowed(schema_diff.next()),
                        ));
                    }
                    if capability.schema_comments.column {
                        for column in &table.columns {
                            if column.comment.is_some() {
                                result.push(Self::new(
                                    Statement::set_column_comment(
                                        table.name.as_str(),
                                        column,
                                        capability,
                                    ),
                                    Cow::Borrowed(schema_diff.next()),
                                ));
                            }
                        }
                    }
                    for index in &table.indices {
                        if index.primary_key {
                            continue; // PK indices are created as part of CREATE TABLE
                        }
                        result.push(Self::new(
                            Statement::create_index_with(index, options),
                            Cow::Borrowed(schema_diff.next()),
                        ));
                    }
                }
                diff::Table::Drop(table) => result.push(Self::new(
                    Statement::drop_table(table),
                    Cow::Borrowed(schema_diff.previous()),
                )),
                diff::Table::Alter {
                    previous,
                    next,
                    columns,
                    indices,
                    ..
                } => {
                    let mut schema = Cow::Borrowed(schema_diff.previous());
                    if previous.name != next.name {
                        result.push(Self::new(
                            Statement::alter_table_rename_to(previous, &next.name),
                            schema.clone(),
                        ));
                        schema.to_mut().table_mut(previous.id).name = next.name.clone();
                    }

                    // Check if any column alteration requires table recreation
                    // (e.g. SQLite can't alter column type/nullability/auto_increment)
                    let needs_recreation = !capability.schema_mutations.alter_column_type
                        && columns.iter().any(|item| {
                            matches!(
                                item,
                                diff::Column::Alter {
                                    previous: prev_col,
                                    next: next_col
                                } if AlterColumnChanges::from_diff(prev_col, next_col).has_type_change()
                                    && !(capability.named_enum_types
                                        && is_named_enum_type_only_change(
                                            prev_col,
                                            next_col,
                                            &renamed_types,
                                        ))
                            )
                        });

                    // A kept primary key's index only changes name with the table or
                    // column; it was never created under that name, so leave it alone.
                    let same_pk = primary_key_unchanged(previous, next, columns);

                    // Drop existing indices before changing columns because they may
                    // reference a column that is being removed or altered.
                    for item in indices.iter() {
                        match item {
                            diff::Index::Drop(index) if same_pk && index.primary_key => {}
                            diff::Index::Alter { previous, .. }
                                if same_pk && previous.primary_key => {}
                            diff::Index::Drop(index) => {
                                result.push(Self::new(
                                    Statement::drop_index(index),
                                    Cow::Borrowed(schema_diff.previous()),
                                ));
                            }
                            diff::Index::Alter { previous, .. } => {
                                result.push(Self::new(
                                    Statement::drop_index(previous),
                                    Cow::Borrowed(schema_diff.previous()),
                                ));
                            }
                            diff::Index::Create(_) => {}
                        }
                    }

                    if needs_recreation {
                        Self::emit_table_recreation(
                            &mut result,
                            schema,
                            previous,
                            next,
                            columns,
                            capability,
                            options,
                        );
                    } else {
                        Self::emit_column_changes(
                            &mut result,
                            schema,
                            previous.id,
                            columns,
                            capability,
                            options,
                            &renamed_types,
                        );

                        if capability.schema_comments.table && previous.comment != next.comment {
                            result.push(Self::new(
                                Statement::set_table_comment(
                                    next.name.as_str(),
                                    next.comment.as_deref(),
                                ),
                                Cow::Borrowed(schema_diff.next()),
                            ));
                        }
                    }

                    // Create new indices after the column changes so they reference
                    // the next schema's column definitions.
                    for item in indices.iter() {
                        match item {
                            diff::Index::Create(index) if same_pk && index.primary_key => {}
                            diff::Index::Alter { next, .. } if same_pk && next.primary_key => {}
                            diff::Index::Create(index) => {
                                result.push(Self::new(
                                    Statement::create_index_with(index, options),
                                    Cow::Borrowed(schema_diff.next()),
                                ));
                            }
                            diff::Index::Alter { next, .. } => {
                                result.push(Self::new(
                                    Statement::create_index_with(next, options),
                                    Cow::Borrowed(schema_diff.next()),
                                ));
                            }
                            diff::Index::Drop(_) => {}
                        }
                    }
                }
            }
        }
        result
    }

    fn emit_table_recreation(
        result: &mut Vec<Self>,
        schema: Cow<'a, Schema>,
        previous: &Table,
        next: &Table,
        columns: &[diff::Column<'_>],
        capability: &Capability,
        options: &DdlOptions,
    ) {
        let current_name = schema.table(previous.id).name.clone();
        let temp_name = format!("_toasty_new_{}", current_name);

        // 1. PRAGMA foreign_keys = OFF
        result.push(Self::new(
            Statement::pragma_disable_foreign_keys(),
            schema.clone(),
        ));

        // 2. CREATE TABLE temp with new schema
        let temp_schema = {
            let mut s = schema.as_ref().clone();
            let t = s.table_mut(next.id);
            t.name = temp_name.clone();
            t.columns = next.columns.clone();
            t.primary_key = next.primary_key.clone();
            s
        };
        result.push(Self::new(
            Statement::create_table_with(next, capability, options),
            Cow::Owned(temp_schema),
        ));

        // 3. INSERT INTO temp SELECT ... FROM current
        let column_mappings: Vec<(Name, Name)> = next
            .columns
            .iter()
            .filter(|col| {
                // Skip added columns (no source data)
                !columns
                    .iter()
                    .any(|item| matches!(item, diff::Column::Add(c) if c.id == col.id))
            })
            .map(|col| {
                let target_name = Name::from(&col.name[..]);
                // Check if this column was renamed
                let source_name = columns
                    .iter()
                    .find_map(|item| match item {
                        diff::Column::Alter {
                            previous: prev_col,
                            next: next_col,
                        } if next_col.id == col.id && prev_col.name != next_col.name => {
                            Some(Name::from(&prev_col.name[..]))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| Name::from(&col.name[..]));
                (target_name, source_name)
            })
            .collect();

        result.push(Self::new(
            Statement::copy_table(
                Name::from(current_name.as_str()),
                Name::from(temp_name.as_str()),
                column_mappings,
            ),
            schema.clone(),
        ));

        // 4. DROP TABLE current
        result.push(Self::new(
            DropTable {
                name: Name::from(current_name.as_str()),
                if_exists: false,
            }
            .into(),
            schema.clone(),
        ));

        // 5. ALTER TABLE temp RENAME TO current
        result.push(Self::new(
            AlterTable {
                name: Name::from(temp_name.as_str()),
                action: AlterTableAction::RenameTo(Name::from(current_name.as_str())),
            }
            .into(),
            schema.clone(),
        ));

        if capability.schema_comments.table
            && let Some(comment) = next.comment.as_deref()
        {
            result.push(Self::new(
                Statement::set_table_comment(current_name.as_str(), Some(comment)),
                schema.clone(),
            ));
        }
        if capability.schema_comments.column {
            for column in &next.columns {
                if column.comment.is_some() {
                    result.push(Self::new(
                        Statement::set_column_comment(current_name.as_str(), column, capability),
                        schema.clone(),
                    ));
                }
            }
        }

        // 6. PRAGMA foreign_keys = ON
        result.push(Self::new(
            Statement::pragma_enable_foreign_keys(),
            schema.clone(),
        ));
    }

    fn emit_column_changes(
        result: &mut Vec<Self>,
        schema: Cow<'a, Schema>,
        table: TableId,
        columns: &[diff::Column<'_>],
        capability: &Capability,
        options: &DdlOptions,
        renamed_types: &HashSet<(&str, &str)>,
    ) {
        for item in columns.iter() {
            match item {
                diff::Column::Add(column) => {
                    result.push(Self::new(
                        Statement::add_column_with(table, column, capability, options),
                        schema.clone(),
                    ));
                    if capability.schema_comments.column && column.comment.is_some() {
                        let table_name = schema.table(table).name.as_str();
                        result.push(Self::new(
                            Statement::set_column_comment(table_name, column, capability),
                            schema.clone(),
                        ));
                    }
                }
                diff::Column::Drop(column) => {
                    result.push(Self::new(Statement::drop_column(column), schema.clone()));
                }
                diff::Column::Alter {
                    previous,
                    next: col_next,
                } => {
                    // Skip column-level DDL for named enum changes handled by
                    // ALTER TYPE.
                    if capability.named_enum_types
                        && is_named_enum_type_only_change(previous, col_next, renamed_types)
                    {
                        continue;
                    }

                    let mut changes = AlterColumnChanges::from_diff(previous, col_next);
                    if !capability.schema_comments.column {
                        changes.new_comment = None;
                    }
                    if aurora_dsql::is_aurora_dsql(capability)
                        && aurora_dsql::same_enum_values(&previous.storage_ty, &col_next.storage_ty)
                    {
                        changes.new_ty = None;
                    }
                    if changes.is_empty() {
                        continue;
                    }

                    let changes = if capability.schema_mutations.alter_column_properties_atomic {
                        vec![changes]
                    } else {
                        changes.split()
                    };

                    for changes in changes {
                        result.push(Self::new(
                            Statement::alter_column_with(previous, changes, capability, options),
                            schema.clone(),
                        ));
                    }
                }
            }
        }
    }

    /// Returns the DDL statement for this migration step.
    pub fn statement(&self) -> &Statement {
        &self.statement
    }

    /// Returns the schema snapshot this statement should be serialized against.
    pub fn schema(&self) -> &Schema {
        &self.schema
    }
}
