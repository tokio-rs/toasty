use super::Expand;
use crate::model::schema::{FieldTy, Index, Model};

use indexmap::IndexMap;
use proc_macro2::{Span, TokenStream};
use quote::quote;

/// Combination of fields for which filter a method should be generated.
#[derive(Debug)]
pub(super) struct Filter {
    /// Fields to filter by
    pub(super) fields: Vec<usize>,

    /// When true, only include the filter on relation structs
    only_relation: bool,

    /// When true, `fields` cover a unique index, so the filter matches at
    /// most one record and a `get_by_*` method is generated on the model.
    unique: bool,

    /// When true, `fields` together with fields a relation scope supplies
    /// cover a unique index, so a `get_by_*` method is generated on relation
    /// structs.
    relation_unique: bool,

    /// Get method identifier
    get_method_ident: syn::Ident,

    /// Filter method identifer
    pub(super) filter_method_ident: syn::Ident,

    /// Update method identifier
    update_method_ident: syn::Ident,

    /// Delete method identifier
    delete_method_ident: syn::Ident,
}

struct BuildModelFilters<'a> {
    model: &'a Model,
    filters: IndexMap<Vec<usize>, Filter>,
}

impl Expand<'_> {
    pub(super) fn expand_model_filter_methods(&self) -> TokenStream {
        self.filters
            .iter()
            .filter(|f| !f.only_relation)
            .map(|filter| {
                let get_method = self.expand_model_get_method(filter, false, filter.unique);
                let filter_method = self.expand_model_filter_method(filter, false);

                quote!(
                    #get_method
                    #filter_method
                )
            })
            .collect()
    }

    /// Expands the `get_by_*`, `update_by_*`, and `delete_by_*` methods for
    /// `filter`. The `get_by_*` method is only emitted when `unique` is set,
    /// because it returns a single record; on a non-unique field set it would
    /// silently return an arbitrary match.
    fn expand_model_get_method(
        &self,
        filter: &Filter,
        self_into_query: bool,
        unique: bool,
    ) -> TokenStream {
        let toasty = &self.toasty;
        let vis = &self.model.vis;
        let model_ident = &self.model.ident;
        let get_method_ident = &filter.get_method_ident;
        let update_method_ident = &filter.update_method_ident;
        let delete_method_ident = &filter.delete_method_ident;
        let filter_method_ident = &filter.filter_method_ident;
        let args: Vec<_> = self.expand_filter_args(filter).collect();
        let arg_idents: Vec<_> = self.expand_filter_arg_idents(filter).collect();
        let update_query_struct_ident = &self.model.kind.as_root_unwrap().update_struct_ident;

        let doc_get = self.doc_filter_get(filter);
        let doc_update = self.doc_filter_update(filter);
        let doc_delete = self.doc_filter_delete(filter);

        let self_arg;
        let base;

        if self_into_query {
            self_arg = quote!(self,);
            base = quote!(self.);
        } else {
            self_arg = quote!();
            base = quote!(Self::);
        }

        let get_method = unique.then(|| {
            quote! {
                #[doc = #doc_get]
                #vis async fn #get_method_ident(#self_arg executor: &mut dyn #toasty::Executor, #( #args ),* ) -> #toasty::Result<#model_ident> {
                    #base #filter_method_ident( #( #arg_idents ),* )
                        .get(executor)
                        .await
                }
            }
        });

        quote! {
            #get_method

            #[doc = #doc_update]
            #vis fn #update_method_ident(#self_arg #( #args ),* ) -> #update_query_struct_ident {
                #base #filter_method_ident( #( #arg_idents ),* ).update()
            }

            #[doc = #doc_delete]
            #vis async fn #delete_method_ident(#self_arg executor: &mut dyn #toasty::Executor, #( #args ),* ) -> #toasty::Result<()> {
                #base #filter_method_ident( #( #arg_idents ),* )
                    .delete()
                    .exec(executor)
                    .await
            }
        }
    }

    fn expand_model_filter_method(&self, filter: &Filter, self_into_query: bool) -> TokenStream {
        let toasty = &self.toasty;
        let vis = &self.model.vis;
        let query_struct_ident = &self.model.kind.as_root_unwrap().query_struct_ident;
        let filter_method_ident = &filter.filter_method_ident;
        let args = self.expand_filter_args(filter);
        let arg_idents = self.expand_filter_arg_idents(filter);

        let doc_filter = self.doc_filter_query(filter);

        let self_arg;
        let body;

        if self_into_query {
            let expr = self.expand_query_filter_expr(filter);

            self_arg = quote!(self,);
            body = quote! {
                #query_struct_ident::from_stmt({ use #toasty::IntoStatement; self.into_statement().into_query().unwrap() }).filter( #expr )
            };
        } else {
            self_arg = quote!();
            body = quote! {
                #query_struct_ident::default()
                    .#filter_method_ident( #( #arg_idents ),* )
            };
        }

        quote! {
            #[doc = #doc_filter]
            #vis fn #filter_method_ident( #self_arg #( #args ),* ) -> #query_struct_ident {
                #body
            }
        }
    }

    pub(super) fn expand_relation_filter_methods(&self) -> TokenStream {
        self.filters
            .iter()
            .map(|filter| {
                let get_method = self.expand_model_get_method(
                    filter,
                    true,
                    filter.unique || filter.relation_unique,
                );
                let filter_method = self.expand_model_filter_method(filter, true);

                quote!(
                    #get_method
                    #filter_method
                )
            })
            .collect()
    }

    fn expand_query_filter_expr(&self, filter: &Filter) -> TokenStream {
        let toasty = &self.toasty;
        let model_ident = &self.model.ident;
        let body = filter.fields.iter().map(|index| {
            let field = &self.model.fields[*index];
            let field_ident = &field.name.ident;

            quote!(#model_ident::fields().#field_ident().eq(#field_ident))
        });

        if filter.fields.len() == 1 {
            quote!(#( #body )*)
        } else {
            quote!(#toasty::stmt::Expr::and_all( [ #( #body ),* ] ))
        }
    }

    fn expand_filter_args<'b>(
        &'b self,
        filter: &'b Filter,
    ) -> impl Iterator<Item = TokenStream> + 'b {
        let toasty = &self.toasty;

        filter.fields.iter().map(move |index| {
            let field = &self.model.fields[*index];
            let name = &field.name.ident;
            let ty = match &field.ty {
                FieldTy::Primitive(ty) => ty,
                _ => todo!(),
            };

            quote!(#name: impl #toasty::IntoExpr<#toasty::FieldExprTarget<#ty>>)
        })
    }

    pub(super) fn expand_filter_arg_idents<'b>(
        &'b self,
        filter: &'b Filter,
    ) -> impl Iterator<Item = TokenStream> + 'b {
        filter.fields.iter().map(move |field| {
            let name = &self.model.fields[*field].name.ident;
            quote!(#name)
        })
    }

    pub(super) fn primary_key_filter(&self) -> &Filter {
        let fields = self
            .model
            .primary_key_fields()
            .expect("primary_key_filter called on model without primary key")
            .map(|field| field.id)
            .collect::<Vec<_>>();

        self.filters.iter().find(|f| f.fields == fields).unwrap()
    }
}

impl Filter {
    pub(super) fn build_model_filters(model: &Model) -> Vec<Self> {
        BuildModelFilters {
            model,
            filters: IndexMap::new(),
        }
        .build()
    }
}

impl<'a> BuildModelFilters<'a> {
    fn build(mut self) -> Vec<Filter> {
        self.recurse(&[]);
        // `IndexMap` yields filters in insertion order, keeping generated
        // method order stable so unrelated rebuilds retain incremental results.
        self.filters.into_values().collect()
    }

    fn recurse(&mut self, prefix: &[usize]) {
        for field in &self.model.fields {
            let FieldTy::Primitive(_primitive) = &field.ty else {
                continue;
            };

            let fields = prefix
                .iter()
                .chain(Some(&field.id))
                .copied()
                .collect::<Vec<_>>();

            let Some(_index) = self.find_index(&fields) else {
                continue;
            };

            let unique = self.covers_unique_index(&fields);

            if let Some(filter) = self.filters.get_mut(&fields) {
                filter.only_relation = false;
                filter.unique = unique;
                filter.relation_unique |= unique;
            } else {
                self.filters.insert(
                    fields.clone(),
                    Filter {
                        fields: fields.clone(),
                        only_relation: false,
                        unique,
                        relation_unique: unique,
                        get_method_ident: self.method_ident(&fields, "get"),
                        filter_method_ident: self.method_ident(&fields, "filter"),
                        update_method_ident: self.method_ident(&fields, "update"),
                        delete_method_ident: self.method_ident(&fields, "delete"),
                    },
                );
            }

            // Now add fitlers for relation structs

            // The dropped leading fields are expected to come from the
            // relation scope, so the suffix identifies one record when the
            // full field set does.
            for i in 0..fields.len() {
                let fields = fields[i..].to_vec();

                if let Some(filter) = self.filters.get_mut(&fields) {
                    filter.relation_unique |= unique;
                } else {
                    self.filters.insert(
                        fields.clone(),
                        Filter {
                            fields: fields.clone(),
                            only_relation: true,
                            unique: false,
                            relation_unique: unique,
                            get_method_ident: self.method_ident(&fields, "get"),
                            filter_method_ident: self.method_ident(&fields, "filter"),
                            update_method_ident: self.method_ident(&fields, "update"),
                            delete_method_ident: self.method_ident(&fields, "delete"),
                        },
                    );
                }
            }

            self.recurse(&fields);
        }
    }

    /// Returns `true` when `fields` include every field of some unique index
    /// (including the primary key), meaning the field set identifies at most
    /// one record.
    fn covers_unique_index(&self, fields: &[usize]) -> bool {
        self.model.indices.iter().any(|index| {
            (index.unique || index.primary_key)
                && index
                    .fields
                    .iter()
                    .all(|index_field| fields.contains(&index_field.field))
        })
    }

    fn find_index(&self, fields: &[usize]) -> Option<&'a Index> {
        for index in &self.model.indices {
            if index.fields.len() < fields.len() {
                continue;
            }

            if fields
                .iter()
                .zip(index.fields.iter())
                .all(|(field_id, index_field)| *field_id == index_field.field)
            {
                return Some(index);
            }
        }

        None
    }

    fn method_ident(&self, fields: &[usize], prefix: &str) -> syn::Ident {
        let mut name = prefix.to_string();

        let mut prefix = "_by_";

        for index in fields {
            name.push_str(prefix);
            name.push_str(self.model.fields[*index].name.as_str());

            prefix = "_and_";
        }

        syn::Ident::new(&name, Span::call_site())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn model_filter_expansion_is_deterministic() {
        let input = quote::quote! {
            struct User {
                #[key]
                id: i64,
                #[index]
                email: String,
                #[index]
                name: String,
            }
        };
        let expected = crate::model::generate_model(input.clone())
            .unwrap()
            .to_string();
        for _ in 0..32 {
            let actual = crate::model::generate_model(input.clone())
                .unwrap()
                .to_string();
            assert_eq!(actual, expected);
        }
    }
}
