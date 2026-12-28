use super::Verify;
use crate::schema::app::{self, FieldTy, Model};
use crate::schema::db::Column;
use crate::schema::mapping;
use crate::{Error, Result};

impl Verify<'_> {
    /// Rejects a foreign key whose column is stored differently from the key
    /// it references, including a `belongs_to` declared inside an embedded
    /// type.
    ///
    /// Relation queries compare the two columns directly in the database (a
    /// join, an `IN` subquery or a batch load), and the engine does not
    /// convert between storage representations inside the database, such as
    /// a `Uuid` stored as text and one stored as bytes, or integers of
    /// different widths. Such a relation would match no rows or fail.
    pub(super) fn verify_foreign_key_storage(&self, root: &Model) -> Result<()> {
        let mappings: Vec<_> = self.schema.mapping_for(root.id()).fields.iter().collect();
        self.verify_fields_foreign_key_storage(root, &mappings)
    }

    /// Checks the relations among `model`'s fields, whose mappings within the
    /// root table are `mappings`, then recurses into embedded fields.
    fn verify_fields_foreign_key_storage(
        &self,
        model: &Model,
        mappings: &[&mapping::Field],
    ) -> Result<()> {
        for (field, mapping) in model.fields().iter().zip(mappings) {
            match &field.ty {
                FieldTy::BelongsTo(rel) => {
                    self.verify_belongs_to_storage(model, field, rel, mappings)?
                }
                FieldTy::Embedded(embedded) => {
                    let nested: Vec<_> = match mapping {
                        mapping::Field::Struct(fields) => fields.fields.iter().collect(),
                        mapping::Field::Enum(variants) => variants
                            .variants
                            .iter()
                            .flat_map(|variant| &variant.fields)
                            .collect(),
                        _ => continue,
                    };
                    let embedded = self.schema.app.model(embedded.target);
                    self.verify_fields_foreign_key_storage(embedded, &nested)?;
                }
                _ => {}
            }
        }

        Ok(())
    }

    fn verify_belongs_to_storage(
        &self,
        owner: &Model,
        field: &app::Field,
        rel: &app::BelongsTo,
        owner_mappings: &[&mapping::Field],
    ) -> Result<()> {
        for fk in &rel.foreign_key.fields {
            let target_mapping = &self.schema.mapping_for(fk.target.model).fields[fk.target.index];
            let mismatch = self
                .columns(owner_mappings[fk.source.index])
                .zip(self.columns(target_mapping))
                .find(|(source, target)| source.ty != target.ty);

            if let Some((source, target)) = mismatch {
                let app = &self.schema.app;
                return Err(Error::invalid_schema(format!(
                    "relation `{}::{}` cannot be queried: foreign key `{}::{}` is stored as \
                     {:?} but references `{}::{}`, which is stored as {:?}. Hint: declare the \
                     same `#[column(type = ...)]` on both fields.",
                    owner.name(),
                    field.name,
                    owner.name(),
                    app.field(fk.source).name,
                    source.storage_ty,
                    app.model(fk.target.model).name(),
                    app.field(fk.target).name,
                    target.storage_ty,
                )));
            }
        }

        Ok(())
    }

    /// The columns storing a field: one for a primitive field, one per
    /// primitive inside an embedded struct.
    fn columns<'a>(&'a self, mapping: &'a mapping::Field) -> impl Iterator<Item = &'a Column> {
        mapping
            .columns()
            .map(|(column, _)| self.schema.db.column(column))
    }
}
