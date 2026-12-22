//! The shape of types, taken over from Tapa's xtask (F19 in docs/phase-15.md): the line cap of files can be met by
//! spreading one type's `impl` over many files, so the methods of a type are counted over its whole crate, and the
//! fields of a struct are counted too. Methods inside `define_class!` stay out of the count, as AppKit needs them on
//! the class itself. Both are read from the syntax tree (`crate::source`), so strings and comments do not count. The
//! types over the bounds when the rule came over are a ratchet in `KNOWN`.

use std::collections::BTreeMap;

use syn::{Fields, ImplItem, Item, Type, TypeParamBound};

use crate::source::{Cx, Hooks, Source, line, name, walk};

/// The most inherent methods a type may have within its crate.
pub(crate) const MOST_METHODS: usize = 100;

/// The most named fields a struct may have.
pub(crate) const MOST_FIELDS: usize = 30;

/// What a bound limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Methods,
    Fields,
}

/// The types over a bound when the rule came over, by crate, type and what it counts, with the count then; a
/// ratchet held exactly like `MODEL_PUB_FIELDS`: a count may only fall, and an entry goes once its type keeps the
/// bound.
const KNOWN: &[(&str, &str, Kind, usize)] = &[
    ("ide-git", "Repository", Kind::Methods, 101),
    ("ide-ui-debug", "DebugPanel", Kind::Methods, 107),
    ("ide-leitstand", "Leitstand", Kind::Methods, 112),
    ("ide-ui-terminal", "TerminalView", Kind::Methods, 102),
];

/// A type over one of the bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Breach {
    pub(crate) krate: String,
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) count: usize,
    /// Where it was found, for the report: the crate, or the file and line of the struct.
    pub(crate) at: String,
}

/// The crate the file at `relative` belongs to: the folder below `crates/`, else the top folder (`src` for the app).
pub(crate) fn crate_of(relative: &str) -> String {
    let mut parts = relative.split('/');
    match parts.next() {
        Some("crates") => parts.next().unwrap_or("crates").to_string(),
        Some(first) => first.to_string(),
        None => String::new(),
    }
}

/// The inherent methods per type and the structs over `MOST_FIELDS` of one file.
#[derive(Default)]
struct Shape {
    methods: BTreeMap<String, usize>,
    /// Each struct over `MOST_FIELDS` with its field count and the line of its name.
    wide: Vec<(String, usize, usize)>,
}

impl Hooks for Shape {
    fn item(&mut self, cx: &Cx, item: &Item) {
        if cx.in_macro("define_class") {
            return;
        }
        match item {
            Item::Impl(block) if block.trait_.is_none() => {
                let fns = block
                    .items
                    .iter()
                    .filter(|item| matches!(item, ImplItem::Fn(_)))
                    .count();
                if let (Some(name), 1..) = (type_name(&block.self_ty), fns) {
                    *self.methods.entry(name).or_default() += fns;
                }
            }
            Item::Struct(declared) => {
                if let Fields::Named(fields) = &declared.fields
                    && fields.named.len() > MOST_FIELDS
                {
                    self.wide
                        .push((name(&declared.ident), fields.named.len(), line(declared.ident.span())));
                }
            }
            _ => {}
        }
    }
}

/// The name of the type an `impl` is for, without its path and generics; a trait object goes by its trait.
fn type_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(path) => path.path.segments.last().map(|segment| name(&segment.ident)),
        Type::TraitObject(object) => object.bounds.iter().find_map(|bound| match bound {
            TypeParamBound::Trait(bound) => bound.path.segments.last().map(|segment| name(&segment.ident)),
            _ => None,
        }),
        Type::Group(group) => type_name(&group.elem),
        Type::Paren(paren) => type_name(&paren.elem),
        _ => None,
    }
}

/// The inherent methods per type and the wide structs of `source`, leaving out what `define_class!` encloses.
fn count(source: &Source) -> Shape {
    let mut shape = Shape::default();
    walk(source, None, &mut shape);
    shape
}

/// Every type in `files` (path from the workspace root and content) with more than `MOST_METHODS` inherent methods
/// in its crate or more than `MOST_FIELDS` fields.
pub(crate) fn breaches(files: &[&Source]) -> Vec<Breach> {
    let mut methods: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut breaches = Vec::new();
    for source in files {
        let relative = &source.relative;
        let krate = crate_of(relative);
        let Shape { methods: counted, wide } = count(source);
        for (name, fields, line) in wide {
            breaches.push(Breach {
                krate: krate.clone(),
                name,
                kind: Kind::Fields,
                count: fields,
                at: format!("{relative}:{line}"),
            });
        }
        for (name, n) in counted {
            *methods.entry((krate.clone(), name)).or_default() += n;
        }
    }
    for ((krate, name), n) in methods {
        if n > MOST_METHODS {
            breaches.push(Breach {
                at: krate.clone(),
                krate,
                name,
                kind: Kind::Methods,
                count: n,
            });
        }
    }
    breaches
}

/// What is wrong between the `breaches` found and the `known` ones of the ratchet.
pub(crate) fn review(breaches: &[Breach], known: &[(&str, &str, Kind, usize)]) -> Vec<String> {
    let mut problems = Vec::new();
    for breach in breaches {
        let (what, most) = match breach.kind {
            Kind::Methods => ("inherent methods", MOST_METHODS),
            Kind::Fields => ("fields", MOST_FIELDS),
        };
        let entry = known
            .iter()
            .find(|(krate, name, kind, _)| *krate == breach.krate && *name == breach.name && *kind == breach.kind);
        let Breach { at, name, count, .. } = breach;
        match entry {
            None => problems.push(format!(
                "{at}: {name} has {count} {what}, at most {most}; give its parts types of their own"
            )),
            Some((_, _, _, before)) if count > before => problems.push(format!(
                "{at}: {name} has {count} {what}, more than the {before} it had; move some into a type of its own"
            )),
            Some((_, _, _, before)) if count < before => problems.push(format!(
                "{at}: {name} has {count} {what}, fewer than {before}: lower its entry in KNOWN in xtask/src/shape.rs \
                 to {count}, so the count cannot rise again"
            )),
            Some(_) => {}
        }
    }
    for (krate, name, kind, _) in known {
        let found = breaches
            .iter()
            .any(|b| b.krate == *krate && b.name == *name && b.kind == *kind);
        if !found {
            problems.push(format!(
                "{krate}: {name} keeps its bound now: remove its {kind:?} entry from KNOWN in xtask/src/shape.rs"
            ));
        }
    }
    problems
}

/// The problems of the types in `files` against the ratchet, and how many are known breaches.
pub(crate) fn check(files: &[&Source]) -> (usize, Vec<String>) {
    let breaches = breaches(files);
    (breaches.len(), review(&breaches, KNOWN))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn shape_of(text: &str) -> Shape {
        let ws = snippets(&[("src/a.rs", text)]);
        count(&ws.files[0])
    }

    #[test]
    fn methods_are_counted_over_every_impl_of_a_type_and_not_inside_define_class() {
        let text = "\
define_class!(
    struct View;
    impl View {
        fn drawRect(&self) {}
    }
);

impl View {
    pub(crate) fn a(&self) {}
    pub fn b(&self) {
        fn inner() {}
    }
}

impl<T: Clone> Other<T> {
    const fn c() {}
    pub(super) unsafe fn d() {}
}

impl Display for View {
    fn fmt(&self) {}
}
";
        let methods = shape_of(text).methods;
        assert_eq!(methods.get("View"), Some(&2));
        assert_eq!(methods.get("Other"), Some(&2));
        assert_eq!(methods.len(), 2);
    }

    #[test]
    fn a_multi_line_header_a_path_and_a_closure_bound_name_their_type() {
        let text = "\
impl<T: ?Sized + Eq + Hash> Pool<T>
where
    T: Clone,
{
    fn a(&self) {}
    fn b(&self) {}
}

impl super::Pool<u8> {
    fn c(&self) {}
}

impl<F: FnMut(&str) -> Answer> Fake<F> {
    fn d(&self) {}
}

impl<F> Shell for Fake<F>
where
    F: for<'a> Fn(&'a str),
{
    fn e(&self) {}
}

impl dyn Session {
    fn f(&self) {}
}
";
        let methods = shape_of(text).methods;
        assert_eq!(methods.get("Pool"), Some(&3));
        assert_eq!(methods.get("Fake"), Some(&1));
        assert_eq!(methods.get("Session"), Some(&1));
        assert_eq!(methods.len(), 3);
    }

    #[test]
    fn brackets_in_char_literals_and_raw_strings_do_not_end_define_class() {
        let text = r####"
define_class!(
    struct View;
    impl View {
        fn open(&self) -> char { '{' }
        fn text(&self) -> &str { r#"}"# }
        fn close(&self) -> char { '}' }
    }
);

impl View {
    fn a(&self) {}
}

const CODE: &str = r#"
impl Fake {
    fn b(&self) {}
}
"#;
"####;
        let methods = shape_of(text).methods;
        assert_eq!(methods.get("View"), Some(&1));
        assert_eq!(methods.len(), 1);
    }

    #[test]
    fn a_struct_with_too_many_fields_is_found_and_a_tuple_struct_is_not() {
        let mut text = String::from("pub struct Wide {\n");
        for index in 0..=MOST_FIELDS {
            text.push_str(&format!("    /// Doc: with a colon.\n    pub(crate) f{index}: u8,\n"));
        }
        text.push_str("}\nstruct Narrow {\n    a: u8,\n}\nstruct Tuple(u8);\n");
        assert_eq!(shape_of(&text).wide, [("Wide".to_string(), MOST_FIELDS + 1, 1)]);
    }

    #[test]
    fn a_struct_inside_a_method_is_found() {
        let text = format!(
            "impl Panel {{\n    fn a(&self) {{\n        {}    }}\n}}\n",
            wide(MOST_FIELDS + 1)
        );
        assert_eq!(shape_of(&text).wide, [("Wide".to_string(), MOST_FIELDS + 1, 3)]);
    }

    #[test]
    fn a_crate_is_its_folder_below_crates() {
        assert_eq!(crate_of("crates/ide-ui-git/src/view.rs"), "ide-ui-git");
        assert_eq!(crate_of("src/window/mod.rs"), "src");
        assert_eq!(crate_of("xtask/src/main.rs"), "xtask");
    }

    fn wide(fields: usize) -> String {
        let mut text = String::from("struct Wide {\n");
        for index in 0..fields {
            text.push_str(&format!("    f{index}: u8,\n"));
        }
        text + "}\n"
    }

    fn methods_split_over_files(n: usize) -> Vec<(String, String)> {
        (0..n)
            .map(|index| {
                (
                    format!("crates/ide-x/src/part{index}.rs"),
                    format!("impl Big {{\n    fn m{index}(&self) {{}}\n}}\n"),
                )
            })
            .collect()
    }

    #[test]
    fn methods_add_up_over_the_files_of_a_crate() {
        let files = methods_split_over_files(MOST_METHODS + 1);
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        let ws = snippets(&files);
        let sources: Vec<&Source> = ws.files.iter().collect();
        let found = breaches(&sources);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].krate.as_str(), found[0].name.as_str()), ("ide-x", "Big"));
        assert_eq!((found[0].kind, found[0].count), (Kind::Methods, MOST_METHODS + 1));
        assert!(breaches(&sources[1..]).is_empty());
    }

    #[test]
    fn the_ratchet_holds_known_breaches_exactly_and_fails_both_ways() {
        let text = wide(MOST_FIELDS + 2);
        let ws = snippets(&[("src/a.rs", text.as_str())]);
        let found = breaches(&[&ws.files[0]]);
        let new = review(&found, &[]);
        assert!(
            new[0].starts_with("src/a.rs:1: Wide has 32 fields, at most 30"),
            "{new:?}"
        );
        assert!(review(&found, &[("src", "Wide", Kind::Fields, 32)]).is_empty());
        let rose = review(&found, &[("src", "Wide", Kind::Fields, 31)]);
        assert!(rose[0].contains("more than the 31 it had"), "{rose:?}");
        let fell = review(&found, &[("src", "Wide", Kind::Fields, 33)]);
        assert!(
            fell[0].contains("lower its entry in KNOWN in xtask/src/shape.rs to 32"),
            "{fell:?}"
        );
        let gone = review(&[], &[("src", "Wide", Kind::Fields, 32)]);
        assert!(gone[0].contains("remove its Fields entry"), "{gone:?}");
    }
}
