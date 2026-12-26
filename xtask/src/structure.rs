//! The checks that keep the code's shape (E98): no Rust file over a thousand lines, and models and state machines of
//! panels and tabs that know nothing of AppKit. A model is a `model.rs` or lies in a `model` folder, a state machine is a
//! `flow.rs` or lies in a `flow` folder (E525); both are read as syntax trees (`crate::source`), so comments, strings and
//! unit tests do not count. `check` also runs the bounds on the size of types (`crate::shape`), the search for modules in
//! cycles (`crate::cycles`) and for unused dependencies (`crate::deps`), and the gate of the shared crates
//! (`crate::shared`).

use proc_macro2::{TokenStream, TokenTree};

use crate::root;
use crate::source::{Cx, Hooks, Source, Workspace, line, walk};

pub(crate) const MAX_LINES: usize = 1000;

pub(crate) fn check() -> Result<(), String> {
    let root = root();
    let ws = Workspace::load(&root, &[""])?;
    let mut problems = review(&ws);
    let files: Vec<&Source> = ws
        .files
        .iter()
        .filter(|s| {
            ["src/", "crates/", "xtask/"]
                .iter()
                .any(|top| s.relative.starts_with(top))
        })
        .collect();
    problems.extend(crate::cycles::check(&ws));
    problems.extend(crate::shape::check(&files));
    let metadata = crate::deps::metadata()?;
    let (unused, deps) = crate::deps::check(&metadata)?;
    problems.extend(deps);
    let (shared, gate) = crate::shared::review(&crate::shared::members(&metadata, &root), &ws);
    problems.extend(gate);
    if problems.is_empty() {
        println!(
            "{} Rust files, none over {MAX_LINES} lines; no model or flow that uses objc2, no modules in cycles, no type \
             over {} methods or {} fields, {unused} unused dependencies, all known; {shared} shared crates free of the \
             product",
            ws.files.len(),
            crate::shape::MOST_METHODS,
            crate::shape::MOST_FIELDS
        );
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// What is wrong with the files of `ws`, each read alone.
fn review(ws: &Workspace) -> Vec<String> {
    let mut problems = Vec::new();
    for source in &ws.files {
        problems.extend(too_long(source));
        if is_named(&source.relative, "model") || is_named(&source.relative, "flow") {
            let mut model = Model::default();
            walk(source, None, &mut model);
            problems.extend(model.objc2);
        }
    }
    problems
}

fn too_long(source: &Source) -> Option<String> {
    let lines = source.text.lines().count();
    (lines > MAX_LINES).then(|| {
        format!(
            "{}: {lines} lines, more than {MAX_LINES}; split it along its seams",
            source.relative
        )
    })
}

/// Where a model or flow file uses objc2.
#[derive(Default)]
struct Model {
    objc2: Vec<String>,
}

impl Model {
    fn uses_objc2(&mut self, cx: &Cx, at: usize) {
        let problem = format!(
            "{}:{at}: a model or flow uses objc2; AppKit belongs in the panel's view or controller",
            cx.source.relative
        );
        if !self.objc2.contains(&problem) {
            self.objc2.push(problem);
        }
    }
}

impl Hooks for Model {
    fn item(&mut self, cx: &Cx, item: &syn::Item) {
        match item {
            syn::Item::Use(declaration) => {
                if let Some(at) = objc2_in_use(&declaration.tree) {
                    self.uses_objc2(cx, at);
                }
            }
            syn::Item::ExternCrate(declaration) if is_objc2(&declaration.ident) => {
                self.uses_objc2(cx, line(declaration.ident.span()));
            }
            _ => {}
        }
    }

    fn path(&mut self, cx: &Cx, path: &syn::Path) {
        if let Some(first) = path.segments.first()
            && is_objc2(&first.ident)
        {
            self.uses_objc2(cx, line(first.ident.span()));
        }
    }

    fn mac(&mut self, cx: &Cx, mac: &syn::Macro) {
        if let Some(at) = objc2_in_tokens(mac.tokens.clone()) {
            self.uses_objc2(cx, at);
        }
    }
}

/// Whether `ident` names objc2 or one of its framework crates, such as `objc2_app_kit`.
fn is_objc2(ident: &syn::Ident) -> bool {
    let name = ident.to_string();
    name == "objc2" || name.starts_with("objc2_")
}

fn objc2_in_use(tree: &syn::UseTree) -> Option<usize> {
    match tree {
        syn::UseTree::Path(path) => is_objc2(&path.ident).then(|| line(path.ident.span())),
        syn::UseTree::Name(name) => is_objc2(&name.ident).then(|| line(name.ident.span())),
        syn::UseTree::Rename(rename) => is_objc2(&rename.ident).then(|| line(rename.ident.span())),
        syn::UseTree::Group(group) => group.items.iter().find_map(objc2_in_use),
        syn::UseTree::Glob(_) => None,
    }
}

/// The line of the first objc2 path in tokens a macro does not let the walk read as Rust, such as `msg_send!`'s.
fn objc2_in_tokens(tokens: TokenStream) -> Option<usize> {
    tokens.into_iter().find_map(|token| match token {
        TokenTree::Ident(ident) if ident == "objc2" || ident.to_string().starts_with("objc2_") => {
            Some(line(ident.span()))
        }
        TokenTree::Group(group) => objc2_in_tokens(group.stream()),
        _ => None,
    })
}

/// Whether the file at `relative` is the module `name`: `<name>.rs` or a file in a folder of that name.
fn is_named(relative: &str, name: &str) -> bool {
    let mut parts = relative.rsplit('/');
    let file = parts.next().unwrap_or_default();
    file.strip_suffix(".rs") == Some(name) || parts.any(|folder| folder == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn problems(path: &str, code: &str) -> Vec<String> {
        review(&snippets(&[(path, code)]))
    }

    #[test]
    fn a_long_file_fails() {
        let text = "fn a() {}\n".repeat(MAX_LINES + 1);
        assert_eq!(problems("src/a.rs", &text).len(), 1);
        assert!(problems("src/a.rs", &"\n".repeat(MAX_LINES)).is_empty());
    }

    #[test]
    fn objc2_in_a_model_fails_but_not_in_a_comment_a_text_or_elsewhere() {
        let code = "use objc2::rc::Retained;\n";
        assert_eq!(problems("src/git_panel/model.rs", code).len(), 1);
        assert_eq!(problems("src/agent/model/rows.rs", code).len(), 1);
        assert!(problems("src/agent/view.rs", code).is_empty());
        assert!(
            problems(
                "src/git_panel/model.rs",
                "// no objc2 here\nconst S: &str = \"objc2\";\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn objc2_in_a_panels_state_machine_fails() {
        let code = "use objc2_app_kit::NSView;\n";
        assert_eq!(problems("crates/ide-ui-x/src/panel/flow.rs", code).len(), 1);
        assert_eq!(problems("crates/ide-ui-x/src/panel/flow/steps.rs", code).len(), 1);
        assert!(problems("crates/ide-ui-x/src/panel/workflow.rs", code).is_empty());
    }

    #[test]
    fn objc2_counts_however_the_model_names_it() {
        for code in [
            "use {std::rc::Rc, objc2_app_kit::NSView};\n",
            "fn f() -> objc2::rc::Retained<V> { todo!() }\n",
            "fn f() { let v = msg_send![objc2::class!(NSView), new]; }\n",
            "use objc2 as appkit;\n",
        ] {
            assert_eq!(problems("src/git_panel/model.rs", code).len(), 1, "{code}");
        }
    }

    #[test]
    fn the_code_as_it_is_passes() {
        check().unwrap();
    }
}
