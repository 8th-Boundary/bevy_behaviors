use blake3::Hasher;
use proc_macro::TokenStream;
use quote::quote;
use syn::{
    parse_macro_input, spanned::Spanned, Attribute, Data, DeriveInput, Error, Expr, Field, Fields,
    FieldsNamed, LitStr, Result, Type, TypePath,
};

#[proc_macro_derive(Behavior, attributes(behavior))]
pub fn derive_behavior(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_behavior(&input, BehaviorAttrSource::Derive) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

#[proc_macro_attribute]
pub fn behavior_component(args: TokenStream, input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let original = input.clone();
    let args = parse_macro_input!(args as BehaviorArgs);
    match expand_behavior(&input, BehaviorAttrSource::Attribute(args)) {
        Ok(tokens) => quote!(#original #tokens).into(),
        Err(err) => err.to_compile_error().into(),
    }
}

enum BehaviorAttrSource {
    Derive,
    Attribute(BehaviorArgs),
}

#[derive(Default)]
struct BehaviorArgs {
    kind: Option<LitStr>,
    lanes: Option<Expr>,
}

impl syn::parse::Parse for BehaviorArgs {
    fn parse(input: syn::parse::ParseStream<'_>) -> Result<Self> {
        let mut args = BehaviorArgs::default();

        while !input.is_empty() {
            let key: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;

            match key.to_string().as_str() {
                "kind" => {
                    if args.kind.is_some() {
                        return Err(Error::new(key.span(), "duplicate `kind` argument"));
                    }
                    args.kind = Some(input.parse()?);
                }
                "lanes" => {
                    if args.lanes.is_some() {
                        return Err(Error::new(key.span(), "duplicate `lanes` argument"));
                    }
                    args.lanes = Some(input.parse()?);
                }
                other => {
                    return Err(Error::new(
                        key.span(),
                        format!("unexpected behavior argument `{other}`"),
                    ));
                }
            }

            if input.peek(syn::Token![,]) {
                input.parse::<syn::Token![,]>()?;
            }
        }

        Ok(args)
    }
}

fn expand_behavior(
    input: &DeriveInput,
    source: BehaviorAttrSource,
) -> Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
    let generics = &input.generics;

    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(FieldsNamed { named, .. }) => named.iter().collect::<Vec<_>>(),
            Fields::Unnamed(fields) => {
                return Err(Error::new(
                    fields.span(),
                    "Behavior only supports named-field structs",
                ));
            }
            Fields::Unit => {
                return Err(Error::new(
                    ident.span(),
                    "Behavior requires a named `BehaviorStatus` field",
                ));
            }
        },
        Data::Enum(data) => {
            return Err(Error::new(
                data.enum_token.span,
                "Behavior only supports structs",
            ));
        }
        Data::Union(data) => {
            return Err(Error::new(
                data.union_token.span,
                "Behavior only supports structs",
            ));
        }
    };

    let mut errors: Option<Error> = None;
    let mut status_field: Option<usize> = None;

    for (index, field) in fields.iter().enumerate() {
        if has_behavior_status_attr(field)? && status_field.replace(index).is_some() {
            combine_error(
                &mut errors,
                Error::new_spanned(field, "multiple #[behavior(status)] fields are not allowed"),
            );
        }

        if field
            .ident
            .as_ref()
            .is_some_and(|field_ident| field_ident == "status")
            && is_behavior_status_type(&field.ty)
        {
            status_field = Some(index);
        }
    }

    let status_index = if let Some(index) = status_field {
        if !is_behavior_status_type(&fields[index].ty) {
            combine_error(
                &mut errors,
                Error::new_spanned(
                    &fields[index],
                    "the behavior status field must have type `BehaviorStatus`",
                ),
            );
        }
        index
    } else {
        combine_error(
            &mut errors,
            Error::new(
                ident.span(),
                "expected a `BehaviorStatus` field named `status` or marked with #[behavior(status)]",
            ),
        );
        0
    };

    let (kind_name, lanes) = match source {
        BehaviorAttrSource::Derive => parse_struct_behavior_attrs(&input.attrs, ident)?,
        BehaviorAttrSource::Attribute(args) => (args.kind, args.lanes),
    };

    let kind_name = kind_name.unwrap_or_else(|| LitStr::new(&ident.to_string(), ident.span()));
    let kind_name_value = kind_name.value();
    let kind_name_canonical = kind_name_value.trim();
    if kind_name_canonical.is_empty() {
        return Err(Error::new(
            kind_name.span(),
            "behavior kind name must not be empty",
        ));
    }
    let kind_id = hash_canonical_name(kind_name_canonical);

    let lane_names = match lanes {
        Some(lanes) => lanes,
        None => {
            combine_error(
                &mut errors,
                Error::new(
                    ident.span(),
                    "missing `lanes = ...` lane names on #[behavior(...)]",
                ),
            );
            syn::parse_quote!([])
        }
    };

    if let Some(error) = errors {
        return Err(error);
    }

    let status_field = &fields[status_index];
    let status_ident = status_field
        .ident
        .as_ref()
        .expect("named struct fields always have identifiers");

    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    Ok(quote! {
        impl #impl_generics ::bevy_behaviors::Behavior for #ident #ty_generics #where_clause {
            const KIND_NAME: &'static str = #kind_name;
            const KIND_ID: ::bevy_behaviors::BehaviorId =
                ::bevy_behaviors::BehaviorId::from_raw(#kind_id);
            const LANE_NAMES: &'static [&'static str] = &#lane_names;

            #[inline]
            fn status(&self) -> ::bevy_behaviors::BehaviorStatus {
                self.#status_ident
            }

            #[inline]
            fn set_status(&mut self, status: ::bevy_behaviors::BehaviorStatus) {
                self.#status_ident = status;
            }
        }
    })
}

fn hash_canonical_name(name: &str) -> u64 {
    let mut hasher = Hasher::new();
    hasher.update(b"bevy_semantics.kind.v1:");
    hasher.update(name.as_bytes());
    let digest = hasher.finalize();
    let bytes = digest.as_bytes();
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(raw)
}

fn parse_struct_behavior_attrs(
    attrs: &[Attribute],
    ident: &syn::Ident,
) -> Result<(Option<LitStr>, Option<Expr>)> {
    let mut kind: Option<LitStr> = None;
    let mut lanes: Option<Expr> = None;

    for attr in attrs.iter().filter(|attr| attr.path().is_ident("behavior")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("kind") {
                if kind.is_some() {
                    return Err(meta.error("duplicate `kind` argument"));
                }
                kind = Some(meta.value()?.parse()?);
                Ok(())
            } else if meta.path.is_ident("lanes") {
                if lanes.is_some() {
                    return Err(meta.error("duplicate `lanes` argument"));
                }
                lanes = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error("expected `kind = \"...\"` or `lanes = ...`"))
            }
        })?;
    }

    if kind.is_none() {
        kind = Some(LitStr::new(&ident.to_string(), ident.span()));
    }

    Ok((kind, lanes))
}

fn has_behavior_status_attr(field: &Field) -> Result<bool> {
    let mut found = false;

    for attr in &field.attrs {
        if !attr.path().is_ident("behavior") {
            continue;
        }

        let mut has_status = false;
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("status") {
                has_status = true;
                Ok(())
            } else {
                Err(meta.error("expected `status`"))
            }
        })?;

        if !has_status {
            return Err(Error::new_spanned(
                attr,
                "#[behavior(status)] is required for this helper attribute",
            ));
        }

        if found {
            return Err(Error::new_spanned(
                field,
                "multiple #[behavior(status)] annotations are not allowed",
            ));
        }
        found = true;
    }

    Ok(found)
}

fn is_behavior_status_type(ty: &Type) -> bool {
    match ty {
        Type::Path(TypePath { qself: None, path }) => path.segments.last().is_some_and(|segment| {
            segment.ident == "BehaviorStatus" && segment.arguments.is_empty()
        }),
        _ => false,
    }
}

fn combine_error(acc: &mut Option<Error>, error: Error) {
    if let Some(existing) = acc.as_mut() {
        existing.combine(error);
    } else {
        *acc = Some(error);
    }
}
