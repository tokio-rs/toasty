mod expand;
pub(crate) mod schema;

use proc_macro2::TokenStream;

pub(crate) fn generate_model(input: TokenStream) -> syn::Result<TokenStream> {
    let item: syn::ItemStruct = syn::parse2(input)?;
    let model = schema::Model::from_ast(&item, false)?;
    Ok(expand::root_model(&model))
}

pub(crate) fn generate_embed(input: TokenStream) -> syn::Result<TokenStream> {
    if let Ok(item) = syn::parse2::<syn::ItemStruct>(input.clone()) {
        let model = schema::Model::from_ast(&item, true)?;
        return Ok(expand::embedded_model(&model));
    }
    let item: syn::ItemEnum = syn::parse2(input)?;
    let model = schema::Model::from_enum_ast(&item)?;
    Ok(expand::embedded_enum(&model))
}

pub(crate) fn generate_into_value(input: TokenStream) -> syn::Result<TokenStream> {
    let derive_input: syn::DeriveInput = syn::parse2(input.clone())?;
    if !matches!(derive_input.data, syn::Data::Enum(_)) {
        return Err(syn::Error::new_spanned(
            derive_input,
            "`IntoValue` can only be derived for enums with unit variants",
        ));
    }

    let item: syn::ItemEnum = syn::parse2(input)?;
    let mut non_unit_err: Option<syn::Error> = None;
    for variant in &item.variants {
        if !matches!(variant.fields, syn::Fields::Unit) {
            let err =
                syn::Error::new_spanned(&variant.fields, "`IntoValue` requires unit variants");
            match &mut non_unit_err {
                Some(acc) => acc.combine(err),
                None => non_unit_err = Some(err),
            }
        }
    }
    if let Some(err) = non_unit_err {
        return Err(err);
    }

    let model = schema::Model::from_enum_ast(&item)?;
    Ok(expand::enum_into_value(&model))
}
