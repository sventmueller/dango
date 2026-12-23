//! The cycles between the top-level modules of each crate (E523): modules that need each other can only be read, tested
//! and moved together, however few methods their types have. The graph comes from the syntax trees (`deps`), its
//! strongly connected components from `graph`. No crate may have one (E529).

mod deps;
mod graph;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::root;
use crate::source::{Source, Workspace};
use deps::Places;

/// How many of the edges to cut a problem names.
const NAMED_CUTS: usize = 3;

/// The folders whose crates are measured.
const FOLDERS: [&str; 3] = ["src", "crates", "xtask"];

/// Modules of one crate that all reach each other.
struct Cycle {
    /// The crate's folder below `crates/`, `src` for the app; with the root file for a binary beside a library.
    krate: String,
    modules: Vec<String>,
    /// The edges between `modules`.
    edges: BTreeMap<(String, String), Places>,
    /// Edges that hold all its cycles together, the one with the fewest places first.
    cuts: Vec<(String, String)>,
    /// The shortest cycle through the first of `cuts`.
    shortest: Vec<String>,
}

/// The cycles between the modules of each crate in `ws`, a line each.
pub(crate) fn check(ws: &Workspace) -> Vec<String> {
    review(&find(ws))
}

/// Prints every cycle with its modules, edges and cuts.
pub(crate) fn print() -> Result<(), String> {
    let cycles = find(&Workspace::load(&root(), &FOLDERS)?);
    print!("{}", report(&cycles));
    Ok(())
}

/// The cycles of every crate, the largest first.
fn find(ws: &Workspace) -> Vec<Cycle> {
    let measured = |source: &Source| {
        source
            .relative
            .split('/')
            .next()
            .is_some_and(|top| FOLDERS.contains(&top))
    };
    let mut cycles = Vec::new();
    for (root, deps) in deps::read(ws, measured) {
        let places = deps.edges();
        let edges: graph::Edges = places
            .iter()
            .map(|((from, to), places)| ((from.as_str(), to.as_str()), places.len()))
            .collect();
        for component in graph::components(&edges) {
            let cuts = graph::cuts(&edges, &component);
            let shortest = cuts.first().map_or_else(Vec::new, |(from, to)| {
                std::iter::once(*from).chain(graph::way(&edges, to, from)).collect()
            });
            cycles.push(Cycle {
                krate: label(&root),
                edges: places
                    .iter()
                    .filter(|((from, to), _)| component.contains(&from.as_str()) && component.contains(&to.as_str()))
                    .map(|(edge, places)| (edge.clone(), places.clone()))
                    .collect(),
                cuts: cuts.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect(),
                shortest: shortest.into_iter().map(str::to_string).collect(),
                modules: component.into_iter().map(str::to_string).collect(),
            });
        }
    }
    cycles.sort_by(|a, b| b.modules.len().cmp(&a.modules.len()).then(a.krate.cmp(&b.krate)));
    cycles
}

/// The name of the crate with the root file `root`.
fn label(root: &str) -> String {
    let krate = crate::shape::crate_of(root);
    if root.ends_with("src/lib.rs") || !root.starts_with("crates/") {
        krate
    } else {
        let file = root.splitn(3, '/').last().unwrap_or(root);
        format!("{krate} ({file})")
    }
}

fn caught(cycles: &[Cycle]) -> usize {
    cycles.iter().map(|cycle| cycle.modules.len()).sum()
}

/// What is wrong with `cycles`: each of them.
fn review(cycles: &[Cycle]) -> Vec<String> {
    cycles
        .iter()
        .map(|cycle| {
            format!(
                "{}; break it by moving what an edge names to where it belongs",
                described(cycle)
            )
        })
        .collect()
}

/// One line on `cycle`: how large it is, its shortest way round and the lightest edges to cut.
fn described(cycle: &Cycle) -> String {
    let cuts: Vec<String> = cycle.cuts.iter().take(NAMED_CUTS).map(|cut| edge(cycle, cut)).collect();
    let more = match cycle.cuts.len().saturating_sub(NAMED_CUTS) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!(
        "{}: {} modules in a cycle, such as {}; cut {}{more}",
        cycle.krate,
        cycle.modules.len(),
        cycle.shortest.join(" -> "),
        cuts.join(", ")
    )
}

/// `cut` with how many places name its target and the first of them.
fn edge(cycle: &Cycle, cut: &(String, String)) -> String {
    let (from, to) = cut;
    let places = cycle.edges.get(cut);
    let first = places
        .and_then(BTreeMap::first_key_value)
        .map_or_else(String::new, |((file, line), path)| format!(", {file}:{line} {path}"));
    format!("{from} -> {to} ({}{first})", places.map_or(0, BTreeMap::len))
}

fn report(cycles: &[Cycle]) -> String {
    let mut crates: Vec<&str> = cycles.iter().map(|cycle| cycle.krate.as_str()).collect();
    crates.sort_unstable();
    crates.dedup();
    let mut text = format!(
        "{} modules of {} crates are caught in cycles\n",
        caught(cycles),
        crates.len()
    );
    for cycle in cycles {
        let _ = writeln!(
            text,
            "\n{}: {} modules: {}",
            cycle.krate,
            cycle.modules.len(),
            cycle.modules.join(", ")
        );
        for (key, places) in &cycle.edges {
            let cut = if cycle.cuts.contains(key) { "cut" } else { "   " };
            let _ = writeln!(text, "  {cut} {} -> {} ({})", key.0, key.1, places.len());
            if cycle.cuts.contains(key) {
                for ((file, line), path) in places {
                    let _ = writeln!(text, "        {file}:{line} {path}");
                }
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    fn ring(krate: &str) -> Vec<Cycle> {
        let lib = format!("crates/{krate}/src/lib.rs");
        let a = format!("crates/{krate}/src/a.rs");
        let b = format!("crates/{krate}/src/b.rs");
        find(&snippets(&[
            (&lib, "mod a;\nmod b;\nmod c;\n"),
            (&a, "use crate::b::T;\nfn f(_: T) {}\npub fn g() {}\n"),
            (&b, "pub struct T;\nfn f() { crate::a::g(); }\n"),
        ]))
    }

    #[test]
    fn a_cycle_in_any_crate_is_refused_with_its_way_round_and_its_cut() {
        let cycles = ring("ide-x");
        assert_eq!(caught(&cycles), 2);
        assert_eq!(
            review(&cycles),
            [
                "ide-x: 2 modules in a cycle, such as b -> a -> b; cut b -> a (1, crates/ide-x/src/b.rs:2 crate::a::g); \
                 break it by moving what an edge names to where it belongs"
            ]
        );
    }

    #[test]
    fn modules_that_only_build_on_each_other_pass() {
        let cycles = find(&snippets(&[
            ("crates/ide-x/src/lib.rs", "mod a;\nmod b;\n"),
            ("crates/ide-x/src/a.rs", "use crate::b::T;\nfn f(_: T) {}\n"),
            ("crates/ide-x/src/b.rs", "pub struct T;\n"),
        ]));
        assert!(review(&cycles).is_empty());
    }

    #[test]
    fn the_report_lists_modules_edges_and_the_places_to_cut() {
        let text = report(&ring("ide-x"));
        for part in [
            "2 modules of 1 crates",
            "ide-x: 2 modules: a, b",
            "      a -> b (2)",
            "  cut b -> a (1)\n        crates/ide-x/src/b.rs:2 crate::a::g",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }

    #[test]
    fn a_binary_beside_a_library_is_named_with_its_file() {
        assert_eq!(label("crates/ide-x/src/lib.rs"), "ide-x");
        assert_eq!(label("crates/ide-x/src/main.rs"), "ide-x (src/main.rs)");
        assert_eq!(label("src/main.rs"), "src");
        assert_eq!(label("xtask/src/main.rs"), "xtask");
    }
}
