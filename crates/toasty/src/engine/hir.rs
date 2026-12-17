use std::{
    cell::{Cell, OnceCell},
    ops,
};

use index_vec::IndexVec;
use indexmap::{IndexMap, IndexSet};
use toasty_core::stmt;

use crate::engine::{SelectItems, mir};

/// High-level Intermediate Representation of a query.
///
/// [`HirStatement`] is a collection of related statements with tracked
/// dependencies, produced by the lowering phase. It captures the structure of
/// a query after model-to-table transformation but before operation graph
/// construction.
///
/// The HIR tracks which statements depend on results from others, enabling the
/// planner to determine execution order and identify opportunities for batching.
/// The dependency graph may contain cycles when preloading associations (e.g.,
/// users → todos → users), which the planning phase must break when building
/// the final DAG.
#[derive(Debug)]
pub(super) struct HirStatement {
    /// Storage for all statement metadata, indexed by [`StmtId`].
    store: IndexVec<StmtId, StatementInfo>,
}

/// Metadata for a single statement within the HIR.
///
/// Each [`StatementInfo`] represents one database operation that will execute
/// as part of the query. Not every sub-expression in the original query becomes
/// a [`StatementInfo`]; only those that execute as separate database operations
/// (e.g., the root query and any `include()` subqueries).
///
/// It tracks the statement's dependencies on other statements, arguments passed
/// from parent or child statements, and references to the MIR nodes created
/// during planning.
#[derive(Debug)]
pub(super) struct StatementInfo {
    /// The lowered statement to execute.
    ///
    /// Initially `None`, populated during lowering after all transformations
    /// are complete. Contains the table-level statement ready for planning.
    pub(super) stmt: Option<Box<stmt::Statement>>,

    /// Whether cursor pagination resumed this query after an earlier page.
    pub(super) has_pagination_cursor: bool,

    /// Per-parent row cap from `.include(...).limit(n)`, applied by
    /// `NestedMerge`. A `LIMIT` on [`Self::stmt`] would cap the whole batch.
    pub(super) per_parent_limit: Option<usize>,

    /// Per-parent rows to skip from `.include(...).offset(n)`, applied by
    /// `NestedMerge` before [`Self::per_parent_limit`]. An `OFFSET` on
    /// [`Self::stmt`] would skip rows from the whole batch.
    pub(super) per_parent_offset: Option<usize>,

    /// Ordering edges: statements that must execute, to the degree the
    /// [`DepKind`] demands, before this one.
    ///
    /// These are pure ordering constraints — value flow between statements is
    /// carried by [`Self::args`] and [`Self::back_refs`], never by this map.
    /// One entry per target: inserting via [`StatementInfo::add_dep`]
    /// upgrades an [`Effect`](DepKind::Effect) entry to
    /// [`Statement`](DepKind::Statement), which subsumes it. An `IndexMap`
    /// keeps iteration — and therefore planning order — deterministic.
    pub(super) deps: IndexMap<StmtId, DepKind>,

    /// Arguments that flow into this statement from other statements.
    ///
    /// Each [`Arg`] describes data passed from a sub-statement ([`Arg::Sub`]) or
    /// referenced from a parent statement ([`Arg::Ref`]). During planning, these
    /// arguments become edges in the operation graph.
    pub(super) args: Vec<Arg>,

    /// Column references from child statements that point back to this one.
    ///
    /// When a child statement references columns from this statement (via
    /// [`Arg::Ref`]), those columns must be included in this statement's
    /// batch-load query. The key is the child's [`StmtId`], and the value
    /// tracks which columns are referenced. An `IndexMap` keeps the columns
    /// these add to the batch-load query in the order the children were
    /// lowered.
    pub(super) back_refs: IndexMap<StmtId, BackRef>,

    /// MIR node that executes this statement's database query.
    ///
    /// Set during planning when the statement is converted to an operation.
    /// Used to wire up dependencies between operations.
    pub(super) load_data_statement: Cell<Option<mir::NodeId>>,

    /// Items selected by the `exec_statement` operation.
    ///
    /// Populated during planning to track which items are fetched from the
    /// database. Used to resolve column references in child statements.
    pub(super) load_data_select_items: OnceCell<SelectItems>,

    /// MIR node representing this statement's final output.
    ///
    /// May differ from `exec_statement` when post-processing is required
    /// (e.g., filtering, projection, or nested merge). Dependent statements
    /// reference this node to establish execution order.
    pub(super) output: Cell<Option<mir::NodeId>>,

    /// When true, the statement is independent. An independent statement does
    /// not depend on any anestors itself nor do any of its sub-dependencies.
    pub(super) independent: bool,

    /// True once the statement's planning pass has started. Guards against
    /// re-entrant planning when a statement is reached again through a
    /// dependency cycle that is acyclic at the operation level.
    pub(super) planning: Cell<bool>,
}

index_vec::define_index_type! {
    pub(crate) struct StmtId = u32;

    // Same as the default, which calls the deprecated `u32::max_value()`.
    MAX_INDEX = u32::MAX as usize;
}

/// The kind of ordering edge between two statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DepKind {
    /// The target's full result must exist first. During planning the edge
    /// anchors on the target's output node, keeping everything the target's
    /// returning consumed ordered and reachable. Targets are never
    /// ancestors.
    Statement,

    /// The target's database write must have happened first. The target may
    /// be an ancestor still being planned — e.g. a `belongs_to`
    /// returning-load subquery ordered after its enclosing INSERTs. Such an
    /// edge is cyclic at statement granularity (the ancestor's output
    /// transitively consumes this statement's result) but acyclic at the
    /// operation level, so it anchors on the target's data-loading node —
    /// reserved up front so the reference resolves regardless of planning
    /// order.
    Effect,
}

impl StatementInfo {
    /// Creates a new [`StatementInfo`] with the given dependencies.
    ///
    /// All other fields are initialized to empty or `None` and populated
    /// later during lowering and planning.
    pub(super) fn new(deps: IndexMap<StmtId, DepKind>) -> StatementInfo {
        StatementInfo {
            stmt: None,
            has_pagination_cursor: false,
            per_parent_limit: None,
            per_parent_offset: None,
            deps,
            args: vec![],
            back_refs: IndexMap::new(),
            load_data_statement: Cell::new(None),
            load_data_select_items: OnceCell::new(),
            output: Cell::new(None),
            independent: true,
            planning: Cell::new(false),
        }
    }

    pub(super) fn stmt(&self) -> &stmt::Statement {
        self.stmt.as_deref().unwrap()
    }

    /// Records an ordering edge on `target`. A [`DepKind::Statement`] edge
    /// subsumes an [`DepKind::Effect`] edge to the same target, so inserting
    /// the stronger kind upgrades an existing entry and inserting the weaker
    /// kind over the stronger is a no-op.
    pub(super) fn add_dep(&mut self, target: StmtId, kind: DepKind) {
        let entry = self.deps.entry(target).or_insert(kind);
        if kind == DepKind::Statement {
            *entry = DepKind::Statement;
        }
    }
}

/// Tracks columns referenced by a child statement.
///
/// When a child statement (e.g., an `include()` subquery) references columns
/// from its parent, the parent must include those columns in its result set.
/// [`BackRef`] records which columns are needed and the MIR node that projects
/// them for the child's batch-load operation.
#[derive(Debug, Default)]
pub(super) struct BackRef {
    /// Column expressions from this statement that are referenced by a child statement.
    ///
    /// When a child statement references columns from this statement (via
    /// [`Arg::Ref`]), those columns must be included in this statement's
    /// batch-load query. This set tracks which columns need to be loaded so they
    /// can be used during nested merge.
    pub(super) exprs: IndexSet<stmt::ExprReference>,

    /// Node ID of the projection operation that extracts these back-ref columns.
    ///
    /// After executing this statement, a projection node is created to extract just
    /// the columns needed by child statements. This projection's output is used as
    /// input to the child statement's batch-load operation.
    pub(super) node_id: Cell<Option<mir::NodeId>>,
}

/// An argument that flows between statements in the HIR.
///
/// Arguments represent data dependencies between statements. They describe how
/// results from one statement are used by another, enabling the planner to wire
/// up the operation graph correctly.
#[derive(Debug)]
pub(super) enum Arg {
    /// Data from a sub-statement that feeds into this statement.
    Sub {
        /// The statement ID that provides the data for this argument.
        stmt_id: StmtId,

        /// True when the sub-statement is used in the returning clause, false when used in filters.
        ///
        /// Determines how the sub-statement is handled during planning:
        /// - `true`: Data is merged with parent rows via [`NestedMerge`](crate::engine::mir::NestedMerge)
        /// - `false`: Data is used as input to filter expressions
        returning: bool,

        /// Index in the operation's inputs list. Set during planning.
        input: Cell<Option<usize>>,

        /// Depending on the statement type, this is used in different ways. For
        /// Query types, it is the index of the TableRef that will provide the
        /// data for this ref. For Insert statements, it is the offset at which
        /// the data should be fetched.
        batch_load_index: Cell<Option<usize>>,
    },

    /// A reference to a parent statement's columns.
    Ref {
        /// The expression reference relative to the target statement.
        target_expr_ref: stmt::ExprReference,

        /// The parent statement that provides the data for this reference.
        stmt_id: StmtId,

        /// Position of `target_expr_ref` in the parent's [`BackRef::exprs`]
        /// for this statement.
        back_ref_column: usize,

        /// Number of nesting levels between this statement and the referenced parent.
        ///
        /// A value of 1 means the immediate parent, 2 means the grandparent, etc.
        nesting: usize,

        /// The MIR node input when the ref is used during the data loading phase
        data_load_input: Cell<Option<usize>>,

        /// The MIR node input when the ref is used during the returing phase
        returning_input: Cell<Option<usize>>,

        /// Depending on the statement type, this is used in different ways. For
        /// Query types, it is the index of the TableRef that will provide the
        /// data for this ref. For Insert statements, it is the offset at which
        /// the data should be fetched.
        batch_load_index: Cell<Option<usize>>,
    },
}

impl HirStatement {
    /// Creates an empty [`HirStatement`] with no statements.
    pub(super) fn new() -> HirStatement {
        HirStatement {
            store: IndexVec::new(),
        }
    }

    /// Inserts a [`StatementInfo`] and returns its assigned [`StmtId`].
    pub(super) fn insert(&mut self, info: StatementInfo) -> StmtId {
        self.store.push(info)
    }

    /// Creates and inserts a new [`StatementInfo`] with the given dependencies.
    pub(super) fn new_statement_info(&mut self, deps: IndexMap<StmtId, DepKind>) -> StmtId {
        self.insert(StatementInfo::new(deps))
    }

    /// Returns the [`StmtId`] of the root statement.
    ///
    /// The root statement is always the first one inserted (index 0) and
    /// represents the top-level query that produces the final result.
    pub(super) fn root_id(&self) -> StmtId {
        StmtId::from(0)
    }

    /// Returns a reference to the root [`StatementInfo`].
    pub(super) fn root(&self) -> &StatementInfo {
        let root_id = self.root_id();
        &self.store[root_id]
    }

    /// Iterates all statements.
    pub(super) fn statements(&self) -> impl Iterator<Item = &StatementInfo> {
        self.store.iter()
    }
}

impl ops::Index<StmtId> for HirStatement {
    type Output = StatementInfo;

    fn index(&self, index: StmtId) -> &Self::Output {
        self.store.index(index)
    }
}

impl ops::IndexMut<StmtId> for HirStatement {
    fn index_mut(&mut self, index: StmtId) -> &mut Self::Output {
        self.store.index_mut(index)
    }
}

impl ops::Index<&StmtId> for HirStatement {
    type Output = StatementInfo;

    fn index(&self, index: &StmtId) -> &Self::Output {
        self.store.index(*index)
    }
}
