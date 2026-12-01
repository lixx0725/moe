//! 将动作元数据和构造表达式放回动作类型旁。

use proc_macro2::TokenStream;
use quote::quote;
use std::collections::BTreeSet;
use syn::{Attribute, Data, DeriveInput, Expr, Fields, LitStr, Result, spanned::Spanned};

/// 动作组默认值与单条键表入口共用的参数。
#[derive(Default)]
struct Spec {
    /// 对外的稳定动作名。
    id: Option<LitStr>,
    /// 路由区域表达式。
    scope: Option<Expr>,
    /// 局部生效条件。
    condition: Option<Expr>,
    /// 用户配置覆盖权限。
    binding: Option<Expr>,
    /// 有参数动作的构造表达式。
    value: Option<Expr>,
}

impl Spec {
    fn parse(attr: &Attribute) -> Result<Self> {
        let mut spec = Self::default();
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("id") && spec.id.is_none() {
                spec.id = Some(meta.value()?.parse()?);
                return Ok(());
            }
            let argument = if meta.path.is_ident("scope") {
                &mut spec.scope
            } else if meta.path.is_ident("when") {
                &mut spec.condition
            } else if meta.path.is_ident("binding") {
                &mut spec.binding
            } else if meta.path.is_ident("value") {
                &mut spec.value
            } else {
                return Err(meta.error("unknown or duplicate action argument"));
            };
            if argument.is_some() {
                return Err(meta.error("duplicate action argument"));
            }
            *argument = Some(meta.value()?.parse()?);
            Ok(())
        })?;
        Ok(spec)
    }
}

pub(super) fn expand(input: DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let attributes = |attrs: &[Attribute]| {
        attrs
            .iter()
            .filter(|attr| attr.path().is_ident("moe_action"))
            .map(Spec::parse)
            .collect::<Result<Vec<_>>>()
    };
    let mut group = attributes(&input.attrs)?;
    let mut entries = Vec::new();
    let mut ids = BTreeSet::new();
    let mut register = |group: &Spec, entry: Spec, unit: Option<TokenStream>| -> Result<()> {
        let id = entry
            .id
            .ok_or_else(|| syn::Error::new(name.span(), "missing action ID"))?;
        let value = id.value();
        if !value.contains('.')
            || value.split('.').any(|part| {
                part.is_empty()
                    || !part.as_bytes()[0].is_ascii_lowercase()
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
            || !ids.insert(value)
        {
            return Err(syn::Error::new(id.span(), "invalid or duplicate action ID"));
        }
        let missing = |key| syn::Error::new(id.span(), format!("missing action {key}"));
        let scope = entry
            .scope
            .as_ref()
            .or(group.scope.as_ref())
            .ok_or_else(|| missing("scope"))?;
        let condition = entry
            .condition
            .as_ref()
            .or(group.condition.as_ref())
            .ok_or_else(|| missing("when"))?;
        let binding = entry
            .binding
            .as_ref()
            .or(group.binding.as_ref())
            .ok_or_else(|| missing("binding"))?;
        let value = entry
            .value
            .map(|expr| quote!(#expr))
            .or(unit)
            .ok_or_else(|| missing("value"))?;
        entries.push(quote! {
            super::ActionSpec {
                id: #id, scope: #scope, condition: #condition, policy: #binding,
                create: || Box::new(#value),
            }
        });
        Ok(())
    };
    match &input.data {
        Data::Enum(data) => {
            if group.len() != 1 || group[0].id.is_some() || group[0].value.is_some() {
                return Err(syn::Error::new(
                    name.span(),
                    "expected one action group with defaults",
                ));
            }
            for variant in &data.variants {
                let entries = attributes(&variant.attrs)?;
                if entries.is_empty() {
                    return Err(syn::Error::new(variant.span(), "missing moe_action"));
                }
                let variant_name = &variant.ident;
                for entry in entries {
                    register(
                        &group[0],
                        entry,
                        matches!(variant.fields, Fields::Unit).then(|| quote!(Self::#variant_name)),
                    )?;
                }
            }
        }
        Data::Struct(data) if group.len() == 1 => {
            register(
                &Spec::default(),
                group.remove(0),
                matches!(data.fields, Fields::Unit).then(|| quote!(Self)),
            )?;
        }
        _ => {
            return Err(syn::Error::new(
                name.span(),
                "expected an action enum or struct",
            ));
        }
    }
    Ok(quote! {
        impl #name {
            pub(super) const CATALOG: &'static [super::ActionSpec] = &[#(#entries,)*];
        }
    })
}
