use crate::stmt::{ColumnDef, DdlOptions};

use super::Statement;

use toasty_core::{
    driver::Capability,
    schema::db::{Column, ColumnId, Type},
};

/// A statement to alter a column in a table.
#[derive(Debug, Clone)]
pub struct AlterColumn {
    /// ID of the column being altered.
    pub id: ColumnId,

    /// Current column definition.
    pub column_def: ColumnDef,

    /// Changes to be made to the column.
    pub changes: AlterColumnChanges,
}

/// A statement to alter a column in a table.
#[derive(Debug, Clone)]
pub struct AlterColumnChanges {
    /// New name for the column (if renaming).
    pub new_name: Option<String>,

    /// New type information.
    pub new_ty: Option<Type>,

    /// New nullability constraint.
    pub new_not_null: Option<bool>,

    /// New auto increment behavior.
    pub new_auto_increment: Option<bool>,

    /// New column comment. `Some(None)` removes the comment.
    pub new_comment: Option<Option<String>>,
}

impl AlterColumnChanges {
    /// Computes the set of changes between two column definitions.
    ///
    /// Each field is `Some` only when the corresponding property differs
    /// between `previous` and `next`.
    pub fn from_diff(previous: &Column, next: &Column) -> Self {
        Self {
            new_name: (previous.name != next.name).then(|| next.name.clone()),
            new_ty: (previous.storage_ty != next.storage_ty).then(|| next.storage_ty.clone()),
            new_not_null: (previous.nullable != next.nullable).then_some(!next.nullable),
            new_auto_increment: (previous.auto_increment != next.auto_increment)
                .then_some(next.auto_increment),
            new_comment: (previous.comment != next.comment).then(|| next.comment.clone()),
        }
    }

    /// Splits up this set of changes into a [`Vec`] of individual changes.
    ///
    /// The rename change is emitted last so that any preceding statements
    /// (type, nullability, auto-increment, comment) still find the column
    /// under its pre-rename name.
    pub fn split(self) -> Vec<Self> {
        let Self {
            new_name,
            new_ty,
            new_not_null,
            new_auto_increment,
            new_comment,
        } = self;
        let default = AlterColumnChanges {
            new_name: None,
            new_ty: None,
            new_not_null: None,
            new_auto_increment: None,
            new_comment: None,
        };
        let mut result = vec![];
        if new_ty.is_some() {
            result.push(Self {
                new_ty,
                ..default.clone()
            });
        }
        if new_not_null.is_some() {
            result.push(Self {
                new_not_null,
                ..default.clone()
            });
        }
        if new_auto_increment.is_some() {
            result.push(Self {
                new_auto_increment,
                ..default.clone()
            });
        }
        if new_comment.is_some() {
            result.push(Self {
                new_comment,
                ..default.clone()
            });
        }
        if new_name.is_some() {
            result.push(Self {
                new_name,
                ..default.clone()
            });
        }
        result
    }

    /// Returns `true` if any type-level property changed (type, nullability, or auto-increment).
    pub fn has_type_change(&self) -> bool {
        self.new_ty.is_some() || self.new_not_null.is_some() || self.new_auto_increment.is_some()
    }

    /// Returns `true` if any column property changed.
    pub fn is_empty(&self) -> bool {
        self.new_name.is_none()
            && self.new_ty.is_none()
            && self.new_not_null.is_none()
            && self.new_auto_increment.is_none()
            && self.new_comment.is_none()
    }
}

impl Statement {
    /// Alters a column.
    ///
    /// `column` is the column's current definition, including its current
    /// comment, so that dialects which restate the whole column (MySQL's
    /// `CHANGE COLUMN`) keep any property `changes` leaves untouched.
    pub fn alter_column(
        column: &Column,
        changes: AlterColumnChanges,
        capability: &Capability,
    ) -> Self {
        Self::alter_column_with(column, changes, capability, &DdlOptions::default())
    }

    pub(crate) fn alter_column_with(
        column: &Column,
        changes: AlterColumnChanges,
        capability: &Capability,
        options: &DdlOptions,
    ) -> Self {
        let mut column_def =
            ColumnDef::from_schema(column, &capability.storage_types, capability, options);
        column_def.comment = column.comment.clone();
        AlterColumn {
            id: column.id,
            column_def,
            changes,
        }
        .into()
    }
}

impl From<AlterColumn> for Statement {
    fn from(value: AlterColumn) -> Self {
        Self::AlterColumn(value)
    }
}
