use super::{Expand, util};
use crate::model::schema::{BelongsTo, Field, FieldTy, HasMany, HasOne};

use proc_macro2::TokenStream;
use quote::quote;

struct PairBelongsToCheck<'a> {
    pair_ident: &'a syn::Ident,
    field_ident: &'a syn::Ident,
    ty: &'a syn::Type,
    field_trait: TokenStream,
    rel_span: proc_macro2::Span,
    relation_kind: &'static str,
    label: &'static str,
}

const MODEL_RESERVED_METHODS: &[&str] = &[
    "fields",
    "create",
    "create_many",
    "update",
    "all",
    "filter",
    "delete",
];

impl Expand<'_> {
    pub(super) fn expand_model_relation_methods(&self) -> TokenStream {
        self.model
            .fields
            .iter()
            .filter(|field| !util::ident_is_reserved(&field.name.ident, MODEL_RESERVED_METHODS))
            .filter_map(|field| match &field.ty {
                FieldTy::BelongsTo(rel) => {
                    Some(self.expand_model_relation_belongs_to_method(rel, field))
                }
                FieldTy::HasMany(rel) => {
                    Some(self.expand_model_relation_has_many_method(rel, field))
                }
                FieldTy::HasOne(rel) => Some(self.expand_model_relation_has_one_method(rel, field)),
                FieldTy::Primitive(_) => None,
            })
            .collect()
    }

    fn expand_model_relation_belongs_to_method(
        &self,
        rel: &BelongsTo,
        field: &Field,
    ) -> TokenStream {
        let toasty = &self.toasty;
        let vis = &self.model.vis;
        let field_ident = &field.name.ident;
        let ty = &rel.ty;
        let target_ty = quote!(<#ty as #toasty::RelationOneField>::Target);

        let operands = rel.foreign_key.iter().map(|fk_field| {
            let source = &self.model.fields[fk_field.source];
            let source_field_ident = &source.name.ident;
            let target_field = &fk_field.target;

            // `fields().#target_field()` returns the target field's
            // `<Field>::Path<Origin>` — `Path<Origin, T>` for primitives and a
            // wrapping `{Embed}Fields<Origin>` for embedded types. Both
            // convert into `Path<Origin, T>` via `Into`, which is what
            // `key_constraint` expects.
            quote! {
                #toasty::Field::key_constraint(
                    &self.#source_field_ident,
                    #target_ty::fields().#target_field().into(),
                )
            }
        });

        let suppress_unused_field_warnings = rel.foreign_key.iter().map(|fk_field| {
            let source = &self.model.fields[fk_field.source];
            let source_field_ident = &source.name.ident;

            quote! {
                let _ = &self.#source_field_ident;
            }
        });

        let filter = if rel.foreign_key.len() == 1 {
            quote!( #( #operands )* )
        } else {
            quote!( #toasty::stmt::Expr::and_all([ #(#operands),* ]) )
        };

        let verify_pair_belongs_to_exists = syn::Ident::new(
            &format!("verify_pair_belongs_to_exists_for_{field_ident}"),
            field_ident.span(),
        );

        let doc = self.doc_belongs_to(field_ident);

        quote! {
            #[doc = #doc]
            #vis fn #field_ident(&self) -> <#ty as #toasty::RelationOneField>::One {
                // Suppress the unused field warning
                if false {
                    let _ = &self.#field_ident;
                }

                <#ty as #toasty::RelationOneField>::make_one(#target_ty::filter(#filter))
            }

            #[doc(hidden)]
            #vis fn #verify_pair_belongs_to_exists(&self) -> &#ty {
                #(
                    #suppress_unused_field_warnings
                )*
                &self.#field_ident
            }
        }
    }

    fn expand_model_relation_has_many_method(&self, rel: &HasMany, field: &Field) -> TokenStream {
        let toasty = &self.toasty;
        let vis = &self.model.vis;
        let field_ident = &field.name.ident;
        let ty = &rel.ty;
        // A `via` relation reaches its terminal through a path of existing
        // relations rather than a single foreign key. It routes through
        // `ViaTarget` (keyed on the terminal element type) so the
        // navigation method works whether the terminal is a model — keeping
        // the rich `QueryMany<M>` builder — or a scalar field, where it yields
        // a plain `Query<List<scalar>>` projecting that field.
        if rel.via.is_some() {
            let doc = self.doc_has_many_via(field_ident);

            // The association references the via field; its target and (for a
            // scalar terminal) terminal projection are resolved during lowering
            // from the schema, so nothing here needs the path's shape. The
            // declared element type is validated against the path by the typed
            // accessor and by the `schema()` expansion's terminal pin.
            return quote! {
                #[doc = #doc]
                #vis fn #field_ident(&self) -> #toasty::ViaMany<#ty> {
                    // Suppress the unused field warning
                    if false {
                        let _ = &self.#field_ident;
                    }

                    {
                        use #toasty::IntoStatement;
                        let __source = self.into_statement().into_query().unwrap().to_list();
                        // The accessor returns the terminal's `ViaTarget::Path`
                        // (a `ManyField` for a model terminal, a `Path` for a
                        // scalar); `.into()` collapses either into the `Path` the
                        // association needs.
                        let __assoc = #toasty::stmt::Association::from_source_and_path(
                            __source,
                            Self::fields().#field_ident().into(),
                        );
                        <<#ty as #toasty::ViaManyField>::Target as #toasty::ViaTarget>::make_via_query(__assoc)
                    }
                }
            };
        }

        let target = quote!(<#ty as #toasty::RelationManyField>::Target);

        let pair_check = match &rel.pair {
            Some(pair_ident) => self.expand_pair_belongs_to_check(PairBelongsToCheck {
                pair_ident,
                field_ident,
                ty,
                field_trait: quote!(#toasty::RelationManyField),
                rel_span: rel.span,
                relation_kind: "HasMany",
                label: "Has many associations require the target to include a back-reference",
            }),
            None => self.expand_inferred_pair_check(
                ty,
                quote!(#toasty::RelationManyField),
                field_ident.span(),
            ),
        };

        let doc = self.doc_has_many(field_ident);

        quote! {
            #[doc = #doc]
            #vis fn #field_ident(&self) -> #toasty::QueryMany<#target> {
                // Suppress the unused field warning
                if false {
                    let _ = &self.#field_ident;
                }

                #pair_check

                {
                    use #toasty::IntoStatement;
                    <#toasty::QueryMany<#target>>::from_assoc_many(
                        #toasty::stmt::Association::many(
                            self.into_statement().into_query().unwrap().to_list(),
                            Self::fields().#field_ident().into(),
                        ),
                    )
                }
            }
        }
    }

    fn expand_model_relation_has_one_method(&self, rel: &HasOne, field: &Field) -> TokenStream {
        let toasty = &self.toasty;
        let vis = &self.model.vis;
        let field_ident = &field.name.ident;
        let ty = &rel.ty;
        let target = quote!(<#ty as #toasty::RelationOneField>::Target);
        let field_offset = util::int(field.id);

        // A `via` relation reaches its target through a path of existing
        // relations; it has no paired `BelongsTo`, so skip the back-reference
        // check that direct has-one relations emit.
        let pair_check = if rel.via.is_some() {
            quote! {}
        } else if let Some(pair_ident) = &rel.pair {
            self.expand_pair_belongs_to_check(PairBelongsToCheck {
                pair_ident,
                field_ident,
                ty,
                field_trait: quote!(#toasty::RelationOneField),
                rel_span: rel.span,
                relation_kind: "HasOne",
                label: "Has one associations require the target to include a back-reference",
            })
        } else {
            self.expand_inferred_pair_check(
                ty,
                quote!(#toasty::RelationOneField),
                field_ident.span(),
            )
        };

        let doc = self.doc_has_one(field_ident);

        quote! {
            #[doc = #doc]
            #vis fn #field_ident(&self) -> <#ty as #toasty::RelationOneField>::One {
                // Suppress the unused field warning
                if false {
                    let _ = &self.#field_ident;
                }

                #pair_check

                {
                    use #toasty::IntoStatement;
                    let assoc = #toasty::stmt::Association::one(
                        self.into_statement().into_query().unwrap().to_list(),
                        <Self as #toasty::Model>::path_field::<#target>(#field_offset),
                    );
                    let query = <#target as #toasty::Model>::wrap_query(
                        assoc.into_statement().into_query().unwrap(),
                    );
                    <#ty as #toasty::RelationOneField>::make_one(query)
                }
            }
        }
    }

    /// Implement `BelongsToPair` once per `#[belongs_to]` field so a
    /// `#[has_many]` / `#[has_one]` without `pair` can find its back-reference
    /// on this model by type rather than by field name.
    pub(super) fn expand_belongs_to_pair_impls(&self) -> TokenStream {
        let toasty = &self.toasty;
        let model_ident = &self.model.ident;

        self.model
            .fields
            .iter()
            .filter_map(|field| match &field.ty {
                FieldTy::BelongsTo(rel) => {
                    let ty = &rel.ty;
                    let index = util::int(field.id);
                    Some(quote! {
                        impl #toasty::pair::BelongsToPair<
                            <#ty as #toasty::RelationOneField>::Target,
                            #toasty::pair::PairField<#index>,
                        > for #model_ident {}
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// Emit a compile-time check that the target model has exactly one
    /// `#[belongs_to]` field referencing this model, whatever its name. Used
    /// when the relation does not name its pair explicitly.
    fn expand_inferred_pair_check(
        &self,
        ty: &syn::Type,
        field_trait: TokenStream,
        span: proc_macro2::Span,
    ) -> TokenStream {
        let toasty = &self.toasty;
        let model_ident = &self.model.ident;

        quote::quote_spanned! {span=>
            if false {
                #toasty::pair::verify_belongs_to_pair::<
                    <#ty as #field_trait>::Target,
                    #model_ident,
                    _,
                >();
            }
        }
    }

    /// Emit a compile-time check that the target model has a
    /// `Deferred<Self>` (or `Deferred<Option<Self>>`) belongs-to field named
    /// `pair_ident`. Shared by the
    /// has-many and has-one accessor expansions; the relation kind ("HasMany"
    /// / "HasOne") and `label` are woven into the `on_unimplemented` diagnostic.
    fn expand_pair_belongs_to_check(&self, check: PairBelongsToCheck<'_>) -> TokenStream {
        let toasty = &self.toasty;
        let model_ident = &self.model.ident;
        let PairBelongsToCheck {
            pair_ident,
            field_ident,
            ty,
            field_trait,
            rel_span,
            relation_kind,
            label,
        } = check;

        let verify_pair_belongs_to_exists_for_field = syn::Ident::new(
            &format!("verify_pair_belongs_to_exists_for_{pair_ident}"),
            field_ident.span(),
        );

        let verify_a = super::util::ident("A");
        let verify_t = super::util::ident("T");

        let msg = format!(
            "{relation_kind} requires the {{{verify_a}}}::{pair_ident} field to be a relation to `Self`, but it was `{{Self}}` instead"
        );

        quote::quote_spanned! {rel_span=>
            // Reference the field to generate a compiler error if it is missing.
            #[allow(unreachable_code)]
            if false {
                fn load<#verify_t: #toasty::Model>() -> #verify_t {
                    #verify_t::load(todo!()).unwrap()
                }

                #[diagnostic::on_unimplemented(
                    message = #msg,
                    label = #label,
                    note = "Note 1",
                    // note = "Note 2"
                )]
                trait Verify<#verify_a> {
                }

                #[diagnostic::do_not_recommend]
                impl<#verify_a> Verify<#verify_a> for #toasty::Deferred<#model_ident> {
                }

                #[diagnostic::do_not_recommend]
                impl<#verify_a> Verify<#verify_a> for #toasty::Deferred<Option<#model_ident>> {
                }

                #[diagnostic::do_not_recommend]
                impl<#verify_a> Verify<#verify_a> for #model_ident {
                }

                #[diagnostic::do_not_recommend]
                impl<#verify_a> Verify<#verify_a> for Option<#model_ident> {
                }

                fn verify<#verify_t: Verify<#verify_a>, #verify_a>(_: &#verify_t) {
                }

                let instance = load::<<#ty as #field_trait>::Target>();
                verify::<_, <#ty as #field_trait>::Target>(instance.#verify_pair_belongs_to_exists_for_field());
            }
        }
    }
}
