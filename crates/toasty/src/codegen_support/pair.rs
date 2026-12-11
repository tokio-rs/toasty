//! Compile-time check that a `#[has_many]` / `#[has_one]` without an explicit
//! `pair` has a `#[belongs_to]` on its target model pointing back at it.
//!
//! Each root model implements [`BelongsToPair<Target, PairField<N>>`] once
//! per `#[belongs_to]` field, where `N` is that field's index. The has-many /
//! has-one accessor then requires `Target: BelongsToPair<Source, _>` and lets
//! the compiler infer the marker, which succeeds only when exactly one
//! `#[belongs_to]` field on `Target` references `Source`, whatever it is
//! named.

/// Implemented by a model for each of its `#[belongs_to]` fields, keyed by
/// the model the field references and a [`PairField`] marker for the field.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `#[belongs_to]` field referencing `{Source}`",
    label = "the target of this relation must have a `#[belongs_to]` field back to `{Source}`",
    note = "add a `#[belongs_to]` field to `{Self}`, or name it with `pair = <field>`"
)]
pub trait BelongsToPair<Source, Field> {}

/// Distinguishes the `#[belongs_to]` fields of a model by field index.
pub struct PairField<const INDEX: usize>;

/// Requires `T` to have a `#[belongs_to]` field referencing `Source`. Never
/// called at runtime.
pub fn verify_belongs_to_pair<T: BelongsToPair<Source, Field>, Source, Field>() {}
