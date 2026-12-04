use super::{IntoStatement, Statement};
use crate::{Executor, Result, schema::Load};
use std::marker::PhantomData;
use toasty_core::stmt;

/// A typed delete statement.
///
/// `Delete<T>` removes records that match the selection built by the
/// originating [`Query`]. Obtain one by calling [`Query::delete`].
///
/// The type parameter `T` is the **returning type**, not the model being
/// deleted. `Query::delete` produces `Delete<()>`;
/// [`affected_count`](Delete::affected_count) turns it into `Delete<u64>`,
/// which returns the number of deleted records. Deletes never return the
/// removed records themselves.
///
/// # Bounded deletes
///
/// A [`limit`](super::Query::limit) on the originating query bounds the
/// number of records removed: `.limit(n).delete()` removes at most `n`
/// matching records in one statement. Add [`order_by`](super::Query::order_by)
/// to choose which matching records are removed; without it the chosen subset
/// is unspecified. Bounded deletes require driver support and return an
/// [`unsupported_feature`](crate::Error::is_unsupported_feature) error before
/// writing on drivers or query shapes that cannot honor the bound.
///
/// # Execution
///
/// Call [`exec`](Delete::exec) to run the delete, or convert it into a
/// [`Statement`] with [`IntoStatement`] for batch execution.
///
/// ```
/// # tokio::runtime::Runtime::new().unwrap().block_on(async {
/// # #[derive(Debug, toasty::Model)]
/// # struct User {
/// #     #[key]
/// #     id: i64,
/// #     name: String,
/// # }
/// # let driver = toasty_driver_sqlite::Sqlite::in_memory();
/// # let mut db = toasty::Db::builder().models(toasty::models!(User)).build(driver).await.unwrap();
/// # db.push_schema().await.unwrap();
/// use toasty::stmt::{List, Query};
///
/// Query::<List<User>>::all().filter(User::fields().id().eq(1))
///     .delete()
///     .exec(&mut db)
///     .await
///     .unwrap();
/// # });
/// ```
pub struct Delete<T> {
    pub(crate) untyped: stmt::Delete,
    _p: PhantomData<T>,
}

impl<T> Delete<T> {
    /// Wrap a raw untyped [`stmt::Delete`](toasty_core::stmt::Delete).
    ///
    /// # Examples
    ///
    /// ```
    /// # #[derive(Debug, toasty::Model)]
    /// # struct User {
    /// #     #[key]
    /// #     id: i64,
    /// #     name: String,
    /// # }
    /// use toasty::stmt::{Delete, List, Query};
    ///
    /// // Build a delete from a query
    /// let delete: Delete<()> = Query::<List<User>>::all().delete();
    /// ```
    pub const fn from_untyped(untyped: stmt::Delete) -> Self {
        Self {
            untyped,
            _p: PhantomData,
        }
    }
}

impl<T> Delete<T> {
    /// Attach a condition to this delete. The condition is evaluated after the
    /// filter; if it fails, the operation returns an error (unlike a filter
    /// failure, which silently produces count 0).
    pub fn set_condition(mut self, condition: toasty_core::stmt::Condition) -> Self {
        self.untyped.condition = condition;
        self
    }
}

impl Delete<()> {
    /// Return the number of records this delete removes instead of `()`.
    ///
    /// The count is the number of rows the database removed directly from the
    /// target model's table. Rows removed or changed by database triggers or
    /// foreign-key actions are not included. A delete that matches nothing
    /// returns `0`.
    ///
    /// `affected_count()` takes no arguments, so a counted delete composes
    /// with [`toasty::batch`](crate::batch) like any other statement.
    ///
    /// Counted deletes require a driver that reports exact delete counts, and
    /// the delete must not expand into other writes (for example, cascading
    /// deletes of `has_many` children) or carry a condition. Otherwise
    /// execution returns an [`unsupported_feature`](crate::Error::is_unsupported_feature)
    /// error before anything is written.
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
    /// # let driver = toasty_driver_sqlite::Sqlite::in_memory();
    /// # let mut db = toasty::Db::builder().models(toasty::models!(User)).build(driver).await.unwrap();
    /// # db.push_schema().await.unwrap();
    /// let deleted: u64 = User::filter(User::fields().name().eq("Alice"))
    ///     .limit(100)
    ///     .delete()
    ///     .affected_count()
    ///     .exec(&mut db)
    ///     .await
    ///     .unwrap();
    /// assert_eq!(deleted, 0);
    /// # });
    /// ```
    pub fn affected_count(mut self) -> Delete<u64> {
        self.untyped.returning = Some(stmt::Returning::Count);

        Delete {
            untyped: self.untyped,
            _p: PhantomData,
        }
    }
}

impl<T: Load> Delete<T> {
    /// Execute this delete statement against the given executor.
    ///
    /// Returns `Ok(())` on success. Any matching records are removed from the
    /// database.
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
    /// # let driver = toasty_driver_sqlite::Sqlite::in_memory();
    /// # let mut db = toasty::Db::builder().models(toasty::models!(User)).build(driver).await.unwrap();
    /// # db.push_schema().await.unwrap();
    /// User::filter(User::fields().id().eq(1))
    ///     .delete()
    ///     .exec(&mut db)
    ///     .await
    ///     .unwrap();
    /// # });
    /// ```
    pub async fn exec(self, executor: &mut dyn Executor) -> Result<T::Output> {
        executor.exec(self.into()).await
    }
}

impl<T> IntoStatement for Delete<T> {
    type Returning = T;

    fn into_statement(self) -> Statement<T> {
        Statement {
            untyped: self.untyped.into(),
            _p: PhantomData,
        }
    }
}

impl<T> From<Delete<T>> for Statement<T> {
    fn from(value: Delete<T>) -> Self {
        Self {
            untyped: value.untyped.into(),
            _p: PhantomData,
        }
    }
}
