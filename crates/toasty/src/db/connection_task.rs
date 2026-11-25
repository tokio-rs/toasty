//! Per-connection worker task and its message protocol.
//!
//! Each pooled connection is owned by a [`ConnectionTask`] running in a
//! dedicated tokio task; callers interact with it through a
//! [`ConnectionHandle`] by sending [`ConnectionOperation`] messages over
//! an mpsc channel and awaiting a oneshot response. This serializes
//! access to the underlying driver connection — drivers are not
//! required to be `Sync` on `exec` — and gives the connection its own
//! lifecycle independent of the pool object that holds the handle.

use std::sync::Arc;

use toasty_core::driver::operation::{Operation, RawSql, Transaction};
use toasty_core::driver::{Connection, ExecResponse, Rows};
#[cfg(feature = "migration")]
use toasty_core::schema::db::{AppliedMigration, Migration};
use toasty_core::stmt::Value;
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use tracing::Instrument;

use super::pool::SweepWaker;
use crate::engine::Engine;

/// Operations sent to the connection task.
///
/// Each variant carries the caller's `tracing::Span`, captured at send time.
/// The worker task runs on its own tokio task, so span context does not
/// propagate to it implicitly; the task enters the carried span while
/// handling the operation so engine and driver events land inside the
/// caller's span tree.
pub(crate) enum ConnectionOperation {
    /// Execute a statement (compile + run on the connection).
    ExecStatement {
        stmt: Box<toasty_core::stmt::Statement>,
        in_transaction: bool,
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<toasty_core::driver::ExecResponse>>,
    },
    ExecOperation {
        operation: Box<toasty_core::driver::operation::Operation>,
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<toasty_core::driver::ExecResponse>>,
    },
    /// Execute user-authored SQL through the engine's SQL capability guard.
    ExecRawSql {
        raw: Box<RawSql>,
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<toasty_core::driver::ExecResponse>>,
    },
    /// Push schema to the database.
    PushSchema {
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<()>>,
    },
    /// Read migration IDs recorded by the driver.
    #[cfg(feature = "migration")]
    AppliedMigrations {
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<Vec<AppliedMigration>>>,
    },
    /// Apply and record one migration.
    #[cfg(feature = "migration")]
    ApplyMigration {
        id: u64,
        name: String,
        migration: Box<Migration>,
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<()>>,
    },
    /// Active liveness probe issued by the pool's background sweep
    /// (and, eventually, per-acquire pre-ping). Routes through the
    /// connection task so the ping is serialized against any in-flight
    /// `exec` on the same connection.
    Ping {
        span: tracing::Span,
        tx: oneshot::Sender<crate::Result<()>>,
    },
}

/// Handle to a dedicated connection task.
///
/// When dropped, `in_tx` closes the channel, causing the background task to
/// finish processing remaining messages and exit gracefully.
pub(crate) struct ConnectionHandle {
    pub(crate) in_tx: mpsc::UnboundedSender<ConnectionOperation>,
    join_handle: JoinHandle<()>,
}

impl ConnectionHandle {
    /// Spawn a worker task that owns `connection` and serializes
    /// operations against it. `sweep_waker` is woken whenever the task
    /// observes that the connection went bad so the pool's health-check
    /// sweep can escalate immediately rather than waiting for its next
    /// periodic tick.
    pub(crate) fn spawn(
        connection: Box<dyn Connection>,
        engine: Engine,
        sweep_waker: Arc<SweepWaker>,
    ) -> Self {
        let (in_tx, in_rx) = mpsc::unbounded_channel::<ConnectionOperation>();
        let task = ConnectionTask {
            connection,
            engine,
            in_rx,
            sweep_waker,
            discard_connection: false,
            tx_failed: false,
        };
        let join_handle = tokio::spawn(task.run());
        Self { in_tx, join_handle }
    }

    /// Returns true once the worker task has exited. Used by the pool's
    /// `recycle` to detect dead slots.
    pub(crate) fn is_finished(&self) -> bool {
        self.join_handle.is_finished()
    }
}

impl std::fmt::Debug for ConnectionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionHandle")
            .field("channel_closed", &self.in_tx.is_closed())
            .field("task_finished", &self.join_handle.is_finished())
            .finish()
    }
}

/// Owns one database connection and serializes operations against it.
/// Spawned by [`ConnectionHandle::spawn`]; runs until `in_rx` closes
/// (sender side dropped), the connection reports `is_valid() == false`, or
/// the engine sets `discard_connection`.
struct ConnectionTask {
    connection: Box<dyn Connection>,
    engine: Engine,
    in_rx: mpsc::UnboundedReceiver<ConnectionOperation>,
    sweep_waker: Arc<SweepWaker>,
    /// Set by the engine when the connection may still be inside a
    /// transaction it could not end.
    discard_connection: bool,
    /// Set when an operation that would have used a savepoint failed in the
    /// open transaction (see [`Engine::exec_plan`]); its commit must fail.
    tx_failed: bool,
}

impl ConnectionTask {
    async fn run(mut self) {
        while let Some(op) = self.in_rx.recv().await {
            if !self.handle(op).await {
                return;
            }
        }
    }

    /// Dispatch one operation, entering the caller's span for its duration.
    /// Returns `false` if the connection went bad during it and the task
    /// should exit.
    async fn handle(&mut self, op: ConnectionOperation) -> bool {
        match op {
            ConnectionOperation::ExecStatement {
                stmt,
                in_transaction,
                span,
                tx,
            } => {
                let result = self
                    .exec_statement(*stmt, in_transaction)
                    .instrument(span)
                    .await;
                self.respond(tx, result)
            }
            ConnectionOperation::ExecOperation {
                operation,
                span,
                tx,
            } => {
                let result = self.exec_operation(*operation).instrument(span).await;
                self.respond(tx, result)
            }
            ConnectionOperation::ExecRawSql { raw, span, tx } => {
                let result = self
                    .engine
                    .exec_raw_sql(&mut *self.connection, *raw)
                    .instrument(span)
                    .await;
                self.respond(tx, result)
            }
            ConnectionOperation::PushSchema { span, tx } => {
                let result = self
                    .connection
                    .push_schema(&self.engine.schema)
                    .instrument(span)
                    .await;
                self.respond(tx, result)
            }
            #[cfg(feature = "migration")]
            ConnectionOperation::AppliedMigrations { span, tx } => {
                let result = self.connection.applied_migrations().instrument(span).await;
                self.respond(tx, result)
            }
            #[cfg(feature = "migration")]
            ConnectionOperation::ApplyMigration {
                id,
                name,
                migration,
                span,
                tx,
            } => {
                let result = self
                    .connection
                    .apply_migration(id, &name, &migration)
                    .instrument(span)
                    .await;
                self.respond(tx, result)
            }
            ConnectionOperation::Ping { span, tx } => {
                let result = self.connection.ping().instrument(span).await;
                self.respond(tx, result)
            }
        }
    }

    async fn exec_statement(
        &mut self,
        stmt: toasty_core::stmt::Statement,
        in_transaction: bool,
    ) -> crate::Result<toasty_core::driver::ExecResponse> {
        let single = stmt.is_single();
        let mut response = self
            .engine
            .exec(
                &mut *self.connection,
                stmt,
                in_transaction,
                &mut self.discard_connection,
                &mut self.tx_failed,
            )
            .await?;
        response.values.buffer().await?;

        if single {
            let Rows::Value(Value::List(mut items)) = response.values else {
                unreachable!()
            };
            assert!(
                items.len() <= 1,
                "expected at most 1 row for single statement, got {}",
                items.len()
            );
            response.values = Rows::Value(items.pop().unwrap_or(Value::Null));
        }

        Ok(response)
    }

    async fn exec_operation(&mut self, operation: Operation) -> crate::Result<ExecResponse> {
        if let Operation::Transaction(t) = &operation {
            match t {
                // The caller's `Transaction` rolls back when its commit fails.
                Transaction::Commit if self.tx_failed => {
                    return Err(crate::Error::driver_operation_failed(
                        std::io::Error::other(
                            "transaction was aborted by an earlier error and has been rolled back",
                        ),
                    ));
                }
                Transaction::Start { .. } | Transaction::Commit | Transaction::Rollback => {
                    self.tx_failed = false;
                }
                _ => {}
            }
        }
        self.connection.exec(&self.engine.schema, operation).await
    }

    /// Send `result` to the caller, but if the connection reported
    /// invalid during the op (or the engine set `discard_connection`),
    /// close `in_rx` *first* so the mpsc transitions to closed
    /// synchronously. A consumer woken by the response that then
    /// re-enters the pool sees `in_tx.is_closed() == true` in
    /// `Manager::recycle` and the slot is evicted — no race with this
    /// task's exit. Returns whether the task should keep running.
    ///
    /// Also wakes the pool's background sweep so it can escalate to a
    /// full idle-pool ping pass without waiting for the next periodic
    /// tick. A real connection-lost error usually means more than one
    /// connection in the pool is affected (database restart, network
    /// event), and catching the rest eagerly turns a multi-second
    /// recovery window into one round-trip per idle slot.
    fn respond<T>(&mut self, tx: oneshot::Sender<T>, result: T) -> bool {
        if self.connection.is_valid() && !self.discard_connection {
            let _ = tx.send(result);
            true
        } else {
            tracing::debug!("connection invalid or discarded; closing channel and exiting");
            self.in_rx.close();
            self.sweep_waker.wake();
            let _ = tx.send(result);
            false
        }
    }
}
