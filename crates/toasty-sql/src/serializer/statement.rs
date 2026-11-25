use super::{ColumnAlias, Comma, Delimited, Ident, ToSql};

use crate::{
    serializer::Dialect,
    stmt::{self, AlterColumnChanges, ColumnDef},
};
use toasty_core::{schema::db, stmt::SourceTableId};

struct ColumnsWithConstraints<'a>(&'a stmt::CreateTable);

impl ToSql for ColumnsWithConstraints<'_> {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        // SQLite needs the PK specified with the auto increment
        let trailing_pk = if f.serializer.is_sqlite() {
            // Sqlite only supports auto incrementing columns if they are the only primary key.
            match self.0.columns.iter().filter(|c| c.auto_increment).count() {
                0 => true,
                1 => {
                    // In this case, the primary key **must** be the auto incrementing column
                    let Some(pk) = self.0.primary_key.as_deref().and_then(|pk| pk.as_record())
                    else {
                        todo!("Toasty should catch this earlier")
                    };

                    let [stmt::Expr::Reference(pk)] = &pk.fields[..] else {
                        todo!("Toasty should catch this earlier")
                    };

                    let pk = pk.as_expr_column_unwrap();

                    assert_eq!(0, pk.nesting);
                    assert!(
                        self.0.columns[pk.column].auto_increment,
                        "Toasty should catch this earlier"
                    );

                    false
                }
                _ => panic!("Toasty should catch this case earlier"),
            }
        } else {
            true
        };

        let has_trailing_pk = self.0.primary_key.is_some() && trailing_pk;

        for (index, column) in self.0.columns.iter().enumerate() {
            fmt!(f, "\n    " column);
            if index < self.0.columns.len() - 1 || has_trailing_pk {
                fmt!(f, ",");
            }
        }

        match &self.0.primary_key {
            Some(pk) if trailing_pk => fmt!(f, "\n    PRIMARY KEY " pk "\n"),
            _ => fmt!(f, "\n"),
        }
    }
}

impl ToSql for &stmt::CreateIndex {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let index = f.serializer.index(self.index);
        let table = f.serializer.table(self.on);
        let index_name = Ident(&index.name);
        let table_name = Ident(&table.name);
        let columns = Comma(&self.columns);
        let unique = if self.unique { "UNIQUE " } else { "" };
        let mode = if self.async_build { "ASYNC " } else { "" };

        // Create a new expression scope to serialize the statement
        let mut f = f.scope(table);

        fmt!(
            &mut f, "CREATE " unique "INDEX " mode index_name " ON " table_name " (" columns ")"
        );
    }
}

impl ToSql for &stmt::AddColumn {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let table = f.serializer.table(self.table);
        let table_name = Ident(&table.name);

        // Create new expression scope to serialize the statement
        let mut f = f.scope(table);

        fmt!(
            &mut f, "ALTER TABLE " table_name " ADD COLUMN " self.column
        );
    }
}

impl ToSql for &stmt::AlterColumn {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let table = f.serializer.table(self.id.table);
        let table_name = Ident(&table.name);

        // Create new expression scope to serialize the statement
        let mut f = f.scope(table);

        let column_name = Ident(&self.column_def.name);

        match f.serializer.dialect {
            Dialect::Postgresql => match &self.changes {
                AlterColumnChanges {
                    new_name: Some(name),
                    new_ty: None,
                    new_not_null: None,
                    new_auto_increment: None,
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " RENAME COLUMN " column_name " TO " Ident(name.as_str()))
                }
                AlterColumnChanges {
                    new_name: None,
                    new_ty: Some(ty),
                    new_not_null: None,
                    new_auto_increment: None,
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " ALTER COLUMN " column_name " TYPE " ty);

                    if let Some(intermediate_ty) =
                        enum_change_intermediate_ty(&self.column_def.ty, ty)
                    {
                        fmt!(
                            &mut f,
                            " USING " Ident(&self.column_def.name) "::" intermediate_ty "::" ty
                        );
                    }
                }
                AlterColumnChanges {
                    new_name: None,
                    new_ty: None,
                    new_not_null: Some(true),
                    new_auto_increment: None,
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " ALTER COLUMN " column_name " SET NOT NULL")
                }
                AlterColumnChanges {
                    new_name: None,
                    new_ty: None,
                    new_not_null: Some(false),
                    new_auto_increment: None,
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " ALTER COLUMN " column_name " DROP NOT NULL")
                }
                AlterColumnChanges {
                    new_name: None,
                    new_ty: None,
                    new_not_null: None,
                    new_auto_increment: Some(true),
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " ALTER COLUMN " column_name " ADD GENERATED BY DEFAULT AS IDENTITY");
                    if let Some(cache) = self.column_def.identity_cache {
                        fmt!(&mut f, " (CACHE " cache ")");
                    }
                }
                AlterColumnChanges {
                    new_name: None,
                    new_ty: None,
                    new_not_null: None,
                    new_auto_increment: Some(false),
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " ALTER COLUMN " column_name " DROP IDENTITY")
                }
                AlterColumnChanges {
                    new_name: None,
                    new_ty: None,
                    new_not_null: None,
                    new_auto_increment: None,
                    new_comment: Some(comment),
                } => {
                    fmt!(&mut f, "COMMENT ON COLUMN " table_name "." column_name " IS ");
                    match comment {
                        Some(comment) => {
                            toasty_core::stmt::Value::String(comment.clone()).to_sql(&mut f)
                        }
                        None => fmt!(&mut f, "NULL"),
                    }
                }
                _ => panic!(
                    "PostgreSQL does not support modifying multiple column properties in one ALTER TABLE statement"
                ),
            },
            Dialect::Mysql | Dialect::MariaDb => {
                let new_column_def = ColumnDef {
                    name: self
                        .changes
                        .new_name
                        .as_ref()
                        .unwrap_or(&self.column_def.name)
                        .clone(),
                    ty: self
                        .changes
                        .new_ty
                        .as_ref()
                        .unwrap_or(&self.column_def.ty)
                        .clone(),
                    not_null: self
                        .changes
                        .new_not_null
                        .unwrap_or(self.column_def.not_null),
                    auto_increment: self
                        .changes
                        .new_auto_increment
                        .unwrap_or(self.column_def.auto_increment),
                    check: self.column_def.check.clone(),
                    comment: self
                        .changes
                        .new_comment
                        .as_ref()
                        .unwrap_or(&self.column_def.comment)
                        .clone(),
                    identity_cache: self.column_def.identity_cache,
                };
                fmt!(&mut f, "ALTER TABLE " table_name " CHANGE COLUMN " column_name " " new_column_def)
            }
            Dialect::Sqlite => match &self.changes {
                AlterColumnChanges {
                    new_name: Some(name),
                    new_ty: None,
                    new_not_null: None,
                    new_auto_increment: None,
                    new_comment: None,
                } => {
                    fmt!(&mut f, "ALTER TABLE " table_name " RENAME COLUMN " column_name " TO " Ident(name.as_str()))
                }
                _ => panic!("SQLite only supports renaming columns in ALTER TABLE statement"),
            },
        }
    }
}

/// Returns the text type used to convert between distinct PostgreSQL enum types.
/// PostgreSQL does not define casts between separately declared enums, even when
/// their variants match, so `ALTER COLUMN ... TYPE` must cast each value through
/// its textual label. See <https://wiki.postgresql.org/wiki/Mass_type_replacement>.
fn enum_change_intermediate_ty(previous: &db::Type, next: &db::Type) -> Option<&'static str> {
    match (previous, next) {
        (db::Type::Enum(previous), db::Type::Enum(next)) if previous.name != next.name => {
            Some("TEXT")
        }
        (db::Type::List(previous), db::Type::List(next)) => {
            match (previous.as_ref(), next.as_ref()) {
                (db::Type::Enum(previous), db::Type::Enum(next)) if previous.name != next.name => {
                    Some("TEXT[]")
                }
                _ => None,
            }
        }
        _ => None,
    }
}

impl ToSql for &stmt::AlterTable {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match &self.action {
            stmt::AlterTableAction::RenameTo(new_name) => {
                fmt!(f, "ALTER TABLE " self.name " RENAME TO " new_name);
            }
        }
    }
}

impl ToSql for &stmt::CopyTable {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let target_cols = Comma(self.columns.iter().map(|(target, _)| target));
        let source_cols = Comma(self.columns.iter().map(|(_, source)| source));
        fmt!(f, "INSERT INTO " self.target " (" target_cols ") SELECT " source_cols " FROM " self.source);
    }
}

impl ToSql for &stmt::CreateTable {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let table = f.serializer.table(self.table);
        let name = Ident(&table.name);
        let columns = ColumnsWithConstraints(self);

        // Create new expression scope to serialize the statement
        let mut f = f.scope(table);

        fmt!(
            &mut f, "CREATE TABLE " name " (" columns ")"
        );
    }
}

impl ToSql for &stmt::CreateType {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        use toasty_core::stmt::Value;

        let name = self
            .ty
            .name
            .as_deref()
            .expect("CREATE TYPE requires a type name");
        let name = Ident(name);

        fmt!(f, "CREATE TYPE " name " AS ENUM (");
        for (i, variant) in self.ty.variants.iter().enumerate() {
            if i > 0 {
                f.dst.push_str(", ");
            }
            Value::String(variant.name.clone()).to_sql(f);
        }
        f.dst.push(')');
    }
}

impl ToSql for &stmt::AlterType {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        use toasty_core::stmt::Value;

        let name = Ident(&self.type_name);

        fmt!(f, "ALTER TYPE " name " ADD VALUE ");
        Value::String(self.variant.name.clone()).to_sql(f);
    }
}

impl ToSql for &stmt::RenameType {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        fmt!(
            f,
            "ALTER TYPE " Ident(&self.type_name) " RENAME TO " Ident(&self.new_name)
        );
    }
}

impl ToSql for &stmt::Delete {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        assert!(self.returning.is_none());

        // Conditions never reach the serializer: the planner rewrites a
        // conditional DELETE into a CTE or read-modify-write plan (see
        // `plan_conditional_sql_query_as_*`), stripping the condition and
        // folding its check into a filter predicate.
        debug_assert!(
            self.condition.is_none(),
            "SQL DELETE condition should have been lowered by the planner; condition={:#?}",
            self.condition
        );

        // A bounded delete reaches the serializer with `ORDER BY` / `LIMIT`
        // only on backends with `Capability::native_delete_limit`. Elsewhere the engine's legalization moved the bound into
        // a primary-key subquery in the filter.
        debug_assert!(
            self.limit.is_some() || self.order_by.is_none(),
            "DELETE ORDER BY without LIMIT; stmt={self:#?}"
        );

        // Create a new expression scope to serialize the statement
        let mut f = f.scope(self);
        f.alias = true;

        let order_by = self.order_by.as_ref().map(|order_by| (" ", order_by));
        let limit = self.limit.as_ref().map(|limit| (" ", limit));

        fmt!(&mut f, "DELETE FROM " self.from self.filter order_by limit);
    }
}

impl ToSql for &stmt::Filter {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        if let Some(expr) = &self.expr {
            fmt!(f, " WHERE " expr);
        }
    }
}

impl ToSql for &stmt::Direction {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::Direction::Asc => fmt!(f, "ASC"),
            stmt::Direction::Desc => fmt!(f, "DESC"),
        }
    }
}

impl ToSql for &stmt::DropColumn {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let table = f.serializer.table(self.table);
        let table_name = Ident(&table.name);
        let if_exists = if self.if_exists { "IF EXISTS " } else { "" };

        // Create new expression scope to serialize the statement
        let mut f = f.scope(table);

        fmt!(&mut f, "ALTER TABLE " table_name " DROP COLUMN " if_exists self.name);
    }
}

impl ToSql for &stmt::DropIndex {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let if_exists = if self.if_exists { "IF EXISTS " } else { "" };
        fmt!(f, "DROP INDEX " if_exists self.name);
    }
}

impl ToSql for &stmt::Pragma {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        if !f.serializer.is_sqlite() {
            panic!("\"PRAGMA\" statements only supported in SQLite");
        }
        match &self.value {
            Some(value) => fmt!(f, "PRAGMA " self.name.as_str() " = " value.as_str()),
            None => fmt!(f, "PRAGMA " self.name.as_str()),
        }
    }
}

impl ToSql for &stmt::SetTableComment {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match f.serializer.dialect {
            Dialect::Postgresql => {
                fmt!(f, "COMMENT ON TABLE " self.table " IS ");
                match &self.comment {
                    Some(comment) => toasty_core::stmt::Value::String(comment.clone()).to_sql(f),
                    None => fmt!(f, "NULL"),
                }
            }
            Dialect::Mysql | Dialect::MariaDb => {
                let comment = self.comment.clone().unwrap_or_default();
                fmt!(f, "ALTER TABLE " self.table " COMMENT = " toasty_core::stmt::Value::String(comment));
            }
            Dialect::Sqlite => panic!("SQLite does not support table comments"),
        }
    }
}

impl ToSql for &stmt::SetColumnComment {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match f.serializer.dialect {
            Dialect::Postgresql => {
                fmt!(f, "COMMENT ON COLUMN " self.table "." Ident(&self.column.name) " IS ");
                match &self.column.comment {
                    Some(comment) => toasty_core::stmt::Value::String(comment.clone()).to_sql(f),
                    None => fmt!(f, "NULL"),
                }
            }
            Dialect::Mysql | Dialect::MariaDb => {
                fmt!(f, "ALTER TABLE " self.table " MODIFY COLUMN " self.column);
                if self.column.comment.is_none() {
                    fmt!(f, " COMMENT ''");
                }
            }
            Dialect::Sqlite => panic!("SQLite does not support column comments"),
        }
    }
}

impl ToSql for &stmt::DropTable {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let if_exists = if self.if_exists { "IF EXISTS " } else { "" };
        fmt!(f, "DROP TABLE " if_exists self.name);
    }
}

impl ToSql for &stmt::Insert {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        // Create a new expression scope to serialize the statement
        let mut f = f.scope(self);

        let returning = self
            .returning
            .as_ref()
            .map(|returning| (" RETURNING ", returning));

        if returning.is_some() && matches!(f.serializer.dialect, Dialect::Mysql) {
            panic!(
                "MySQL does not support the RETURNING clause with INSERT statements; returning={returning:#?}"
            );
        }

        f.in_insert = true;

        let upsert = self.upsert.as_ref().map(|_| UpsertClause(self));

        fmt!(
            &mut f, "INSERT INTO " self.target " " self.source upsert returning
        );
    }
}

struct UpsertClause<'a>(&'a stmt::Insert);

impl ToSql for UpsertClause<'_> {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let insert = self.0;
        let upsert = insert.upsert.as_ref().unwrap();
        let target = insert.target.as_table_unwrap();
        let stmt::UpsertTarget::Columns(columns) = &upsert.target else {
            panic!("upsert target must be lowered before SQL serialization")
        };
        let columns = Comma(
            columns
                .iter()
                .map(|column| f.serializer.column_name(*column)),
        );

        fmt!(f, " ON CONFLICT (" columns ")");
        match upsert.action {
            stmt::UpsertAction::Ignore => fmt!(f, " DO NOTHING"),
            stmt::UpsertAction::Update => {
                let table = f.serializer.table(target.table);
                let assignments = AssignmentList::upsert(table, &upsert.shared);
                fmt!(f, " DO UPDATE SET " assignments);
            }
        }
    }
}

impl ToSql for &stmt::InsertTarget {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::InsertTarget::Table(insert_table) => {
                let table_name = f.serializer.table_name(insert_table);
                let columns = Comma(
                    insert_table
                        .columns
                        .iter()
                        .map(|column_id| f.serializer.column_name(*column_id)),
                );

                fmt!(f, table_name " (" columns ")");
            }
            _ => todo!("self={self:?}"),
        }
    }
}

impl ToSql for &stmt::Limit {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::Limit::Cursor(cursor) => {
                assert!(
                    cursor.after.is_none(),
                    "Limit::Cursor with after cannot be serialized to SQL, should already be lowered"
                );
                fmt!(f, "LIMIT " cursor.page_size);
            }
            stmt::Limit::Offset(limit_offset) => {
                fmt!(f, "LIMIT " limit_offset.limit);
                if let Some(offset) = limit_offset.offset.as_ref() {
                    fmt!(f, " OFFSET " offset);
                }
            }
        }
    }
}

impl ToSql for &stmt::Query {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        // Create a new expression scope to serialize the statement
        let mut f = f.scope(self);
        f.alias = true;

        let locks = if self.locks.is_empty() {
            None
        } else {
            Some((" ", Delimited(&self.locks, " ")))
        };

        let body = &self.body;
        let order_by = self.order_by.as_ref().map(|order_by| (" ", order_by));
        let limit = self.limit.as_ref().map(|limit| (" ", limit));

        fmt!(&mut f, self.with body order_by limit locks);
    }
}

impl ToSql for &stmt::ExprSet {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::ExprSet::Select(expr) => expr.to_sql(f),
            stmt::ExprSet::Values(expr) => expr.to_sql(f),
            stmt::ExprSet::Update(expr) => expr.to_sql(f),
            stmt::ExprSet::Delete(expr) => expr.to_sql(f),
            _ => todo!("self={self:?}"),
        }
    }
}

impl ToSql for &stmt::OrderBy {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let order_by = Comma(&self.exprs);

        fmt!(f, "ORDER BY " order_by);
    }
}

impl ToSql for &stmt::OrderByExpr {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        if let Some(order) = &self.order {
            fmt!(f, self.expr " " order);
        } else {
            fmt!(f, self.expr);
        }
    }
}

impl ToSql for &stmt::Returning {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::Returning::Star => fmt!(f, "*"),
            stmt::Returning::Project(stmt::Expr::Record(expr_record)) => {
                // Alias every projected field positionally (`AS column1`, ...).
                // A nested SELECT/RETURNING referenced from an outer query (e.g.
                // a data-modifying CTE joined for its returned rows) is read by
                // that alias — `ColumnAlias` — so a bare column reference must
                // carry it too, not just computed expressions. Drivers read
                // top-level results positionally, so the alias is harmless there.
                let fields = expr_record
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(i, expr)| (expr, Some(" AS "), Some(ColumnAlias(i))));

                fmt!(f, Comma(fields));
            }
            stmt::Returning::Project(stmt::Expr::Value(stmt::Value::Record(value_record))) => {
                fmt!(f, Comma(&value_record.fields));
            }
            _ => todo!("returning={self:#?}"),
        }
    }
}

impl ToSql for &stmt::Select {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let source_table = self.source.as_table_unwrap();
        let select = if self.distinct {
            "SELECT DISTINCT "
        } else {
            "SELECT "
        };

        if source_table.from.is_empty() {
            fmt!(f, select self.returning)
        } else {
            fmt!(f, select self.returning " FROM " self.source self.filter self.group_by);
        }
    }
}

impl ToSql for &stmt::GroupBy {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        // Implicit grouping has no `GROUP BY` clause: an aggregate in the
        // select list groups all rows on every dialect.
        if !self.is_implicit() {
            fmt!(f, " GROUP BY " Comma(&self.exprs));
        }
    }
}

impl ToSql for &stmt::Lock {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::Lock::Update => fmt!(f, "FOR UPDATE"),
            stmt::Lock::Share => fmt!(f, "FOR SHARE"),
        }
    }
}

impl ToSql for &stmt::Source {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::Source::Table(source_table) => {
                source_table.to_sql(f);
            }
            _ => todo!("self={self:?}"),
        }
    }
}

impl ToSql for &toasty_core::stmt::Statement {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        use toasty_core::stmt::Statement::*;

        f.depth += 1;

        match self {
            Delete(stmt) => stmt.to_sql(f),
            Insert(stmt) => stmt.to_sql(f),
            Query(stmt) => stmt.to_sql(f),
            Update(stmt) => stmt.to_sql(f),
        }

        f.depth -= 1;
    }
}

impl ToSql for &stmt::Statement {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::Statement::AddColumn(stmt) => stmt.to_sql(f),
            stmt::Statement::AlterColumn(stmt) => stmt.to_sql(f),
            stmt::Statement::AlterTable(stmt) => stmt.to_sql(f),
            stmt::Statement::AlterType(stmt) => stmt.to_sql(f),
            stmt::Statement::CopyTable(stmt) => stmt.to_sql(f),
            stmt::Statement::CreateIndex(stmt) => stmt.to_sql(f),
            stmt::Statement::CreateTable(stmt) => stmt.to_sql(f),
            stmt::Statement::CreateType(stmt) => stmt.to_sql(f),
            stmt::Statement::DropColumn(stmt) => stmt.to_sql(f),
            stmt::Statement::DropIndex(stmt) => stmt.to_sql(f),
            stmt::Statement::DropTable(stmt) => stmt.to_sql(f),
            stmt::Statement::Pragma(stmt) => stmt.to_sql(f),
            stmt::Statement::RenameType(stmt) => stmt.to_sql(f),
            stmt::Statement::SetColumnComment(stmt) => stmt.to_sql(f),
            stmt::Statement::SetTableComment(stmt) => stmt.to_sql(f),
            stmt::Statement::Delete(stmt) => stmt.to_sql(f),
            stmt::Statement::Insert(stmt) => stmt.to_sql(f),
            stmt::Statement::Query(stmt) => stmt.to_sql(f),
            stmt::Statement::Update(stmt) => stmt.to_sql(f),
        }
    }
}

impl ToSql for &stmt::SourceTable {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        // Iterate over each TableWithJoins in the from clause
        for (i, table_with_joins) in self.from.iter().enumerate() {
            if i > 0 {
                fmt!(f, ", ");
            }

            // Serialize the main table relation
            match &table_with_joins.relation {
                stmt::TableFactor::Table(table_id) => {
                    let table_ref = &self.tables[table_id.0];
                    let alias = TableAlias {
                        depth: f.depth,
                        table: *table_id,
                    };

                    fmt!(f, table_ref " AS " alias);
                }
            }

            // Serialize the joins
            for join in &table_with_joins.joins {
                let (kw, expr) = match &join.constraint {
                    stmt::JoinOp::Inner(expr) => (" INNER JOIN ", expr),
                    stmt::JoinOp::Left(expr) => (" LEFT JOIN ", expr),
                };
                let join_table_ref = &self.tables[join.table.0];
                let alias = TableAlias {
                    depth: f.depth,
                    table: join.table,
                };
                fmt!(f, kw join_table_ref " AS " alias " ON " expr);
            }
        }
    }
}

impl ToSql for &stmt::TableRef {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::TableRef::Table(table_id) => {
                let table_name = f.serializer.table_name(*table_id);
                fmt!(f, table_name);
            }
            stmt::TableRef::Derived(table_derived) => fmt!(f, table_derived),
            stmt::TableRef::RowsFrom(funcs) => {
                fmt!(f, "ROWS FROM (" Comma(funcs.iter()) ")")
            }
            stmt::TableRef::Cte { nesting, index } => {
                assert!(f.depth >= *nesting, "nesting={nesting} depth={}", f.depth);

                let depth = f.depth - nesting;
                fmt!(f, "cte_" depth "_" index);
            }
            stmt::TableRef::Arg(..) => panic!("unexpected TableRef argument; table_ref={self:#?}"),
        }
    }
}

impl ToSql for &stmt::TableDerived {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        debug_assert!(f.alias);

        f.depth += 1;
        fmt!(f, "(" self.subquery ")");
        f.depth -= 1;
    }
}

struct TableAlias {
    depth: usize,
    table: SourceTableId,
}

impl ToSql for &TableAlias {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        fmt!(f, "tbl_" self.depth "_" self.table.0);
    }
}

impl ToSql for &stmt::Update {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let table = f.serializer.schema.table(self.target.as_table_unwrap());
        let assignments = AssignmentList::update(table, &self.assignments);

        // Create a new expression scope to serialize the statement
        let mut f = f.scope(self);
        f.alias = false;

        let returning = self
            .returning
            .as_ref()
            .map(|returning| (" RETURNING ", returning));

        if returning.is_some() && f.serializer.is_mysql() {
            panic!(
                "MySQL does not support the RETURNING clause with UPDATE statements; returning={returning:#?}"
            );
        }

        // Conditions never reach the serializer: the planner rewrites a
        // conditional UPDATE into a CTE or read-modify-write plan (see
        // `plan_conditional_sql_query_as_*`), stripping the condition and
        // folding its check into a filter predicate.
        debug_assert!(
            self.condition.is_none(),
            "SQL UPDATE condition should have been lowered by the planner; condition={:#?}",
            self.condition
        );

        fmt!(&mut f, "UPDATE " self.target " SET " assignments self.filter returning);
    }
}

struct AssignmentList<'a> {
    table: &'a db::Table,
    assignments: &'a stmt::Assignments,
    qualify_existing: bool,
}

impl<'a> AssignmentList<'a> {
    fn update(table: &'a db::Table, assignments: &'a stmt::Assignments) -> Self {
        Self {
            table,
            assignments,
            qualify_existing: false,
        }
    }

    fn upsert(table: &'a db::Table, assignments: &'a stmt::Assignments) -> Self {
        Self {
            table,
            assignments,
            qualify_existing: true,
        }
    }
}

#[derive(Clone, Copy)]
struct AssignmentColumn(db::ColumnId);

impl ToSql for AssignmentColumn {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        if matches!(f.serializer.dialect, Dialect::Postgresql)
            && f.assignment_table == Some(self.0.table)
        {
            fmt!(f, f.serializer.table_name(self.0.table) "." f.serializer.column_name(self.0))
        } else {
            fmt!(f, f.serializer.column_name(self.0))
        }
    }
}

impl ToSql for AssignmentList<'_> {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        let previous_assignment_table = f.assignment_table;
        f.assignment_table = self.qualify_existing.then_some(self.table.id);
        let assignments: Vec<_> = self.assignments.iter().collect();

        for (i, (projection, assignment)) in assignments.iter().enumerate() {
            if i > 0 {
                f.dst.push_str(", ");
            }

            let column = self.table.resolve(projection);
            let column_name = Ident(&column.name);
            let existing_column = AssignmentColumn(column.id);

            // Serialize column name and equals sign
            column_name.to_sql(f);
            f.dst.push_str(" = ");

            match assignment {
                stmt::Assignment::Set(expr) => expr.to_sql(f),
                stmt::Assignment::Append(expr) => {
                    serialize_append(f, existing_column, expr);
                }
                stmt::Assignment::Remove(expr) => {
                    serialize_remove(f, existing_column, expr);
                }
                stmt::Assignment::Pop => {
                    serialize_pop(f, existing_column);
                }
                stmt::Assignment::RemoveAt(expr) => {
                    serialize_remove_at(f, existing_column, expr);
                }
                stmt::Assignment::Add(expr) => {
                    fmt!(f, existing_column " + " expr);
                }
                stmt::Assignment::Subtract(expr) => {
                    fmt!(f, existing_column " - " expr);
                }
                _ => todo!(
                    "only SET / APPEND / REMOVE / POP / REMOVE_AT / ADD / SUBTRACT supported in SQL serialization; got {assignment:#?}"
                ),
            }
        }

        f.assignment_table = previous_assignment_table;
    }
}

/// Emit a backend-specific append expression for an `Assignment::Append`.
///
/// The right-hand side is a list expression (PG `text[]` bind for native
/// arrays, JSON string bind for MySQL `JSON` and SQLite JSON1). The
/// serializer renders the dialect's native append operator:
///
/// - PostgreSQL: `col || $1` — `text[] || text[]` concatenates arrays.
///   During an upsert, `col` is table-qualified to distinguish the stored
///   value from `excluded.col`.
/// - MySQL: `JSON_MERGE_PRESERVE(col, $1)` — preserves duplicates and
///   appends every element of the right-hand array to the left-hand one.
/// - SQLite: a scalar expression removes the closing bracket from the stored
///   array and the opening bracket from the appended array, then joins them
///   with a comma when both contain elements. `json()` validates and
///   canonicalizes the result. This form also works in SQLite-compatible
///   engines that reject subqueries inside an upsert assignment.
fn serialize_append(f: &mut super::Formatter<'_>, column: AssignmentColumn, expr: &stmt::Expr) {
    match f.serializer.dialect {
        Dialect::Postgresql => fmt!(f, column " || " expr),
        Dialect::Mysql | Dialect::MariaDb => {
            fmt!(f, "JSON_MERGE_PRESERVE(" column ", " expr ")")
        }
        Dialect::Sqlite => fmt!(
            f,
            "json(substr(" column ", 1, length(" column ") - 1) || \
             CASE WHEN json_array_length(" column ") > 0 \
             AND json_array_length(" expr ") > 0 THEN ',' ELSE '' END || \
             substr(" expr ", 2))"
        ),
    }
}

/// Emit `stmt::remove(value)` against a `Vec<scalar>` column.
///
/// - PostgreSQL: `array_remove(col, $value)` — removes every element equal
///   to `$value` from a `T[]` column. Atomic.
/// - MySQL / SQLite: not yet supported — `vec_remove` is gated off and the
///   lowering rejects these backends before reaching here.
fn serialize_remove(f: &mut super::Formatter<'_>, column: AssignmentColumn, expr: &stmt::Expr) {
    match f.serializer.dialect {
        Dialect::Postgresql => fmt!(f, "array_remove(" column ", " expr ")"),
        Dialect::Mysql | Dialect::MariaDb | Dialect::Sqlite => panic!(
            "stmt::remove on a Vec<scalar> field is not yet implemented for this SQL dialect; \
             the lowering should have rejected this before reaching the serializer",
        ),
    }
}

/// Emit `stmt::pop()` against a `Vec<scalar>` column.
///
/// - PostgreSQL: `col[1:cardinality(col) - 1]` — slices off the last
///   element via 1-based PG array slicing. Atomic.
/// - MySQL / SQLite: not yet supported — `vec_pop` is gated off and the
///   lowering rejects these backends before reaching here.
fn serialize_pop(f: &mut super::Formatter<'_>, column: AssignmentColumn) {
    match f.serializer.dialect {
        Dialect::Postgresql => fmt!(f, column "[1:cardinality(" column ") - 1]"),
        Dialect::Mysql | Dialect::MariaDb | Dialect::Sqlite => panic!(
            "stmt::pop on a Vec<scalar> field is not yet implemented for this SQL dialect; \
             the lowering should have rejected this before reaching the serializer",
        ),
    }
}

/// Emit `stmt::remove_at(idx)` against a `Vec<scalar>` column.
///
/// `idx` is a 0-based `usize`. PostgreSQL arrays are 1-based, so the
/// element at user-facing index `i` lives at PG position `i + 1`. The
/// expression `col[1:i] || col[i + 2:cardinality(col)]` keeps the prefix
/// up to (1-based) position `i` and the suffix from position `i + 2`,
/// dropping the element at position `i + 1` (user index `i`).
///
/// Out-of-bounds indices are a no-op: when `i >= cardinality(col)`, the
/// first slice yields the entire array and the second yields the empty
/// slice, so the concatenation reproduces the input.
///
/// - MySQL / SQLite: not yet supported — `vec_remove_at` is gated off
///   and the lowering rejects these backends before reaching here.
fn serialize_remove_at(f: &mut super::Formatter<'_>, column: AssignmentColumn, expr: &stmt::Expr) {
    match f.serializer.dialect {
        Dialect::Postgresql => fmt!(
            f,
            column "[1:" expr "] || " column "[" expr " + 2:cardinality(" column ")]"
        ),
        Dialect::Mysql | Dialect::MariaDb | Dialect::Sqlite => panic!(
            "stmt::remove_at on a Vec<scalar> field is not yet implemented for this SQL dialect; \
             the lowering should have rejected this before reaching the serializer",
        ),
    }
}

impl ToSql for &stmt::UpdateTarget {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        match self {
            stmt::UpdateTarget::Table(table_id) => {
                let table_name = f.serializer.table_name(*table_id);
                let alias = TableAlias {
                    depth: f.depth,
                    table: SourceTableId(0),
                };

                fmt!(f, table_name " AS " alias);
            }
            _ => todo!(),
        }
    }
}

impl ToSql for &stmt::Values {
    fn to_sql(self, f: &mut super::Formatter<'_>) {
        // MySQL requires the `ROW(...)` keyword for table value constructors
        // when used in subqueries, but NOT in INSERT statements. MariaDB has
        // no `VALUES ROW(...)` at all and takes the plain form below.
        //
        // Rows are `Expr::Record`s, which serialize with their own `(...)`.
        // Inside `ROW(...)` we need the fields comma-separated *without*
        // those parens — otherwise MySQL parses `ROW((1, 'a'))` as a single
        // row-expression operand and rejects it with "Operand should contain
        // 1 column(s)".
        if matches!(f.serializer.dialect, Dialect::Mysql) && !f.in_insert {
            // `Expr::Record` serializes with its own `(...)`; render its
            // fields directly inside `ROW(...)` so we don't end up with
            // `ROW((a, b))` (which MySQL parses as a single row-typed
            // operand and rejects). Other expression shapes are wrapped
            // as-is — a single-scalar row `ROW(x)` is well-formed.
            for (i, row) in self.rows.iter().enumerate() {
                if i == 0 {
                    fmt!(f, "VALUES ");
                } else {
                    fmt!(f, ", ");
                }
                match row {
                    stmt::Expr::Record(record) => {
                        fmt!(f, "ROW(" Comma(record.fields.iter()) ")")
                    }
                    _ => fmt!(f, "ROW(" row ")"),
                }
            }
        } else if matches!(f.serializer.dialect, Dialect::MariaDb) && !f.in_insert {
            // MariaDB's table value constructor cannot type a bare `?`: the
            // column binds to the empty string, so the join silently matches
            // nothing. A UNION ALL of SELECTs binds and names its own columns.
            let rows = self.rows.iter().enumerate().map(|(i, row)| {
                let fields = match row {
                    stmt::Expr::Record(record) => &record.fields[..],
                    other => std::slice::from_ref(other),
                };
                // Only the first SELECT names the columns.
                let fields = fields.iter().enumerate().map(move |(column, field)| {
                    (field, (i == 0).then_some((" AS ", ColumnAlias(column))))
                });
                ("SELECT ", Comma(fields))
            });
            fmt!(f, Delimited(rows, " UNION ALL "));
        } else {
            let rows = Comma(self.rows.iter());
            fmt!(f, "VALUES " rows)
        }
    }
}
