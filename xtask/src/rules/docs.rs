//! The blanket exceptions from `missing_docs`: an `expect(missing_docs)`, plain or under `cfg_attr`, spares a whole
//! item and all it holds from the documentation the workspace asks of exported items, so their number is a ratchet.

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};

use crate::source::Workspace;

/// How many `expect(missing_docs)` attributes `ws` holds.
pub(super) fn count(ws: &Workspace) -> usize {
    let mut counter = Counter(0);
    for source in &ws.files {
        counter.visit_file(&source.syntax);
    }
    counter.0
}

struct Counter(usize);

impl<'ast> Visit<'ast> for Counter {
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        let path = attribute.path();
        let tokens = match &attribute.meta {
            syn::Meta::List(list) => list.tokens.clone(),
            _ => TokenStream::new(),
        };
        if path.is_ident("expect") && names_missing_docs(tokens.clone()) {
            self.0 += 1;
        } else if path.is_ident("cfg_attr") {
            self.0 += expectations_in(tokens);
        }
        visit::visit_attribute(self, attribute);
    }
}

/// Whether the arguments of an `expect` name `missing_docs`.
fn names_missing_docs(tokens: TokenStream) -> bool {
    tokens
        .into_iter()
        .any(|token| matches!(token, TokenTree::Ident(ident) if ident == "missing_docs"))
}

/// The `expect(missing_docs …)` in the tokens of a `cfg_attr`.
fn expectations_in(tokens: TokenStream) -> usize {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    tokens
        .windows(2)
        .filter(|pair| match pair {
            [TokenTree::Ident(ident), TokenTree::Group(group)] => {
                ident == "expect" && names_missing_docs(group.stream())
            }
            _ => false,
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    #[test]
    fn plain_and_conditional_expectations_count_but_not_text_or_other_lints() {
        let code = "#![expect(missing_docs, reason = \"a\")]\n#[expect(missing_docs, reason = \"b\")]\npub struct A;\n\
                    #[cfg_attr(test, expect(missing_docs, reason = \"c\"))]\npub struct B;\n\
                    #[expect(dead_code, reason = \"missing_docs\")]\nfn c() {}\n#[allow(missing_docs)]\npub fn d() {}\n\
                    // #[expect(missing_docs)]\nconst E: &str = \"#[expect(missing_docs)]\";\n\
                    impl A {\n    #[expect(missing_docs, reason = \"f\")]\n    pub fn f() {}\n}\n";
        assert_eq!(count(&snippets(&[("crates/ide-x/src/lib.rs", code)])), 4);
    }
}
