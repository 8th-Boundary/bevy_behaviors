use proc_macro::TokenStream;
use quote::quote;
use syn::{
    parse_macro_input, spanned::Spanned, Attribute, Data, DeriveInput, Error, Expr, Field, Fields,
    FieldsNamed, LitStr, Result, Type, TypePath,
};

#[proc_macro_derive(Behavior, attributes(behavior_state, behavior_policy))]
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

    let policy = parse_behavior_policy(&input.attrs, ident)?;

    if let Some(error) = errors {
        return Err(error);
    }

    let state_field = &fields[state_index];
    let state_ident = state_field
        .ident
        .as_ref()
        .expect("named struct fields always have identifiers");

    let field_idents = fields
        .iter()
        .map(|field| {
            field
                .ident
                .as_ref()
                .expect("named struct fields always have identifiers")
        })
        .collect::<Vec<_>>();
    let field_types = fields.iter().map(|field| &field.ty).collect::<Vec<_>>();
    let mut generics = input.generics.clone();
    {
        let where_clause = generics.make_where_clause();
        for ty in &field_types {
            where_clause
                .predicates
                .push(syn::parse_quote!(#ty: ::bevy_behaviors::BehaviorFieldCodec));
        }
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    let align_expr = field_types.iter().fold(quote!(1usize), |acc, ty| {
        quote!({
            if #acc > <#ty as ::bevy_behaviors::BehaviorFieldCodec>::ALIGN {
                #acc
            } else {
                <#ty as ::bevy_behaviors::BehaviorFieldCodec>::ALIGN
            }
        })
    });

    let encode_len_fields = field_idents
        .iter()
        .zip(field_types.iter())
        .map(|(ident, ty)| {
            quote! {
                cursor = ::bevy_behaviors::align_up(
                    cursor,
                    <#ty as ::bevy_behaviors::BehaviorFieldCodec>::ALIGN,
                );
                cursor = cursor.saturating_add(
                    <#ty as ::bevy_behaviors::BehaviorFieldCodec>::encode_len(&self.#ident),
                );
            }
        });

    let encode_fields = field_idents
        .iter()
        .zip(field_types.iter())
        .map(|(ident, ty)| {
            quote! {
                let aligned = ::bevy_behaviors::align_up(
                    cursor,
                    <#ty as ::bevy_behaviors::BehaviorFieldCodec>::ALIGN,
                );
                if aligned > out.len() {
                    return Err(::bevy_behaviors::BehaviorError::CodecBufferTooSmall {
                        operation: "aligning a derived behavior field",
                        needed: aligned,
                        available: out.len(),
                    });
                }
                out[cursor..aligned].fill(0);
                cursor = aligned;
                let len =
                    <#ty as ::bevy_behaviors::BehaviorFieldCodec>::encode_len(&self.#ident);
                let end = cursor.checked_add(len).ok_or(
                    ::bevy_behaviors::BehaviorError::ArithmeticOverflow {
                        operation: "encoding a derived behavior field",
                    },
                )?;
                if end > out.len() {
                    return Err(::bevy_behaviors::BehaviorError::CodecBufferTooSmall {
                        operation: "encoding a derived behavior field",
                        needed: end,
                        available: out.len(),
                    });
                }
                <#ty as ::bevy_behaviors::BehaviorFieldCodec>::encode(
                    &self.#ident,
                    &mut out[cursor..end],
                )?;
                cursor = end;
            }
        });

    let decode_fields = field_idents
        .iter()
        .zip(field_types.iter())
        .map(|(ident, ty)| {
            quote! {
                cursor = ::bevy_behaviors::align_up(
                    cursor,
                    <#ty as ::bevy_behaviors::BehaviorFieldCodec>::ALIGN,
                );
                if cursor > bytes.len() {
                    return Err(::bevy_behaviors::BehaviorError::CodecBufferTooSmall {
                        operation: "aligning a decoded behavior field",
                        needed: cursor,
                        available: bytes.len(),
                    });
                }
                let #ident =
                    <#ty as ::bevy_behaviors::BehaviorFieldCodec>::decode(bytes, &mut cursor)?;
            }
        });

    let build_fields = field_idents.iter().map(|ident| quote!(#ident));

    Ok(quote! {
        impl #impl_generics ::bevy_behaviors::Behavior for #ident #ty_generics #where_clause {
            const POLICY: ::bevy_behaviors::BehaviorPolicy = #policy;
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
            ) -> ::core::result::Result<(), ::bevy_behaviors::BehaviorError> {
                let expected = self.encode_len();
                if out.len() < expected {
                    return Err(::bevy_behaviors::BehaviorError::CodecBufferTooSmall {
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
            ) -> ::core::result::Result<Self, ::bevy_behaviors::BehaviorError> {
                let mut cursor = 0usize;
                #(#decode_fields)*
                Ok(Self {
                    #(#build_fields),*
                })
            }

            #[inline]
            fn state(&self) -> ::bevy_behaviors::BehaviorState {
                self.#state_ident
            }

            #[inline]
            fn set_state(&mut self, state: ::bevy_behaviors::BehaviorState) {
                self.#state_ident = state;
            }
        }
    })
}

fn parse_behavior_policy(
    attrs: &[Attribute],
    ident: &syn::Ident,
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
            quote!(::bevy_behaviors::BehaviorPolicy::StateBased)
        }
        "composition_based" | "composition-based" | "compositionbased" => {
            quote!(::bevy_behaviors::BehaviorPolicy::CompositionBased)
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
