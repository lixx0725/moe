//! 为配置表生成类型化的默认值、验证和字段目录。

use proc_macro2::TokenStream;
use quote::quote;
use std::collections::BTreeSet;
use syn::{Data, DeriveInput, Expr, Fields, Lit, LitStr, Meta, Result, spanned::Spanned};

pub(super) fn expand(input: DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let mut section: Option<LitStr> = None;
    for attr in input
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("config"))
    {
        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("section") || section.is_some() {
                return Err(meta.error("expected one section name"));
            }
            section = Some(meta.value()?.parse()?);
            Ok(())
        })?;
    }
    let section =
        section.ok_or_else(|| syn::Error::new(name.span(), "missing config(section = ...)"))?;
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(name.span(), "expected a config struct"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new(data.fields.span(), "expected named fields"));
    };
    let mut defaults = Vec::new();
    let mut validators = Vec::new();
    let mut specs = Vec::new();
    let mut names = BTreeSet::new();
    for field in &fields.named {
        let ident = field.ident.as_ref().expect("named field");
        let ty = &field.ty;
        let mut default: Option<Expr> = None;
        let mut min: Option<Expr> = None;
        let mut max: Option<Expr> = None;
        let mut validate: Option<Expr> = None;
        let mut command: Option<LitStr> = None;
        let mut exposed = false;
        let field_name = ident.to_string();
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("config"))
        {
            if exposed {
                return Err(syn::Error::new(attr.span(), "duplicate config attribute"));
            }
            exposed = true;
            if matches!(attr.meta, Meta::Path(_)) {
                continue;
            }
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("cli_name") && command.is_none() {
                    command = Some(meta.value()?.parse()?);
                    return Ok(());
                }
                let slot = if meta.path.is_ident("default") {
                    &mut default
                } else if meta.path.is_ident("min") {
                    &mut min
                } else if meta.path.is_ident("max") {
                    &mut max
                } else if meta.path.is_ident("validate") {
                    &mut validate
                } else {
                    return Err(meta.error("unknown config argument"));
                };
                if slot.is_some() {
                    return Err(meta.error("duplicate config argument"));
                }
                *slot = Some(meta.value()?.parse()?);
                Ok(())
            })?;
        }
        let default =
            default.map_or_else(|| quote!(<#ty as Default>::default()), |expr| quote!(#expr));
        defaults.push(quote!(#ident: #default));
        let has_bounds = min.is_some() || max.is_some();
        if let (Some(min), Some(max)) = (&min, &max)
            && literal_number(min)
                .zip(literal_number(max))
                .is_some_and(|(min, max)| min > max)
        {
            return Err(syn::Error::new(max.span(), "max must be at least min"));
        }
        let min_check = min.as_ref().map(|min| quote! {
            if !matches!(self.#ident.partial_cmp(&(#min)), Some(std::cmp::Ordering::Equal | std::cmp::Ordering::Greater)) {
                return Err(issue(concat!("must be at least ", stringify!(#min))));
            }
        });
        let max_check = max.as_ref().map(|max| quote! {
            if !matches!(self.#ident.partial_cmp(&(#max)), Some(std::cmp::Ordering::Equal | std::cmp::Ordering::Less)) {
                return Err(issue(concat!("must be at most ", stringify!(#max))));
            }
        });
        let finite = (has_bounds && matches!(ty, syn::Type::Path(ty) if ty.path.is_ident("f32") || ty.path.is_ident("f64")))
            .then(|| quote! {
                if !self.#ident.is_finite() {
                    return Err(issue("must be finite"));
                }
            });
        let custom = validate.as_ref().map(|validate| {
            quote! {
                (#validate)(&self.#ident).map_err(issue)?;
            }
        });
        if has_bounds || custom.is_some() {
            validators.push(quote! {
                {
                    let issue = |reason| crate::config::ValidationIssue::new(#section, #field_name, reason);
                    #finite
                    #min_check
                    #max_check
                    #custom
                }
            });
        }
        let docs = field
            .attrs
            .iter()
            .filter_map(|attr| {
                let Meta::NameValue(doc) = &attr.meta else {
                    return None;
                };
                let Expr::Lit(expr) = &doc.value else {
                    return None;
                };
                let Lit::Str(text) = &expr.lit else {
                    return None;
                };
                doc.path
                    .is_ident("doc")
                    .then(|| text.value().trim().to_owned())
            })
            .collect::<Vec<_>>();
        let description = docs.join("\n");
        let brief = description
            .split("\n\n")
            .next()
            .unwrap_or_default()
            .replace('\n', " ");
        let command = if exposed {
            let command = command.map_or_else(
                || {
                    format!(
                        "{}-{}",
                        section.value().replace('_', "-"),
                        field_name.replace('_', "-")
                    )
                },
                |value| value.value(),
            );
            if command.is_empty()
                || command == "defaults"
                || command == "help"
                || !command
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !names.insert(command.clone())
            {
                return Err(syn::Error::new(
                    ident.span(),
                    "invalid or duplicate CLI command",
                ));
            }
            quote!(Some(crate::config::CliField { name: #command, parse: crate::config::parse_cli::<#ty> }))
        } else {
            quote!(None)
        };
        let range = match (&min, &max) {
            (Some(min), Some(max)) => {
                quote!(Some(concat!(stringify!(#min), "–", stringify!(#max))))
            }
            (Some(min), None) => quote!(Some(concat!("≥ ", stringify!(#min)))),
            (None, Some(max)) => quote!(Some(concat!("≤ ", stringify!(#max)))),
            (None, None) => quote!(None),
        };
        specs.push(quote!(crate::config::Field {
            section: #section, key: #field_name, brief: #brief, description: #description,
            cli: #command, range: #range,
        }));
    }
    Ok(quote! {
        impl Default for #name {
            fn default() -> Self {
                Self { #(#defaults,)* }
            }
        }

        impl #name {
            pub(crate) const SECTION: &'static str = #section;

            pub(crate) const FIELDS: &'static [crate::config::Field] = &[#(#specs,)*];

            pub(crate) fn validate_fields(&self) -> Result<(), crate::config::ValidationIssue> {
                #(#validators)*
                Ok(())
            }
        }
    })
}

/// 提取可在编译期检查的数值边界。
fn literal_number(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::Lit(expr) => match &expr.lit {
            Lit::Float(value) => value.base10_parse().ok(),
            Lit::Int(value) => value.base10_parse().ok(),
            _ => None,
        },
        Expr::Unary(expr) if matches!(expr.op, syn::UnOp::Neg(_)) => {
            literal_number(&expr.expr).map(|value| -value)
        }
        _ => None,
    }
}

/// 由根字段类型收集各表规则，校验外部名称并生成查询入口。
pub(super) fn expand_root(input: DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(
            name.span(),
            "expected the root config struct",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new(
            data.fields.span(),
            "expected named config sections",
        ));
    };
    let identifiers = fields
        .named
        .iter()
        .map(|field| field.ident.as_ref().expect("named field"));
    let validators = identifiers.clone();
    let names = identifiers.map(ToString::to_string);
    let types = fields.named.iter().map(|field| &field.ty);
    let sections = types.clone();
    Ok(quote! {
        const _: () = {
            #(
                assert!(crate::config::matches_section(#names, <#types>::SECTION),
                    "config section name must match its root field");
            )*
        };

        impl #name {
            pub(crate) fn fields() -> impl Iterator<Item = &'static crate::config::Field> {
                [#(<#sections>::FIELDS),*].into_iter().flatten()
            }

            fn validate_sections(&self) -> Result<(), crate::config::ValidationIssue> {
                #(self.#validators.validate_fields()?;)*
                Ok(())
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_reversed_range() {
        let input = syn::parse_quote! {
            #[config(section = "terminal")]
            struct Terminal {
                #[config(min = 72.0, max = 6.0)]
                font_size: f32,
            }
        };
        assert!(expand(input).unwrap_err().to_string().contains("max must"));
    }
}
