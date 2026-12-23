//! The items an invocation of `ide_ui_common::host_slot!` declares, so that the checks see a UI crate's `HOST` and
//! the functions that hand it out as if they were written out.

use proc_macro2::{Span, TokenStream};
use syn::parse::{Parse, ParseStream};
use syn::{Attribute, Ident, LitStr, Token, Visibility, parenthesized, parse_quote_spanned};

pub(super) const NAME: &str = "host_slot";

struct Slot {
    install_attrs: Vec<Attribute>,
    install_vis: Visibility,
    install: Ident,
    host: syn::Path,
    getter: Option<Getter>,
}

struct Getter {
    attrs: Vec<Attribute>,
    vis: Visibility,
    name: Ident,
    missing: LitStr,
}

impl Parse for Slot {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let install_attrs = input.call(Attribute::parse_outer)?;
        let install_vis = input.parse()?;
        input.parse::<Token![fn]>()?;
        let install = input.parse()?;
        let inner;
        parenthesized!(inner in input);
        let host = inner.parse()?;
        input.parse::<Token![;]>()?;
        let getter = if input.is_empty() {
            None
        } else {
            let attrs = input.call(Attribute::parse_outer)?;
            let vis = input.parse()?;
            input.parse::<Token![fn]>()?;
            let name = input.parse()?;
            let _empty;
            parenthesized!(_empty in input);
            let expects: Ident = input.parse()?;
            if expects != "expects" {
                return Err(syn::Error::new(expects.span(), "expected `expects`"));
            }
            let missing = input.parse()?;
            input.parse::<Token![;]>()?;
            Some(Getter {
                attrs,
                vis,
                name,
                missing,
            })
        };
        Ok(Slot {
            install_attrs,
            install_vis,
            install,
            host,
            getter,
        })
    }
}

/// The items the invocation with the body `tokens` at `span` declares, as crates/ide-ui-common/src/host_slot.rs
/// generates them.
pub(super) fn expand(tokens: TokenStream, span: Span) -> syn::Result<syn::File> {
    let Slot {
        install_attrs,
        install_vis,
        install,
        host,
        getter,
    } = syn::parse2(tokens)?;
    let mut items: Vec<syn::Item> = vec![
        parse_quote_spanned! {span=>
            static HOST: ::std::sync::OnceLock<&'static (dyn #host + Sync)> = ::std::sync::OnceLock::new();
        },
        parse_quote_spanned! {span=>
            #(#install_attrs)*
            #install_vis fn #install(host: &'static (dyn #host + Sync)) {
                let _ = HOST.set(host);
            }
        },
    ];
    if let Some(Getter {
        attrs,
        vis,
        name,
        missing,
    }) = getter
    {
        items.push(parse_quote_spanned! {span=>
            #(#attrs)*
            #vis fn #name() -> &'static (dyn #host + Sync) {
                ::ide_ui_common::installed_host(&HOST, #missing)
            }
        });
    }
    let mut file = syn::parse2::<syn::File>(TokenStream::new())?;
    file.items = items;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invocation_declares_the_static_and_both_functions() {
        let tokens: TokenStream = "/// Installs.\npub fn install(Host);\npub(crate) fn host() expects \"missing\";"
            .parse()
            .unwrap_or_default();
        let file = expand(tokens, Span::call_site()).map_err(|e| e.to_string());
        let names: Vec<String> = file
            .iter()
            .flat_map(|file| &file.items)
            .filter_map(|item| match item {
                syn::Item::Static(item) => Some(item.ident.to_string()),
                syn::Item::Fn(item) => Some(item.sig.ident.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["HOST", "install", "host"]);
    }

    #[test]
    fn the_getter_is_optional() {
        let tokens: TokenStream = "pub fn install(Host);".parse().unwrap_or_default();
        assert_eq!(
            expand(tokens, Span::call_site()).map(|file| file.items.len()).ok(),
            Some(2)
        );
    }
}
