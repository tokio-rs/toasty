#![warn(missing_docs)]

//! Toasty driver for [Amazon DynamoDB](https://aws.amazon.com/dynamodb/) using
//! the [`aws-sdk-dynamodb`](https://docs.rs/aws-sdk-dynamodb) SDK.
//!
//! # Examples
//!
//! ```no_run
//! # async fn example() -> toasty_core::Result<()> {
//! use toasty_driver_dynamodb::DynamoDb;
//!
//! let driver = DynamoDb::from_env("dynamodb://localhost".to_string()).await?;
//! # Ok(())
//! # }
//! ```

mod op;
mod r#type;
mod value;

pub(crate) use r#type::TypeExt;
pub(crate) use value::Value;

use async_trait::async_trait;
use toasty_core::{
    Error, Result, Schema,
    driver::{
        Capability, ConnectContext, Driver, ExecResponse, QueryLogConfig, log::QueryLog,
        operation::Operation,
    },
    schema::db::{self, Column, ColumnId, Table},
    stmt::{self, ExprContext},
};

use aws_sdk_dynamodb::{
    Client,
    error::SdkError,
    operation::transact_write_items::TransactWriteItemsError,
    operation::update_item::UpdateItemError,
    types::{
        AttributeDefinition, AttributeValue, BillingMode, Delete, GlobalSecondaryIndex,
        KeySchemaElement, KeyType, KeysAndAttributes, Projection, ProjectionType, Put, PutRequest,
        ReturnValuesOnConditionCheckFailure, TransactWriteItem, Update, WriteRequest,
    },
};
use std::{borrow::Cow, collections::HashMap, sync::Arc};

/// A DynamoDB [`Driver`] backed by the AWS SDK.
///
/// Create one with [`DynamoDb::from_env`] to load AWS credentials and region
/// from the environment, or [`DynamoDb::new`] / [`DynamoDb::with_sdk_config`]
/// for manual setup.
#[derive(Debug, Clone)]
pub struct DynamoDb {
    url: String,
    client: Client,
}

impl DynamoDb {
    /// Create driver with pre-built client (backward compatible, synchronous)
    pub fn new(url: String, client: Client) -> Self {
        Self { url, client }
    }

    /// Create driver loading AWS config from environment (async factory)
    /// Reads: AWS_REGION, AWS_ENDPOINT_URL_DYNAMODB, AWS credentials, etc.
    pub async fn from_env(url: String) -> Result<Self> {
        use aws_config::BehaviorVersion;

        // The URL does not name the endpoint — that comes from the ambient AWS
        // config — but validate it anyway, so a typo fails here instead of
        // silently connecting to whatever the environment points at.
        let parsed = toasty_core::driver::ConnectionUrl::parse(&url)?;
        parsed.validate_authority()?;

        if !parsed.has_scheme("dynamodb") {
            return Err(toasty_core::Error::invalid_connection_url(format!(
                "connection URL does not have a `dynamodb` scheme; url={}",
                parsed.redact_password()
            )));
        }

        let sdk_config = aws_config::defaults(BehaviorVersion::latest()).load().await;
        let client = Client::new(&sdk_config);
        Ok(Self::new(url, client))
    }

    /// Create driver with custom SdkConfig (synchronous)
    pub fn with_sdk_config(url: String, sdk_config: &aws_config::SdkConfig) -> Self {
        let client = Client::new(sdk_config);
        Self::new(url, client)
    }
}

#[async_trait]
impl Driver for DynamoDb {
    fn url(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.url)
    }

    fn capability(&self) -> &'static Capability {
        &Capability::DYNAMODB
    }

    async fn connect(
        &self,
        cx: &ConnectContext,
    ) -> toasty_core::Result<Box<dyn toasty_core::driver::Connection>> {
        // Clone the shared client - cheap operation (Client uses Arc internally)
        let mut connection = Connection::new(self.client.clone());
        connection.query_log = cx.query_log;
        Ok(Box::new(connection))
    }

    async fn reset_db(&self) -> toasty_core::Result<()> {
        // Use shared client directly
        let mut exclusive_start_table_name = None;
        loop {
            let mut req = self.client.list_tables();
            if let Some(start) = &exclusive_start_table_name {
                req = req.exclusive_start_table_name(start);
            }

            let resp = req
                .send()
                .await
                .map_err(toasty_core::Error::driver_operation_failed)?;

            if let Some(table_names) = &resp.table_names {
                for table_name in table_names {
                    self.client
                        .delete_table()
                        .table_name(table_name)
                        .send()
                        .await
                        .map_err(toasty_core::Error::driver_operation_failed)?;
                }
            }

            exclusive_start_table_name = resp.last_evaluated_table_name;
            if exclusive_start_table_name.is_none() {
                break;
            }
        }

        Ok(())
    }
}

/// An open connection to DynamoDB.
#[derive(Debug)]
pub struct Connection {
    /// Handle to the AWS SDK client
    client: Client,
    query_log: QueryLogConfig,
}

impl Connection {
    /// Wrap an existing [`aws_sdk_dynamodb::Client`] as a Toasty connection.
    pub fn new(client: Client) -> Self {
        Self {
            client,
            query_log: QueryLogConfig::default(),
        }
    }
}

/// Resolves the table an operation targets, for the per-query event.
fn op_table_name<'a>(schema: &'a Schema, op: &Operation) -> Option<&'a str> {
    let table_id = match op {
        Operation::GetByKey(op) => op.table,
        Operation::QueryPk(op) => op.table,
        Operation::DeleteByKey(op) => op.table,
        Operation::UpdateByKey(op) => op.table,
        Operation::Upsert(op) => op.stmt.target.as_table_unwrap().table,
        Operation::FindPkByIndex(op) => op.table,
        Operation::Scan(op) => op.table,
        _ => return None,
    };
    Some(&schema.db.table(table_id).name)
}

#[async_trait]
impl toasty_core::driver::Connection for Connection {
    async fn exec(&mut self, schema: &Arc<Schema>, op: Operation) -> Result<ExecResponse> {
        let log = QueryLog::operation(
            &self.query_log,
            "dynamodb",
            op.name(),
            op_table_name(schema, &op),
        );
        let result = self.exec2(schema, op).await;
        log.finish(&result);
        result
    }

    async fn push_schema(&mut self, schema: &Schema) -> Result<()> {
        for table in &schema.db.tables {
            tracing::debug!(table = %table.name, "creating table");
            self.create_table(&schema.db, table, true).await?;
        }
        Ok(())
    }

    async fn applied_migrations(
        &mut self,
    ) -> Result<Vec<toasty_core::schema::db::AppliedMigration>> {
        Err(Error::unsupported_feature(
            "migrations are not supported by the DynamoDB driver",
        ))
    }

    async fn apply_migration(
        &mut self,
        _id: u64,
        _name: &str,
        _migration: &toasty_core::schema::db::Migration,
    ) -> Result<()> {
        Err(Error::unsupported_feature(
            "migrations are not supported by the DynamoDB driver",
        ))
    }
}

impl Connection {
    async fn exec2(&mut self, schema: &Arc<Schema>, op: Operation) -> Result<ExecResponse> {
        match op {
            Operation::GetByKey(op) => self.exec_get_by_key(schema, op).await,
            Operation::QueryPk(op) => self.exec_query_pk(schema, op).await,
            Operation::DeleteByKey(op) => self.exec_delete_by_key(&schema.db, op).await,
            Operation::UpdateByKey(op) => self.exec_update_by_key(&schema.db, op).await,
            Operation::Upsert(op) => self.exec_upsert(&schema.db, op).await,
            Operation::FindPkByIndex(op) => self.exec_find_pk_by_index(schema, op).await,
            Operation::Insert(op) => {
                self.exec_insert(&schema.db, op.stmt.into_insert_unwrap())
                    .await
            }
            Operation::QuerySql(op) => todo!("op={:#?}", op.stmt),
            Operation::Scan(op) => self.exec_scan(schema, op).await,
            Operation::RawSql(_) => Err(Error::unsupported_feature(
                "raw SQL is only supported by SQL drivers",
            )),
            Operation::Transaction(_) => Err(Error::unsupported_feature(
                "transactions are not supported by the DynamoDB driver",
            )),
        }
    }
}

fn ddb_key(table: &Table, key: &stmt::Value) -> HashMap<String, AttributeValue> {
    let mut ret = HashMap::new();

    for (index, column) in table.primary_key_columns().enumerate() {
        let value = match key {
            stmt::Value::Record(record) => &record[index],
            value => value,
        };

        ret.insert(column.name.clone(), Value::from(value.clone()).to_ddb());
    }

    ret
}

/// Convert a DynamoDB AttributeValue to stmt::Value (type-inferred).
fn attr_value_to_stmt_value(attr: &AttributeValue) -> stmt::Value {
    use AttributeValue as AV;

    match attr {
        AV::S(s) => stmt::Value::String(s.clone()),
        AV::N(n) => {
            // Try to parse as i64 first (most common), fallback to string
            n.parse::<i64>()
                .map(stmt::Value::I64)
                .unwrap_or_else(|_| stmt::Value::String(n.clone()))
        }
        AV::Bool(b) => stmt::Value::Bool(*b),
        AV::B(bytes) => stmt::Value::Bytes(bytes.clone().into_inner()),
        AV::Null(_) => stmt::Value::Null,
        // For complex types, convert to string representation
        _ => stmt::Value::String(format!("{:?}", attr)),
    }
}

/// Serialize a DynamoDB LastEvaluatedKey (for pagination) into stmt::Value.
/// Format: flat record [name1, value1, name2, value2, ...]
/// Example: { "pk": S("abc"), "sk": N("42") } → Record([String("pk"), String("abc"), String("sk"), I64(42)])
fn serialize_ddb_cursor(last_key: &HashMap<String, AttributeValue>) -> stmt::Value {
    let mut fields = Vec::with_capacity(last_key.len() * 2);

    for (name, attr_value) in last_key {
        fields.push(stmt::Value::String(name.clone()));
        fields.push(attr_value_to_stmt_value(attr_value));
    }

    stmt::Value::Record(stmt::ValueRecord::from_vec(fields))
}

/// Deserialize a stmt::Value cursor into a DynamoDB ExclusiveStartKey.
/// Expects flat record format: [name1, value1, name2, value2, ...]
fn deserialize_ddb_cursor(cursor: &stmt::Value) -> HashMap<String, AttributeValue> {
    let mut ret = HashMap::new();

    if let stmt::Value::Record(fields) = cursor {
        // Process pairs: [name, value, name, value, ...]
        for chunk in fields.chunks(2) {
            if chunk.len() == 2
                && let (stmt::Value::String(name), value) = (&chunk[0], &chunk[1])
            {
                ret.insert(name.clone(), Value::from(value.clone()).to_ddb());
            }
        }
    }

    ret
}

fn ddb_key_schema(
    partition_columns: &[&Column],
    range_columns: &[&Column],
) -> Vec<KeySchemaElement> {
    let mut ks = vec![];

    for col in partition_columns {
        ks.push(
            KeySchemaElement::builder()
                .attribute_name(&col.name)
                .key_type(KeyType::Hash)
                .build()
                .unwrap(),
        );
    }

    for col in range_columns {
        ks.push(
            KeySchemaElement::builder()
                .attribute_name(&col.name)
                .key_type(KeyType::Range)
                .build()
                .unwrap(),
        );
    }

    ks
}

fn item_to_record<'a, 'stmt>(
    item: &HashMap<String, AttributeValue>,
    columns: impl Iterator<Item = &'a Column>,
) -> Result<stmt::ValueRecord> {
    Ok(stmt::ValueRecord::from_vec(
        columns
            .map(|column| {
                if let Some(value) = item.get(&column.name) {
                    Value::from_ddb(&column.ty, value).into_inner()
                } else {
                    stmt::Value::Null
                }
            })
            .collect(),
    ))
}

fn ddb_expression(
    cx: &ExprContext<'_, db::Schema>,
    attrs: &mut ExprAttrs,
    primary: bool,
    expr: &stmt::Expr,
) -> String {
    match expr {
        stmt::Expr::Between(expr_between) => {
            let field = ddb_expression(cx, attrs, primary, &expr_between.expr);
            let low = ddb_expression(cx, attrs, primary, &expr_between.low);
            let high = ddb_expression(cx, attrs, primary, &expr_between.high);
            format!("{field} BETWEEN {low} AND {high}")
        }
        stmt::Expr::BinaryOp(expr_binary_op) => {
            let lhs = ddb_expression(cx, attrs, primary, &expr_binary_op.lhs);
            let rhs = ddb_expression(cx, attrs, primary, &expr_binary_op.rhs);

            match expr_binary_op.op {
                stmt::BinaryOp::Eq => format!("{lhs} = {rhs}"),
                stmt::BinaryOp::Ne if primary => {
                    todo!("!= conditions on primary key not supported")
                }
                stmt::BinaryOp::Ne => format!("{lhs} <> {rhs}"),
                stmt::BinaryOp::Gt => format!("{lhs} > {rhs}"),
                stmt::BinaryOp::Ge => format!("{lhs} >= {rhs}"),
                stmt::BinaryOp::Lt => format!("{lhs} < {rhs}"),
                stmt::BinaryOp::Le => format!("{lhs} <= {rhs}"),
                // DynamoDB condition expressions don't support arithmetic
                // between operands. Arithmetic ops belong in update
                // expressions (handled by `update_by_key.rs`), not in
                // condition/filter expressions.
                stmt::BinaryOp::Add | stmt::BinaryOp::Sub => {
                    todo!(
                        "arithmetic operators in DynamoDB condition expressions are not supported"
                    )
                }
            }
        }
        stmt::Expr::Reference(expr_reference) => {
            let (column, col_alias) = column_alias(cx, attrs, expr_reference);
            // A bare boolean column reference used as a predicate (result of
            // `field = true` simplification) needs an explicit equality check.
            if column.ty.is_bool() {
                let true_val = attrs.ddb_value(aws_sdk_dynamodb::types::AttributeValue::Bool(true));
                format!("{col_alias} = {true_val}")
            } else {
                col_alias
            }
        }
        stmt::Expr::Value(val) => attrs.value(val),
        // A projection into a `#[document]` column (`profile().name()`)
        // arrives lowered as a `FuncJsonExtract` name path. DynamoDB filter
        // expressions address nested Map attributes natively, so it renders
        // as `#col_0.#doc_1.#doc_2`.
        stmt::Expr::Func(stmt::ExprFunc::JsonExtract(func)) => {
            let (path, leaf_ty) = document_path(cx, attrs, func);
            // Like a bare bool column reference, a bool leaf in predicate
            // position needs an explicit equality check.
            if leaf_ty.is_bool() {
                let true_val = attrs.ddb_value(aws_sdk_dynamodb::types::AttributeValue::Bool(true));
                format!("{path} = {true_val}")
            } else {
                path
            }
        }
        stmt::Expr::And(expr_and) => {
            let operands = expr_and
                .operands
                .iter()
                .map(|operand| ddb_expression(cx, attrs, primary, operand))
                .collect::<Vec<_>>();
            operands.join(" AND ")
        }
        stmt::Expr::Or(expr_or) => {
            let operands = expr_or
                .operands
                .iter()
                .map(|operand| ddb_expression(cx, attrs, primary, operand))
                .collect::<Vec<_>>();
            format!("({})", operands.join(" OR "))
        }
        stmt::Expr::InList(in_list) => {
            let expr = ddb_expression(cx, attrs, primary, &in_list.expr);

            // Extract the list items and create individual attribute values
            let items = match &*in_list.list {
                stmt::Expr::Value(stmt::Value::List(vals)) => vals
                    .iter()
                    .map(|val| attrs.value(val))
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => {
                    // If it's not a literal list, treat it as a single expression
                    ddb_expression(cx, attrs, primary, &in_list.list)
                }
            };

            format!("{expr} IN ({items})")
        }
        stmt::Expr::IsNull(expr_is_null) => {
            // `attribute_not_exists` takes a bare attribute path. Resolve a
            // column alias or document path directly rather than through
            // `ddb_expression`, which would expand a bool column/leaf to
            // `#col = :true` — a comparison valid only in predicate position,
            // not as a function argument. (Without this, `.is_none()` on any
            // `Option<bool>` — including an `Option<Embed>` presence column —
            // produces invalid syntax.)
            let inner = match &*expr_is_null.expr {
                stmt::Expr::Reference(expr_reference) => column_alias(cx, attrs, expr_reference).1,
                stmt::Expr::Func(stmt::ExprFunc::JsonExtract(func)) => {
                    document_path(cx, attrs, func).0
                }
                other => ddb_expression(cx, attrs, primary, other),
            };
            if expr_is_null.negated {
                format!("attribute_exists({inner})")
            } else {
                format!("attribute_not_exists({inner})")
            }
        }
        stmt::Expr::Not(expr_not) => {
            let inner = ddb_expression(cx, attrs, primary, &expr_not.expr);
            format!("(NOT {inner})")
        }
        stmt::Expr::StartsWith(expr_starts_with) => {
            let expr = ddb_expression(cx, attrs, primary, &expr_starts_with.expr);
            let prefix = ddb_expression(cx, attrs, primary, &expr_starts_with.prefix);
            format!("begins_with({expr}, {prefix})")
        }
        stmt::Expr::Like(_) => {
            panic!(
                "LIKE is not supported by the DynamoDB driver; use starts_with for prefix matching"
            )
        }
        stmt::Expr::AnyOp(any) if matches!(any.op, stmt::BinaryOp::Eq) => {
            // `Path::contains(value)` lowers to `value = ANY(col)`. On
            // DynamoDB that's `contains(path, value)` — the standard List
            // membership filter.
            let value = ddb_expression(cx, attrs, primary, &any.lhs);
            let path = ddb_expression(cx, attrs, primary, &any.rhs);
            format!("contains({path}, {value})")
        }
        stmt::Expr::Length(expr) => {
            let inner = ddb_expression(cx, attrs, primary, &expr.expr);
            format!("size({inner})")
        }
        stmt::Expr::Cast(expr_cast) if expr_cast.ty == stmt::Type::Bool => {
            // Bool key/index fields bridge through I8 (db::Type::Integer(1) via
            // bridge_type). The lowering wraps the I8 column ref in
            // Cast(col_ref, Bool) when the field appears as a bare predicate
            // (result of `field = true` simplification). In predicate position
            // this means "is true"; the `field = false` case arrives as
            // Not(Cast(col_ref, Bool)) and is handled by the Not arm above.
            let col_alias = ddb_expression(cx, attrs, primary, &expr_cast.expr);
            let true_val =
                attrs.ddb_value(aws_sdk_dynamodb::types::AttributeValue::N("1".to_string()));
            format!("{col_alias} = {true_val}")
        }
        _ => todo!("FILTER = {:#?}", expr),
    }
}

/// Resolves a column reference to its DynamoDB attribute alias (e.g. `#col_3`),
/// registering the underlying attribute name in `attrs`. Returns the resolved
/// column alongside the alias so callers can inspect its storage type.
fn column_alias<'a>(
    cx: &ExprContext<'a, db::Schema>,
    attrs: &mut ExprAttrs,
    expr_reference: &stmt::ExprReference,
) -> (&'a Column, String) {
    let column = cx.resolve_expr_reference(expr_reference).as_column_unwrap();
    let alias = attrs.column(column).to_string();
    (column, alias)
}

/// Renders a lowered document path ([`stmt::FuncJsonExtract`]) as a DynamoDB
/// attribute path (`#col_0.#doc_1.#doc_2`), registering each path segment as
/// an expression attribute name. The path arrives fully resolved from the
/// engine's document lowering — segment names and leaf type live in the node,
/// so no schema is consulted. Returns the rendered path and the leaf type.
fn document_path<'a>(
    cx: &ExprContext<'a, db::Schema>,
    attrs: &mut ExprAttrs,
    func: &'a stmt::FuncJsonExtract,
) -> (String, &'a stmt::Type) {
    let stmt::Expr::Reference(expr_reference) = func.base.as_ref() else {
        todo!("document path base must be a column reference; func={func:#?}")
    };
    let (_, mut path) = column_alias(cx, attrs, expr_reference);

    for name in &func.path {
        path.push('.');
        path.push_str(attrs.document_segment(name));
    }

    (path, &func.ty)
}

#[derive(Default)]
struct ExprAttrs {
    columns: HashMap<ColumnId, String>,
    /// Placeholder per document path segment, keyed by the segment (field)
    /// name so repeated mentions of the same key share one placeholder.
    document_segments: HashMap<String, String>,
    attr_names: HashMap<String, String>,
    attr_values: HashMap<String, AttributeValue>,
}

impl ExprAttrs {
    fn column(&mut self, column: &Column) -> &str {
        use std::collections::hash_map::Entry;

        match self.columns.entry(column.id) {
            Entry::Vacant(e) => {
                let name = format!("#col_{}", column.id.index);
                self.attr_names.insert(name.clone(), column.name.clone());
                e.insert(name)
            }
            Entry::Occupied(e) => e.into_mut(),
        }
    }

    /// Registers one segment of a document path (a field name inside a Map
    /// attribute) and returns its placeholder.
    fn document_segment(&mut self, name: &str) -> &str {
        use std::collections::hash_map::Entry;

        match self.document_segments.entry(name.to_owned()) {
            Entry::Vacant(e) => {
                let placeholder = format!("#doc_{}", self.attr_names.len());
                self.attr_names.insert(placeholder.clone(), name.to_owned());
                e.insert(placeholder)
            }
            Entry::Occupied(e) => e.into_mut(),
        }
    }

    fn value(&mut self, val: &stmt::Value) -> String {
        self.ddb_value(Value::from(val.clone()).to_ddb())
    }

    fn ddb_value(&mut self, val: AttributeValue) -> String {
        let i = self.attr_values.len();
        let name = format!(":v_{i}");
        self.attr_values.insert(name.clone(), val);
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    #[test]
    fn url_error_masks_the_password() {
        // The scheme is checked before the first await, so one poll returns the error.
        let future = pin!(DynamoDb::from_env(
            "postgresql://admin:FAKETOKEN@localhost/db".to_string()
        ));
        let Poll::Ready(Err(err)) = future.poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("expected an error");
        };
        assert_eq!(
            err.to_string(),
            "invalid connection URL: connection URL does not have a `dynamodb` scheme; \
             url=postgresql://admin:***@localhost/db"
        );
    }
}
