mod builder;
mod connect;
mod connection;
mod connection_task;
mod executor;
mod pool;
mod retry;
mod tx;

pub use builder::Builder;
pub use connect::Connect;
pub use connection::Connection;
pub use executor::Executor;
pub use pool::{Pool, PoolStatus};
pub use retry::RetryPolicy;
pub use toasty_core::driver::{Capability, ConnectContext, Dialect, Driver, SqlPlaceholder};
pub use tx::{Transaction, TransactionBuilder};

/// Response from executing a statement, including pagination metadata.
pub use toasty_core::driver::ExecResponse;

pub(crate) use connection_task::ConnectionOperation;
pub(crate) use tx::ConnRef;

use crate::{Result, engine::Engine};

use async_trait::async_trait;
use toasty_core::{Schema, driver::operation::RawSql, stmt};

use std::sync::Arc;

/// Shared state between all `Db` clones.
pub(crate) struct Shared {
    pub(crate) engine: Engine,
    pub(crate) pool: Pool,
    pub(crate) occ_retry: Option<RetryPolicy>,
}

/// A database handle backed by a connection pool.
///
/// Each operation acquires a connection from the pool, executes, and returns
/// the connection. Use [`Db::connection`] to obtain a dedicated
/// [`Connection`] when you need multiple statements to share the same
/// physical connection (e.g. temporary tables or session-level state).
///
/// Cloning a `Db` is cheap — it shares the underlying pool.
pub struct Db {
    shared: Arc<Shared>,
}

impl Clone for Db {
    fn clone(&self) -> Self {
        Db {
            shared: self.shared.clone(),
        }
    }
}

impl Db {
    /// Create a new [`Builder`] for configuring and opening a database.
    ///
    /// # Examples
    ///
    /// ```
    /// # tokio::runtime::Runtime::new().unwrap().block_on(async {
    /// # #[derive(Debug, toasty::Model)]
    /// # struct User {
    /// #     #[key]
    /// #     id: i64,
    /// #     name: String,
    /// # }
    /// let driver = toasty_driver_sqlite::Sqlite::in_memory();
    /// let db = toasty::Db::builder()
    ///     .models(toasty::models!(User))
    ///     .build(driver)
    ///     .await
    ///     .unwrap();
    /// # });
    /// ```
    pub fn builder() -> Builder {
        Builder::default()
    }

    /// Acquire a dedicated connection from the pool.
    ///
    /// The returned [`Connection`] implements [`Executor`] and pins all
    /// operations to the same physical connection. This is useful when
    /// multiple statements must share connection-level state such as
    /// temporary tables or session variables.
    ///
    /// When the `Connection` is dropped it is returned to the pool for reuse.
    pub async fn connection(&self) -> Result<Connection> {
        self.shared.pool.get(self.shared.clone()).await
    }

    pub(crate) async fn exec_stmt(
        &self,
        stmt: stmt::Statement,
        in_transaction: bool,
    ) -> Result<ExecResponse> {
        let Some(policy) = self.shared.occ_retry.as_ref().filter(|_| !in_transaction) else {
            let conn = self.connection().await?;
            return conn.exec_stmt_once(stmt, in_transaction).await;
        };
        // Each attempt takes its own connection, so none is held during the
        // backoff.
        let mut retries = 0;
        loop {
            let result = self
                .connection()
                .await?
                .exec_stmt_once(stmt.clone(), false)
                .await;
            match result {
                Err(err) => tokio::time::sleep(policy.next_retry(&mut retries, err)?).await,
                result => return result,
            }
        }
    }

    /// Creates tables and indices defined in the schema on the database.
    pub async fn push_schema(&self) -> Result<()> {
        let conn = self.connection().await?;
        conn.push_schema().await
    }

    /// Drops the entire database and recreates an empty one without applying migrations.
    pub async fn reset_db(&self) -> Result<()> {
        self.shared.pool.driver().reset_db().await
    }

    /// Returns a reference to the underlying database driver.
    pub fn driver(&self) -> &dyn Driver {
        self.shared.pool.driver()
    }

    /// Returns the compiled schema used by this database handle.
    pub fn schema(&self) -> &Arc<Schema> {
        &self.shared.engine.schema
    }

    /// Returns the capability flags reported by the driver.
    ///
    /// The query engine uses these to decide which operation types to generate
    /// (e.g., SQL vs. key-value).
    pub fn capability(&self) -> &Capability {
        self.shared.engine.capability()
    }

    /// Begin a transaction, acquiring a connection from the pool.
    ///
    /// Takes `&mut self` so the `Db` handle is exclusively borrowed while the
    /// transaction is open. This prevents accidentally running a statement
    /// against the pool — which would execute on a separate connection and
    /// bypass the transaction — when you meant to run it against `&mut tx`.
    ///
    /// If you need a second handle while the transaction is open, clone the
    /// `Db` before calling this method. Clones share the same pool.
    pub async fn transaction(&mut self) -> Result<Transaction<'_>> {
        <Self as Executor>::transaction(self).await
    }

    /// Returns a [`TransactionBuilder`] that will acquire a connection from
    /// the pool when [`begin`](TransactionBuilder::begin) is called.
    ///
    /// Like [`transaction`](Self::transaction), this takes `&mut self` so the
    /// `Db` handle stays locked for the lifetime of the transaction. Clone
    /// the `Db` beforehand if you need a separate handle.
    pub fn transaction_builder(&mut self) -> TransactionBuilder<'_> {
        TransactionBuilder::new(tx::TxSource::Db(self))
    }

    /// Runs `f` in a transaction and commits it, re-running the whole
    /// transaction when it fails with an optimistic-concurrency conflict.
    ///
    /// When `f` or the commit fails with
    /// [`Error::is_serialization_failure`](crate::Error::is_serialization_failure),
    /// the transaction is rolled back and `f` runs again in a new one, up to
    /// the [`RetryPolicy`] set with [`Builder::occ_retry`] (or
    /// [`RetryPolicy::default`] when none is set). Any other error rolls back
    /// and is returned without a retry. `f` may run more than once, so it
    /// should have no side effects outside the transaction, such as writes
    /// through another `Db`.
    ///
    /// `f` returns [`Result<T>`](crate::Result), like the code run inside
    /// [`transaction`](Self::transaction). Where the returned future must be
    /// `Send` (for example in `tokio::spawn` or an axum handler), `f` must be
    /// an `async move` closure that owns what it captures.
    pub async fn transaction_with_retry<T, F>(&mut self, mut f: F) -> Result<T>
    where
        F: AsyncFnMut(&mut Transaction<'_>) -> Result<T>,
    {
        // Each attempt takes its own connection, so none is held during the
        // backoff.
        let policy = self.shared.occ_retry.clone().unwrap_or_default();
        let mut retries = 0;
        loop {
            let result = self.connection().await?.transaction_once(&mut f).await;
            match result {
                Err(err) => tokio::time::sleep(policy.next_retry(&mut retries, err)?).await,
                result => return result,
            }
        }
    }

    /// Returns a reference to the connection pool backing this handle.
    #[doc(hidden)]
    pub fn pool(&self) -> &Pool {
        &self.shared.pool
    }
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db")
            .field("engine", &self.shared.engine)
            .finish()
    }
}

#[async_trait]
impl Executor for Db {
    async fn transaction(&mut self) -> Result<Transaction<'_>> {
        let conn = self.connection().await?;
        Transaction::begin(ConnRef::owned(conn)).await
    }

    async fn exec_untyped(&mut self, stmt: stmt::Statement) -> Result<ExecResponse> {
        self.exec_stmt(stmt, false).await
    }

    async fn exec_raw_sql(&mut self, raw: RawSql) -> Result<ExecResponse> {
        let conn = self.connection().await?;
        conn.exec_raw_sql(raw).await
    }

    fn capability(&mut self) -> &Capability {
        Db::capability(self)
    }

    fn schema(&mut self) -> &Arc<Schema> {
        Db::schema(self)
    }
}
