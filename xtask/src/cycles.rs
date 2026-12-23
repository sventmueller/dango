//! The cycles between the top-level modules of each crate (E523): modules that need each other can only be read, tested
//! and moved together, however few methods their types have. The graph comes from the syntax trees (`deps`), its
//! strongly connected components from `graph`; how many modules are caught in one is a ratchet over all crates.

mod deps;
mod graph;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::root;
use crate::source::{Source, Workspace};
use deps::Places;

/// How many top-level modules are caught in cycles over all crates, a ratchet held exactly: `cargo xtask structure`
/// names the count when it differs, `cargo xtask structure --cycles` prints it with every cycle.
const CYCLIC_MODULES: usize = 522;

/// The crates that may have no cycle at all (E521).
const FREE_OF_CYCLES: &[&str] = &["ide-server"];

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

/// How many modules of `ws` are caught in cycles, and what is wrong with that.
pub(crate) fn check(ws: &Workspace) -> (usize, Vec<String>) {
    let cycles = find(ws);
    (caught(&cycles), review(&cycles, CYCLIC_MODULES, FREE_OF_CYCLES))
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

/// What is wrong with `cycles`: any in a crate of `free`, or another count of modules than `limit`.
fn review(cycles: &[Cycle], limit: usize, free: &[&str]) -> Vec<String> {
    let mut problems: Vec<String> = cycles
        .iter()
        .filter(|cycle| free.iter().any(|krate| cycle.krate.split(' ').next() == Some(krate)))
        .map(|cycle| format!("{}; this crate may have no cycle between its modules", described(cycle)))
        .collect();
    let count = caught(cycles);
    match count.cmp(&limit) {
        Ordering::Greater => {
            problems.push(format!(
                "{count} modules are caught in cycles, more than {limit}; break the new one among these by moving what \
                 an edge names to where it belongs:"
            ));
            problems.extend(cycles.iter().map(|cycle| format!("  {}", described(cycle))));
        }
        Ordering::Less => problems.push(format!(
            "{count} modules are caught in cycles, fewer than {limit}: lower CYCLIC_MODULES in xtask/src/cycles.rs to \
             {count}, so the count cannot rise again"
        )),
        Ordering::Equal => {}
    }
    problems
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
    fn the_ratchet_fails_both_ways_and_names_the_cycle_and_its_cut() {
        let cycles = ring("ide-x");
        assert_eq!(caught(&cycles), 2);
        assert!(review(&cycles, 2, &[]).is_empty());
        let rose = review(&cycles, 0, &[]);
        assert!(
            rose[0].starts_with("2 modules are caught in cycles, more than 0"),
            "{rose:?}"
        );
        assert_eq!(
            rose[1],
            "  ide-x: 2 modules in a cycle, such as b -> a -> b; cut b -> a (1, crates/ide-x/src/b.rs:2 crate::a::g)"
        );
        let fell = review(&cycles, 3, &[]);
        assert!(
            fell[0].contains("lower CYCLIC_MODULES in xtask/src/cycles.rs to 2"),
            "{fell:?}"
        );
    }

    #[test]
    fn a_crate_that_may_have_no_cycle_fails_whatever_the_ratchet_holds() {
        let found = review(&ring("ide-server"), 2, &["ide-server"]);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("ide-server: 2 modules in a cycle"), "{found:?}");
        assert!(review(&ring("ide-server-net"), 2, &["ide-server"]).is_empty());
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
