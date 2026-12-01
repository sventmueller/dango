//! The shape of types, taken over from Tapa's xtask (F19 in docs/phase-15.md): the line cap of files can be met by
//! spreading one type's `impl` over many files, so the methods of a type are counted over its whole crate, and the
//! fields of a struct are counted too. Methods inside `define_class!` stay out of the count, as AppKit needs them on
//! the class itself. The types over the bounds when the rule came over are a ratchet in `KNOWN`.

use std::collections::BTreeMap;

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
    ("ide-factory", "Factory", Kind::Methods, 161),
    ("ide-factory", "Order", Kind::Fields, 70),
    ("ide-factory", "Order", Kind::Methods, 105),
    ("ide-git", "Repository", Kind::Methods, 102),
    ("ide-ui-agent", "AgentTab", Kind::Fields, 31),
    ("ide-ui-agent", "AgentTab", Kind::Methods, 324),
    ("ide-ui-agent", "Timeline", Kind::Fields, 32),
    ("ide-ui-debug", "DebugPanel", Kind::Methods, 109),
    ("ide-ui-factory", "Detail", Kind::Fields, 34),
    ("ide-ui-git", "GitPanel", Kind::Methods, 153),
    ("src", "AppContext", Kind::Fields, 35),
    ("src", "Leitstand", Kind::Methods, 137),
    ("src", "WindowController", Kind::Methods, 309),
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

/// The lines of `text` that `define_class!` does not enclose, as `(line, text)`.
fn outside_define_class(text: &str) -> Vec<(usize, &str)> {
    let mut kept = Vec::new();
    let mut depth = 0i64;
    for (number, line) in text.lines().enumerate() {
        if depth == 0 && line.contains("define_class!(") {
            depth = brackets(line);
            continue;
        }
        if depth > 0 {
            depth += brackets(line);
            continue;
        }
        kept.push((number, line));
    }
    kept
}

/// How many more brackets `line` opens than it closes, outside strings and comments.
fn brackets(line: &str) -> i64 {
    let code = line.split("//").next().unwrap_or(line);
    let mut balance = 0;
    let mut in_string = false;
    let mut escaped = false;
    for c in code.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '(' | '{' | '[' if !in_string => balance += 1,
            ')' | '}' | ']' if !in_string => balance -= 1,
            _ => {}
        }
    }
    balance
}

/// `rest` without a leading visibility such as `pub` or `pub(crate)`.
fn without_visibility(rest: &str) -> &str {
    match rest.strip_prefix("pub") {
        Some(after) => match after.strip_prefix('(') {
            Some(scope) => scope.split_once(')').map_or("", |(_, after)| after),
            None => after,
        }
        .trim_start(),
        None => rest,
    }
}

/// The type an inherent `impl` header names, `None` for a trait's `impl` or another line.
fn inherent_impl(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("impl")?;
    if !line.trim_end().ends_with('{') || line.contains(" for ") {
        return None;
    }
    let rest = if let Some(generics) = rest.strip_prefix('<') {
        let mut depth = 1;
        let end = generics.char_indices().find_map(|(at, c)| {
            match c {
                '<' => depth += 1,
                '>' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(at)
        })?;
        &generics[end + 1..]
    } else if rest.starts_with(' ') {
        rest
    } else {
        return None;
    };
    let name = rest.trim_start();
    let end = name
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(name.len());
    (end > 0).then(|| &name[..end])
}

/// Whether `line` declares a method at `indent`.
fn method(line: &str, indent: usize) -> bool {
    let Some(rest) = line.strip_prefix(&" ".repeat(indent)) else {
        return false;
    };
    if rest.starts_with(' ') {
        return false;
    }
    let mut rest = without_visibility(rest);
    for qualifier in ["const ", "async ", "unsafe ", "extern \"C\" "] {
        rest = rest.strip_prefix(qualifier).unwrap_or(rest);
    }
    rest.starts_with("fn ")
}

/// The type a struct with named fields declares on `line`, with its indentation.
fn named_struct(line: &str) -> Option<(&str, usize)> {
    let indent = line.len() - line.trim_start().len();
    let rest = without_visibility(line.trim_start()).strip_prefix("struct ")?;
    if !line.trim_end().ends_with('{') {
        return None;
    }
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    (end > 0).then(|| (&rest[..end], indent))
}

/// Whether `line` is a named field at `indent`.
fn field(line: &str, indent: usize) -> bool {
    let Some(rest) = line.strip_prefix(&" ".repeat(indent)) else {
        return false;
    };
    let rest = without_visibility(rest);
    let end = rest
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        .unwrap_or(0);
    end > 0 && rest[end..].trim_start().starts_with(':') && !rest[end..].trim_start().starts_with("::")
}

/// Counts in `text` the methods of each inherent `impl` into `methods` and returns the structs over `MOST_FIELDS`
/// with their field count and line.
fn count(text: &str, methods: &mut BTreeMap<String, usize>) -> Vec<(String, usize, usize)> {
    let lines = outside_define_class(text);
    let mut wide = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let (number, line) = lines[at];
        let indent = line.len() - line.trim_start().len();
        let closing = format!("{}}}", " ".repeat(indent));
        if let Some(name) = inherent_impl(line) {
            at += 1;
            while at < lines.len() && !lines[at].1.starts_with(&closing) {
                if method(lines[at].1, indent + 4) {
                    *methods.entry(name.to_string()).or_default() += 1;
                }
                at += 1;
            }
        } else if let Some((name, indent)) = named_struct(line) {
            let closing = format!("{}}}", " ".repeat(indent));
            let mut fields = 0;
            at += 1;
            while at < lines.len() && !lines[at].1.starts_with(&closing) {
                if field(lines[at].1, indent + 4) {
                    fields += 1;
                }
                at += 1;
            }
            if fields > MOST_FIELDS {
                wide.push((name.to_string(), fields, number + 1));
            }
        }
        at += 1;
    }
    wide
}

/// Every type in `files` (path from the workspace root and content) with more than `MOST_METHODS` inherent methods
/// in its crate or more than `MOST_FIELDS` fields.
pub(crate) fn breaches(files: &[(&str, &str)]) -> Vec<Breach> {
    let mut methods: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut breaches = Vec::new();
    for (relative, text) in files {
        let krate = crate_of(relative);
        let mut counted = BTreeMap::new();
        for (name, fields, line) in count(text, &mut counted) {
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
pub(crate) fn check(files: &[(&str, &str)]) -> (usize, Vec<String>) {
    let breaches = breaches(files);
    (breaches.len(), review(&breaches, KNOWN))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut methods = BTreeMap::new();
        count(text, &mut methods);
        assert_eq!(methods.get("View"), Some(&2));
        assert_eq!(methods.get("Other"), Some(&2));
        assert_eq!(methods.len(), 2);
    }

    #[test]
    fn a_struct_with_too_many_fields_is_found_and_a_tuple_struct_is_not() {
        let mut text = String::from("pub struct Wide {\n");
        for index in 0..=MOST_FIELDS {
            text.push_str(&format!("    /// Doc: with a colon.\n    pub(crate) f{index}: u8,\n"));
        }
        text.push_str("}\nstruct Narrow {\n    a: u8,\n}\nstruct Tuple(u8);\n");
        let wide = count(&text, &mut BTreeMap::new());
        assert_eq!(wide, [("Wide".to_string(), MOST_FIELDS + 1, 1)]);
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
        let found = breaches(&files);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].krate.as_str(), found[0].name.as_str()), ("ide-x", "Big"));
        assert_eq!((found[0].kind, found[0].count), (Kind::Methods, MOST_METHODS + 1));
        assert!(breaches(&files[1..]).is_empty());
    }

    #[test]
    fn the_ratchet_holds_known_breaches_exactly_and_fails_both_ways() {
        let text = wide(MOST_FIELDS + 2);
        let found = breaches(&[("src/a.rs", text.as_str())]);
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
