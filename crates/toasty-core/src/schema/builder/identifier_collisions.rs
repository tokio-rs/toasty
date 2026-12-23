use crate::{Result, driver::Capability, schema::db};

use hashbrown::{HashMap, HashSet};

/// Rejects two database objects whose names clash in one namespace: the names
/// are equal, or a truncating database shortens them to the same name.
///
/// Each table has its own namespace for columns. Tables and indices share one
/// where [`Capability::tables_and_indices_share_namespace`] is set. Tables and
/// enum types share one where [`Capability::named_enum_types`] is set, since
/// each table also creates a row type of its name. Primary-key index names are
/// skipped: they are never sent to the database.
pub(super) fn verify_no_identifier_collisions(
    schema: &db::Schema,
    capability: &Capability,
) -> Result<()> {
    let identifiers = Identifiers {
        truncation_limit: capability
            .max_identifier_length
            .filter(|_| capability.truncates_long_identifiers),
        driver_name: capability.driver_name,
    };

    let table_names = || {
        schema
            .tables
            .iter()
            .map(|table| ("table", table.name.as_str()))
    };

    if capability.tables_and_indices_share_namespace {
        let index_names = schema.tables.iter().flat_map(|table| {
            table
                .indices
                .iter()
                .filter(|index| !index.primary_key)
                .map(|index| ("index", index.name.as_str()))
        });

        identifiers.verify_no_collision(
            table_names().chain(index_names),
            &Namespace {
                context: String::new(),
                rule: "keeps tables and indices in one namespace",
            },
        )?;
    }

    if capability.named_enum_types {
        let mut seen_enum_types = HashSet::new();
        let enum_type_names = schema
            .tables
            .iter()
            .flat_map(|table| &table.columns)
            .filter_map(|column| column.storage_ty.named_enum()?.name.as_deref())
            .filter(|name| seen_enum_types.insert(*name))
            .map(|name| ("enum type", name));

        identifiers.verify_no_collision(
            table_names().chain(enum_type_names),
            &Namespace {
                context: String::new(),
                rule: "creates a row type named after each table, so a table and an enum \
                       type cannot share a name",
            },
        )?;
    }

    schema.tables.iter().try_for_each(|table| {
        identifiers.verify_no_collision(
            table
                .columns
                .iter()
                .map(|column| ("column", column.name.as_str())),
            &Namespace {
                context: format!(" in table `{}`", table.name),
                rule: "requires distinct column names within a table",
            },
        )
    })
}

struct Namespace {
    context: String,
    rule: &'static str,
}

struct Identifiers {
    truncation_limit: Option<usize>,
    driver_name: &'static str,
}

impl Identifiers {
    fn verify_no_collision<'a>(
        &self,
        names: impl Iterator<Item = (&'static str, &'a str)>,
        namespace: &Namespace,
    ) -> Result<()> {
        let mut by_stored_name = HashMap::new();

        for (kind, name) in names {
            let stored_name = self.stored_name(name);

            if let Some(other) = by_stored_name.insert(stored_name, (kind, name)) {
                return Err(self.collision_error(other, (kind, name), stored_name, namespace));
            }
        }

        Ok(())
    }

    fn collision_error(
        &self,
        (first_kind, first_name): (&str, &str),
        (second_kind, second_name): (&str, &str),
        stored_name: &str,
        namespace: &Namespace,
    ) -> crate::Error {
        let Namespace { context, rule } = namespace;
        let driver_name = self.driver_name;
        let subject = if first_kind == second_kind {
            format!("two {first_kind}s")
        } else {
            format!("{first_kind} and {second_kind}")
        };

        crate::Error::invalid_schema(match self.truncation_limit {
            Some(limit) if first_name != second_name => format!(
                "{first_kind} name `{first_name}` ({} bytes) and {second_kind} name \
                 `{second_name}` ({} bytes){context} both truncate to `{stored_name}`; \
                 {driver_name} truncates identifiers to {limit} bytes",
                first_name.len(),
                second_name.len(),
            ),
            _ => format!(
                "{subject}{context} are both named `{second_name}`; \
                 {driver_name} {rule}"
            ),
        })
    }

    fn stored_name<'a>(&self, name: &'a str) -> &'a str {
        let Some(limit) = self.truncation_limit else {
            return name;
        };

        let end = name
            .char_indices()
            .map(|(start, c)| start + c.len_utf8())
            .take_while(|&end| end <= limit)
            .last()
            .unwrap_or(0);

        &name[..end]
    }
}
