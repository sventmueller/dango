//! The checks that keep the code's shape (E98): no Rust file over a thousand lines, fewer and fewer over eight hundred,
//! models and state machines of panels and tabs that know nothing of AppKit, models that keep their fields to
//! themselves, and a self-test whose code only shrinks. A model is a `model.rs` or lies in a `model` folder, a state
//! machine is a `flow.rs` or lies in a `flow` folder (E525); the machine's states and events are plain data, so only the
//! models' public fields count. Both are read as syntax trees (`crate::source`), so comments, strings and unit tests do not
//! count. It also runs the ratchets on the shape of types (`crate::shape`) and on unused dependencies (`crate::deps`),
//! and the gate of the shared crates (`crate::shared`).

use proc_macro2::{TokenStream, TokenTree};

use crate::root;
use crate::source::{Build, Cx, Hooks, Source, Workspace, line, walk};

/// The most lines a Rust file may have.
pub(crate) const MAX_LINES: usize = 1000;

/// The lines past which a Rust file counts as long: it should be split before it reaches `MAX_LINES`.
const SOFT_MAX_LINES: usize = 800;

/// How many Rust files have more than `SOFT_MAX_LINES`, a ratchet held exactly like `MODEL_PUB_FIELDS`.
const LONG_FILES: usize = 39;

/// The public fields the models hold, a ratchet held exactly: a state whose fields anyone may set keeps its rules only
/// as long as every caller follows them, so models hand out methods for their changes instead.
const MODEL_PUB_FIELDS: usize = 392;

/// The lines of the self-test's code: the app's scenarios under `src/selftest`, their surface `src/probe.rs` and every
/// `selftest_probe` module of the app and the crates, a ratchet held exactly like `MODEL_PUB_FIELDS`. A check of logic
/// alone belongs in a unit test beside the code, which runs in a fraction of the time and needs no window.
const SELFTEST_LINES: usize = 77226;

pub(crate) fn check() -> Result<(), String> {
    let root = root();
    let ws = Workspace::load(&root, &[""])?;
    let (summary, mut problems) = review(&ws);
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
    let (wide, shape) = crate::shape::check(&files);
    problems.extend(shape);
    let metadata = crate::deps::metadata()?;
    let (unused, deps) = crate::deps::check(&metadata)?;
    problems.extend(deps);
    let (shared, gate) = crate::shared::review(&crate::shared::members(&metadata, &root), &ws);
    problems.extend(gate);
    if problems.is_empty() {
        println!(
            "{summary}; no modules in cycles, {wide} types over {} methods or {} fields and {unused} unused dependencies, all known; \
             {shared} shared crates free of the product",
            crate::shape::MOST_METHODS,
            crate::shape::MOST_FIELDS
        );
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// The summary of `ws` and what is wrong with it.
fn review(ws: &Workspace) -> (String, Vec<String>) {
    let mut problems = Vec::new();
    let mut pub_fields = 0;
    let mut long = 0;
    let mut selftest = 0;
    for source in &ws.files {
        problems.extend(too_long(source));
        let lines = source.text.lines().count();
        if lines > SOFT_MAX_LINES {
            long += 1;
        }
        if is_selftest(&source.relative) {
            selftest += lines;
        }
        let counts_fields = is_named(&source.relative, "model");
        if counts_fields || is_named(&source.relative, "flow") {
            let mut model = Model::default();
            walk(source, None, &mut model);
            problems.extend(model.objc2);
            if counts_fields {
                pub_fields += model.pub_fields;
            }
        }
    }
    problems.extend(ratchet(pub_fields, MODEL_PUB_FIELDS));
    problems.extend(long_files(long, LONG_FILES));
    problems.extend(selftest_lines(selftest, SELFTEST_LINES));
    let summary = format!(
        "{} Rust files, none over {MAX_LINES} lines and {long} over {SOFT_MAX_LINES}; no model or flow that uses objc2, \
         {pub_fields} public fields in the models; {selftest} lines of self-test code",
        ws.files.len()
    );
    (summary, problems)
}

/// The ratchet on the models' public fields: more is a regression, fewer must lower the constant to the count.
fn ratchet(pub_fields: usize, limit: usize) -> Option<String> {
    match pub_fields.cmp(&limit) {
        std::cmp::Ordering::Greater => Some(format!(
            "the models have {pub_fields} public fields, more than {limit}; change them through methods"
        )),
        std::cmp::Ordering::Less => Some(format!(
            "the models have {pub_fields} public fields, fewer than {limit}: lower MODEL_PUB_FIELDS in \
             xtask/src/structure.rs to {pub_fields}, so the count cannot rise again"
        )),
        std::cmp::Ordering::Equal => None,
    }
}

/// The ratchet on the files over `SOFT_MAX_LINES`: more is a regression, fewer must lower the constant to the count.
fn long_files(long: usize, limit: usize) -> Option<String> {
    match long.cmp(&limit) {
        std::cmp::Ordering::Greater => Some(format!(
            "{long} Rust files have more than {SOFT_MAX_LINES} lines, more than {limit}; split the one that grew along \
             its seams"
        )),
        std::cmp::Ordering::Less => Some(format!(
            "{long} Rust files have more than {SOFT_MAX_LINES} lines, fewer than {limit}: lower LONG_FILES in \
             xtask/src/structure.rs to {long}, so the count cannot rise again"
        )),
        std::cmp::Ordering::Equal => None,
    }
}

/// The ratchet on the lines of self-test code: more is a regression, fewer must lower the constant to the count.
fn selftest_lines(lines: usize, limit: usize) -> Option<String> {
    match lines.cmp(&limit) {
        std::cmp::Ordering::Greater => Some(format!(
            "the self-test has {lines} lines of code, more than {limit}; test logic in unit tests beside the code, and \
             share helpers through src/selftest/helpers.rs and probes through crate::probe"
        )),
        std::cmp::Ordering::Less => Some(format!(
            "the self-test has {lines} lines of code, fewer than {limit}: lower SELFTEST_LINES in \
             xtask/src/structure.rs to {lines}, so the count cannot rise again"
        )),
        std::cmp::Ordering::Equal => None,
    }
}

/// Whether the file at `relative` is self-test code: a scenario of the app, the app's probe surface or a
/// `selftest_probe` module of the app or a crate, a file of that name or one in a folder of that name.
fn is_selftest(relative: &str) -> bool {
    let scenario = relative == "src/selftest.rs" || relative.starts_with("src/selftest/") || relative == "src/probe.rs";
    let probe = (relative.starts_with("src/") || relative.starts_with("crates/"))
        && relative
            .split('/')
            .any(|part| part == "selftest_probe" || part == "selftest_probe.rs");
    scenario || probe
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

/// What a model or flow file holds that the rules count.
#[derive(Default)]
struct Model {
    objc2: Vec<String>,
    pub_fields: usize,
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

    fn field(&mut self, cx: &Cx, field: &syn::Field) {
        if cx.build() != Build::Test && matches!(field.vis, syn::Visibility::Public(_)) {
            self.pub_fields += 1;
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
            .1
            .into_iter()
            .filter(|p| {
                !p.starts_with("the models have")
                    && !p.contains("Rust files have more than")
                    && !p.starts_with("the self-test has")
            })
            .collect()
    }

    fn pub_fields(code: &str) -> usize {
        let ws = snippets(&[("src/git_panel/model.rs", code)]);
        let mut model = Model::default();
        walk(&ws.files[0], None, &mut model);
        model.pub_fields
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
    fn objc2_in_a_panels_state_machine_fails_while_its_public_fields_do_not_count() {
        let code = "use objc2_app_kit::NSView;\npub struct Asked { pub id: u64 }\n";
        assert_eq!(problems("crates/ide-ui-x/src/panel/flow.rs", code).len(), 1);
        assert_eq!(problems("crates/ide-ui-x/src/panel/flow/steps.rs", code).len(), 1);
        assert!(problems("crates/ide-ui-x/src/panel/workflow.rs", code).is_empty());
        let fields = |path: &str| {
            review(&snippets(&[(path, code)]))
                .0
                .contains("1 public fields in the models")
        };
        assert!(fields("src/panel/model.rs"));
        assert!(!fields("src/panel/flow.rs"));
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
    fn public_fields_are_counted_but_not_functions_paths_or_tests() {
        let text = "struct A {\n    pub name: String,\n    pub(crate) kept: u8,\n    hidden: u8,\n}\n\
                    pub fn f() {}\npub use a::b;\n#[cfg(test)]\nmod tests {\n    struct T { pub x: u8 }\n}\n\
                    struct After {\n    pub\n    split: u8,\n}\nstruct Pair(pub u8, u8);\n";
        assert_eq!(pub_fields(text), 3);
    }

    #[test]
    fn the_long_files_ratchet_fails_both_ways_with_the_value_to_put_in() {
        assert_eq!(long_files(5, 5), None);
        assert!(long_files(6, 5).unwrap().contains("more than 5"));
        assert!(
            long_files(4, 5)
                .unwrap()
                .contains("lower LONG_FILES in xtask/src/structure.rs to 4")
        );
    }

    #[test]
    fn a_file_counts_as_long_past_the_soft_limit_only() {
        let at = "\n".repeat(SOFT_MAX_LINES);
        let past = "\n".repeat(SOFT_MAX_LINES + 1);
        let found = review(&snippets(&[("src/a.rs", at.as_str()), ("src/b.rs", past.as_str())]));
        assert!(found.0.contains("1 over 800"), "{}", found.0);
    }

    #[test]
    fn the_selftest_ratchet_fails_both_ways_with_the_value_to_put_in() {
        assert_eq!(selftest_lines(5, 5), None);
        assert!(selftest_lines(6, 5).unwrap().contains("more than 5"));
        assert!(
            selftest_lines(4, 5)
                .unwrap()
                .contains("lower SELFTEST_LINES in xtask/src/structure.rs to 4")
        );
    }

    #[test]
    fn scenarios_and_probe_modules_count_as_selftest_code() {
        for selftest in [
            "src/selftest.rs",
            "src/selftest/tabs.rs",
            "src/probe.rs",
            "src/window/selftest_probe.rs",
            "src/window/search/selftest_probe/selftest.rs",
            "crates/ide-ui-lsp/src/selftest_probe/probe.rs",
        ] {
            assert!(is_selftest(selftest), "{selftest}");
        }
        for other in [
            "src/window/mod.rs",
            "src/selftest_runner.rs",
            "crates/ide-ui-lsp/src/probe.rs",
            "xtask/src/selftest/run.rs",
            "xtask/src/selftest_probe.rs",
        ] {
            assert!(!is_selftest(other), "{other}");
        }
        let found = review(&snippets(&[
            ("src/selftest/a.rs", "fn a() {}\nfn b() {}\n"),
            ("crates/ide-ui-x/src/selftest_probe.rs", "fn c() {}\n"),
            ("src/a.rs", "fn d() {}\n"),
        ]));
        assert!(found.0.contains("3 lines of self-test code"), "{}", found.0);
    }

    #[test]
    fn the_field_ratchet_fails_both_ways_with_the_value_to_put_in() {
        assert_eq!(ratchet(5, 5), None);
        assert!(ratchet(6, 5).unwrap().contains("more than 5"));
        assert!(
            ratchet(4, 5)
                .unwrap()
                .contains("lower MODEL_PUB_FIELDS in xtask/src/structure.rs to 4")
        );
    }

    #[test]
    fn the_code_as_it_is_passes() {
        check().unwrap();
    }
}
