use proc_macro::TokenStream;
use proc_macro_crate::{crate_name, FoundCrate};
use quote::{format_ident, quote};
use syn::{
    parse_macro_input, spanned::Spanned, Attribute, Data, DeriveInput, Error, Expr, Field, Fields,
    FieldsNamed, LitStr, Result, Type, TypePath,
};

#[proc_macro_derive(
    Behavior,
    attributes(behavior_state, behavior_policy, behavior_reuse, semantic)
)]
pub fn derive_behavior(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_behavior(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn expand_behavior(input: &DeriveInput) -> Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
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
                    "Behavior requires a named `BehaviorState` field",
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
    let mut state_field: Option<usize> = None;

    for (index, field) in fields.iter().enumerate() {
        if has_behavior_state_attr(field)? && state_field.replace(index).is_some() {
            combine_error(
                &mut errors,
                Error::new_spanned(field, "multiple #[behavior_state] fields are not allowed"),
            );
        }
    }

    let state_index = if let Some(index) = state_field {
        if !is_behavior_state_type(&fields[index].ty) {
            combine_error(
                &mut errors,
                Error::new_spanned(
                    fields[index],
                    "the behavior state field must have type `BehaviorState`",
                ),
            );
        }
        index
    } else {
        combine_error(
            &mut errors,
            Error::new(
                ident.span(),
                "expected a `BehaviorState` field marked with #[behavior_state]",
            ),
        );
        0
    };

    let crate_path = behavior_crate_path(ident.span())?;
    let policy = parse_behavior_policy(&input.attrs, ident, &crate_path)?;
    let semantic_impl = expand_semantic_component(input, &crate_path)?;

    if let Some(error) = errors {
        return Err(error);
    }

    let state_field = &fields[state_index];
    for field in &fields {
        let mut seen_reuse = false;
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("behavior_reuse"))
        {
            if !matches!(attr.meta, syn::Meta::Path(_)) || seen_reuse {
                return Err(Error::new_spanned(
                    attr,
                    "expected one `#[behavior_reuse]` without arguments",
                ));
            }
            seen_reuse = true;
        }
    }
    if state_field
        .attrs
        .iter()
        .any(|attr| attr.path().is_ident("behavior_reuse"))
    {
        return Err(Error::new_spanned(
            state_field,
            "the behavior state field cannot use `#[behavior_reuse]`",
        ));
    }
    let state_ident = state_field
        .ident
        .as_ref()
        .expect("named struct fields always have identifiers");
    let codec_fields = fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| (index != state_index).then_some(*field))
        .collect::<Vec<_>>();
    let codec_field_idents = codec_fields
        .iter()
        .map(|field| {
            field
                .ident
                .as_ref()
                .expect("named struct fields always have identifiers")
        })
        .collect::<Vec<_>>();
    let codec_field_types = codec_fields
        .iter()
        .map(|field| &field.ty)
        .collect::<Vec<_>>();
    let reusable = codec_fields
        .iter()
        .map(|field| {
            field
                .attrs
                .iter()
                .any(|attr| attr.path().is_ident("behavior_reuse"))
        })
        .collect::<Vec<_>>();
    let mut generics = input.generics.clone();
    {
        let where_clause = generics.make_where_clause();
        for (ty, reuse) in codec_field_types.iter().zip(&reusable) {
            where_clause
                .predicates
                .push(syn::parse_quote!(#ty: #crate_path::BehaviorFieldCodec));
            if *reuse {
                where_clause
                    .predicates
                    .push(syn::parse_quote!(#ty: #crate_path::ReusableBehaviorField));
            }
        }
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    let align_expr = codec_field_types.iter().fold(quote!(1usize), |acc, ty| {
        quote!({
            if #acc > <#ty as #crate_path::BehaviorFieldCodec>::ALIGN {
                #acc
            } else {
                <#ty as #crate_path::BehaviorFieldCodec>::ALIGN
            }
        })
    });

    let encode_len_fields =
        codec_field_idents
            .iter()
            .zip(codec_field_types.iter())
            .map(|(ident, ty)| {
                quote! {
                    cursor = #crate_path::align_up(
                        cursor,
                        <#ty as #crate_path::BehaviorFieldCodec>::ALIGN,
                    );
                    cursor = cursor.saturating_add(
                        <#ty as #crate_path::BehaviorFieldCodec>::encode_len(&self.#ident),
                    );
                }
            });

    let encode_fields =
        codec_field_idents
            .iter()
            .zip(codec_field_types.iter())
            .map(|(ident, ty)| {
                quote! {
                    let aligned = #crate_path::align_up(
                        cursor,
                        <#ty as #crate_path::BehaviorFieldCodec>::ALIGN,
                    );
                    if aligned > out.len() {
                        return Err(#crate_path::BehaviorError::CodecBufferTooSmall {
                            operation: "aligning a derived behavior field",
                            needed: aligned,
                            available: out.len(),
                        });
                    }
                    out[cursor..aligned].fill(0);
                    cursor = aligned;
                    let len =
                        <#ty as #crate_path::BehaviorFieldCodec>::encode_len(&self.#ident);
                    let end = cursor.checked_add(len).ok_or(
                        #crate_path::BehaviorError::ArithmeticOverflow {
                            operation: "encoding a derived behavior field",
                        },
                    )?;
                    if end > out.len() {
                        return Err(#crate_path::BehaviorError::CodecBufferTooSmall {
                            operation: "encoding a derived behavior field",
                            needed: end,
                            available: out.len(),
                        });
                    }
                    <#ty as #crate_path::BehaviorFieldCodec>::encode(
                        &self.#ident,
                        &mut out[cursor..end],
                    )?;
                    cursor = end;
                }
            });

    let decode_fields =
        codec_field_idents
            .iter()
            .zip(codec_field_types.iter())
            .map(|(ident, ty)| {
                quote! {
                    cursor = #crate_path::align_up(
                        cursor,
                        <#ty as #crate_path::BehaviorFieldCodec>::ALIGN,
                    );
                    if cursor > bytes.len() {
                        return Err(#crate_path::BehaviorError::CodecBufferTooSmall {
                            operation: "aligning a decoded behavior field",
                            needed: cursor,
                            available: bytes.len(),
                        });
                    }
                    let #ident =
                        <#ty as #crate_path::BehaviorFieldCodec>::decode(bytes, &mut cursor)?;
                }
            });

    let build_fields = fields.iter().enumerate().map(|(index, field)| {
        let ident = field
            .ident
            .as_ref()
            .expect("named struct fields always have identifiers");
        if index == state_index {
            quote!(#ident: #crate_path::BehaviorState::Inactive)
        } else {
            quote!(#ident)
        }
    });

    let prepare_fields = codec_field_idents.iter().zip(codec_field_types.iter()).zip(reusable.iter()).map(|((ident, ty), reuse)| {
        let prepare = if *reuse {
            quote!(<#ty as #crate_path::ReusableBehaviorField>::prepare(bytes, &mut cursor)?)
        } else {
            quote!(<#ty as #crate_path::BehaviorFieldCodec>::decode(bytes, &mut cursor)?)
        };
        quote! {
            cursor = #crate_path::align_up(cursor, <#ty as #crate_path::BehaviorFieldCodec>::ALIGN);
            if cursor > bytes.len() {
                return Err(#crate_path::BehaviorError::CodecBufferTooSmall {
                    operation: "aligning a decoded behavior field", needed: cursor, available: bytes.len(),
                });
            }
            let #ident = #prepare;
        }
    });
    let commit_fields = codec_field_idents.iter().zip(codec_field_types.iter()).zip(reusable.iter()).map(|((ident, ty), reuse)| {
        if *reuse {
            quote!(<#ty as #crate_path::ReusableBehaviorField>::apply_prepared(&mut self.#ident, #ident);)
        } else {
            quote!(self.#ident = #ident;)
        }
    });
    let decode_into = if reusable.iter().any(|reuse| *reuse) {
        quote! {
            #[inline]
            fn decode_into(&mut self, bytes: &[u8]) -> ::core::result::Result<(), #crate_path::BehaviorError> {
                let mut cursor = 0usize;
                #(#prepare_fields)*
                #(#commit_fields)*
                self.#state_ident = #crate_path::BehaviorState::Inactive;
                Ok(())
            }
        }
    } else {
        quote!()
    };

    Ok(quote! {
        impl #impl_generics #crate_path::Behavior for #ident #ty_generics #where_clause {
            const POLICY: #crate_path::BehaviorPolicy = #policy;
            const ALIGN: usize = #align_expr;

            #[inline]
            fn encode_len(&self) -> usize {
                let mut cursor = 0usize;
                #(#encode_len_fields)*
                cursor
            }

            #[inline]
            fn encode(
                &self,
                out: &mut [u8],
            ) -> ::core::result::Result<(), #crate_path::BehaviorError> {
                let expected = self.encode_len();
                if out.len() < expected {
                    return Err(#crate_path::BehaviorError::CodecBufferTooSmall {
                        operation: "encoding a derived behavior",
                        needed: expected,
                        available: out.len(),
                    });
                }
                let mut cursor = 0usize;
                #(#encode_fields)*
                Ok(())
            }

            #[inline]
            fn decode(
                bytes: &[u8],
            ) -> ::core::result::Result<Self, #crate_path::BehaviorError> {
                let mut cursor = 0usize;
                #(#decode_fields)*
                Ok(Self {
                    #(#build_fields),*
                })
            }

            #decode_into

            #[inline]
            fn state(&self) -> #crate_path::BehaviorState {
                self.#state_ident
            }

            #[inline]
            fn set_state(&mut self, state: #crate_path::BehaviorState) {
                self.#state_ident = state;
            }
        }

        #semantic_impl
    })
}

#[cfg(feature = "semantics")]
fn expand_semantic_component(
    input: &DeriveInput,
    crate_path: &proc_macro2::TokenStream,
) -> Result<proc_macro2::TokenStream> {
    let (name, standalone) = parse_semantic_name(&input.attrs, input.ident.span())?;
    if standalone {
        return Ok(quote!());
    }
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            "generic behaviors require explicit concrete `SemanticComponent` implementations",
        ));
    }

    let ident = &input.ident;
    let generics = input.generics.clone();
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics #crate_path::__bevy_semantics::SemanticType
            for #ident #ty_generics #where_clause
        {
            const KIND: #crate_path::__bevy_semantics::Kind =
                #crate_path::__bevy_semantics::kind!(#name);
            const KIND_NAME: &'static str = #name;
        }

        impl #impl_generics #crate_path::__bevy_semantics::SemanticComponent
            for #ident #ty_generics #where_clause
        {}
    })
}

#[cfg(not(feature = "semantics"))]
fn expand_semantic_component(
    input: &DeriveInput,
    _crate_path: &proc_macro2::TokenStream,
) -> Result<proc_macro2::TokenStream> {
    if let Some(attribute) = input
        .attrs
        .iter()
        .find(|attribute| attribute.path().is_ident("semantic"))
    {
        return Err(Error::new_spanned(
            attribute,
            "`#[semantic(...)]` requires the `bevy_behaviors/semantics` feature",
        ));
    }
    Ok(quote!())
}

#[cfg(feature = "semantics")]
fn parse_semantic_name(
    attrs: &[Attribute],
    fallback_span: proc_macro2::Span,
) -> Result<(LitStr, bool)> {
    let semantic = attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("semantic"))
        .collect::<Vec<_>>();
    let [attribute] = semantic.as_slice() else {
        let message = if semantic.is_empty() {
            "missing `#[semantic(kind = \"CanonicalName\")]` attribute"
        } else {
            "duplicate `semantic` attributes"
        };
        return Err(match semantic.first().copied() {
            Some(attribute) => Error::new_spanned(attribute, message),
            None => Error::new(fallback_span, message),
        });
    };

    let mut name: Option<LitStr> = None;
    let mut standalone = false;
    attribute.parse_nested_meta(|meta| {
        if meta.path.is_ident("standalone") {
            if standalone {
                return Err(meta.error("duplicate `standalone` marker"));
            }
            standalone = true;
            return Ok(());
        }
        if !meta.path.is_ident("kind") {
            return Err(meta.error("unknown semantic key; expected `kind` or `standalone`"));
        }
        if name.is_some() {
            return Err(meta.error("duplicate `kind` key"));
        }
        name = Some(meta.value()?.parse()?);
        Ok(())
    })?;

    let name = name.ok_or_else(|| {
        Error::new_spanned(attribute, "missing `kind = \"CanonicalName\"` argument")
    })?;
    let canonical = name.value();
    let canonical = canonical.trim();
    if canonical.is_empty() {
        return Err(Error::new(
            name.span(),
            "semantic kind name cannot be empty",
        ));
    }
    Ok((LitStr::new(canonical, name.span()), standalone))
}

fn parse_behavior_policy(
    attrs: &[Attribute],
    ident: &syn::Ident,
    crate_path: &proc_macro2::TokenStream,
) -> Result<proc_macro2::TokenStream> {
    let mut policy: Option<LitStr> = None;

    for attr in attrs
        .iter()
        .filter(|attr| attr.path().is_ident("behavior_policy"))
    {
        match &attr.meta {
            syn::Meta::NameValue(name_value) => {
                if policy.is_some() {
                    return Err(Error::new_spanned(
                        attr,
                        "duplicate `behavior_policy` attribute",
                    ));
                }

                let expr = &name_value.value;
                let lit = match expr {
                    Expr::Lit(expr_lit) => match &expr_lit.lit {
                        syn::Lit::Str(value) => value.clone(),
                        _ => {
                            return Err(Error::new_spanned(
                                expr,
                                "expected `behavior_policy = \"state_based\"`",
                            ));
                        }
                    },
                    _ => {
                        return Err(Error::new_spanned(
                            expr,
                            "expected `behavior_policy = \"state_based\"`",
                        ));
                    }
                };
                policy = Some(lit);
            }
            _ => {
                return Err(Error::new_spanned(
                    attr,
                    "expected `behavior_policy = \"state_based\"` or `behavior_policy = \"composition_based\"`",
                ));
            }
        }
    }

    let policy = policy.unwrap_or_else(|| LitStr::new("state_based", ident.span()));

    let value = policy.value();
    let token = match value.trim().to_ascii_lowercase().as_str() {
        "state_based" | "state-based" | "statebased" => {
            quote!(#crate_path::BehaviorPolicy::StateBased)
        }
        "composition_based" | "composition-based" | "compositionbased" => {
            quote!(#crate_path::BehaviorPolicy::CompositionBased)
        }
        _ => {
            return Err(Error::new(
                policy.span(),
                "behavior policy must be `state_based` or `composition_based`",
            ));
        }
    };

    Ok(token)
}

fn behavior_crate_path(span: proc_macro2::Span) -> Result<proc_macro2::TokenStream> {
    match crate_name("bevy_behaviors").map_err(|error| Error::new(span, error))? {
        FoundCrate::Itself => Ok(quote!(::bevy_behaviors)),
        FoundCrate::Name(name) => {
            let ident = format_ident!("{}", name);
            Ok(quote!(::#ident))
        }
    }
}

fn has_behavior_state_attr(field: &Field) -> Result<bool> {
    let mut found = false;

    for attr in &field.attrs {
        if !attr.path().is_ident("behavior_state") {
            continue;
        }

        if !matches!(attr.meta, syn::Meta::Path(_)) {
            return Err(Error::new_spanned(
                attr,
                "expected `#[behavior_state]` without arguments",
            ));
        }

        if found {
            return Err(Error::new_spanned(
                field,
                "multiple #[behavior_state] annotations are not allowed",
            ));
        }
        found = true;
    }

    Ok(found)
}

fn is_behavior_state_type(ty: &Type) -> bool {
    match ty {
        Type::Path(TypePath { qself: None, path }) => path.segments.last().is_some_and(|segment| {
            segment.ident == "BehaviorState" && segment.arguments.is_empty()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "semantics")]
    #[test]
    fn semantic_feature_requires_identity() {
        let input: DeriveInput = syn::parse_quote! {
            struct Missing {
                #[behavior_state]
                state: BehaviorState,
            }
        };
        let error = expand_semantic_component(&input, &quote!(::bevy_behaviors))
            .expect_err("semantic identity should be required");
        assert!(error.to_string().contains("missing `#[semantic"));
    }

    #[cfg(not(feature = "semantics"))]
    #[test]
    fn disabled_semantic_feature_rejects_semantic_attribute() {
        let input: DeriveInput = syn::parse_quote! {
            #[semantic(kind = "Disabled")]
            struct Disabled {
                #[behavior_state]
                state: BehaviorState,
            }
        };
        let error = expand_semantic_component(&input, &quote!(::bevy_behaviors))
            .expect_err("disabled semantics must not be ignored");
        assert!(error
            .to_string()
            .contains("requires the `bevy_behaviors/semantics` feature"));
    }
}
