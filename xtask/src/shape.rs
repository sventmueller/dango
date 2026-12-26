//! The emergency brake on the size of types (E523), taken over from Tapa's xtask (F19 in docs/phase-15.md): a type may
//! not pass a number of methods, counted over its whole crate, nor a struct a number of fields. Both only stop a type
//! that has long been too large; keeping the bound says nothing about its design, which `crate::cycles` measures and
//! a split by responsibility improves. Methods inside `define_class!` stay out of the count, as AppKit needs them on
//! the class itself. Both are read from the syntax tree (`crate::source`), so strings and comments do not count.

use std::collections::BTreeMap;

use syn::{Fields, ImplItem, Item, Type, TypeParamBound};

use crate::source::{Cx, Hooks, Source, line, name, walk};

/// The most inherent methods a type may have within its crate: an emergency brake, not a size to aim for.
pub(crate) const MOST_METHODS: usize = 100;

/// The most named fields a struct may have: an emergency brake like `MOST_METHODS`.
pub(crate) const MOST_FIELDS: usize = 30;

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

/// The types in `files` with more than `MOST_METHODS` inherent methods in their crate or more than `MOST_FIELDS` fields.
pub(crate) fn check(files: &[&Source]) -> Vec<String> {
    let mut methods: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut problems = Vec::new();
    let too_large = |at: &str, name: &str, count: usize, what: &str, most: usize| {
        format!("{at}: {name} has {count} {what}, at most {most}; give its parts types of their own")
    };
    for source in files {
        let relative = &source.relative;
        let Shape { methods: counted, wide } = count(source);
        for (name, fields, line) in wide {
            problems.push(too_large(
                &format!("{relative}:{line}"),
                &name,
                fields,
                "fields",
                MOST_FIELDS,
            ));
        }
        for (name, n) in counted {
            *methods.entry((crate_of(relative), name)).or_default() += n;
        }
    }
    let over = methods.into_iter().filter(|(_, n)| *n > MOST_METHODS);
    problems.extend(over.map(|((krate, name), n)| too_large(&krate, &name, n, "inherent methods", MOST_METHODS)));
    problems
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
        assert_eq!(
            check(&sources),
            ["ide-x: Big has 101 inherent methods, at most 100; give its parts types of their own"]
        );
        assert!(check(&sources[1..]).is_empty());
    }

    #[test]
    fn a_struct_over_the_bound_is_refused_where_it_stands() {
        let text = wide(MOST_FIELDS + 1);
        let ws = snippets(&[("src/a.rs", text.as_str())]);
        assert_eq!(
            check(&[&ws.files[0]]),
            ["src/a.rs:1: Wide has 31 fields, at most 30; give its parts types of their own"]
        );
    }
}
