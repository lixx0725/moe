//! Moe 配置和动作目录的编译期生成入口。

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

mod action;
mod config;

/// 从业务字段生成默认值、校验与 CLI 描述。
#[proc_macro_derive(ConfigSection, attributes(config))]
pub fn config_section(input: TokenStream) -> TokenStream {
    config::expand(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// 从有类型的动作声明生成统一目录。
#[proc_macro_derive(ActionCatalog, attributes(moe_action))]
pub fn action_catalog(input: TokenStream) -> TokenStream {
    action::expand(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// 汇总应用配置的表声明并校验表名一致。
#[proc_macro_derive(Config)]
pub fn config(input: TokenStream) -> TokenStream {
    config::expand_root(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
