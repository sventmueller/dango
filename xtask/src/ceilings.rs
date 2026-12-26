//! How many places of each kind `cargo xtask rules` lets the code hold, kept as data in `FILE`: more than the limit
//! fails and names the files that grew since the last commit, fewer passes, and `--lower` takes the gain. Nobody edits
//! a number to make a check pass that found fewer, so two sessions at work side by side do not meet in one line.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Deserialize;

/// The checked-in limits, one table each.
pub(crate) const FILE: &str = "xtask/ceilings.toml";

/// What `FILE` starts with, since `--lower` writes it whole.
const HEAD: &str = "# The most places of each kind the code may hold, which `cargo xtask rules` counts: more fails, fewer passes.\n\
                    # `cargo xtask rules --lower` lowers every limit to the present count; `--places` prints what is counted.\n\
                    # Raising a limit takes a reason in the same table, `raised = \"why\"`, new for each time.\n";

/// The most files a message names.
const NAMED: usize = 8;

/// The lines counted in each file, by the file's path from the workspace root.
pub(crate) type Places = BTreeMap<String, Vec<usize>>;

/// What one ceiling limits, and where the code has it.
pub(crate) struct Count {
    /// Its table in `FILE`.
    pub(crate) name: &'static str,
    /// What is counted, in the plural.
    pub(crate) what: &'static str,
    pub(crate) instead: &'static str,
    pub(crate) places: Places,
}

impl Count {
    pub(crate) fn total(&self) -> usize {
        self.places.values().map(Vec::len).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ceiling {
    limit: usize,
    /// Why the limit was last raised.
    raised: Option<String>,
}

/// The limits by what they count.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(transparent)]
pub(crate) struct Ceilings(BTreeMap<String, Ceiling>);

impl Ceilings {
    pub(crate) fn parse(text: &str) -> Result<Ceilings, String> {
        toml::from_str(text).map_err(|e| format!("{FILE}: {e}"))
    }

    /// The content of `FILE` with these limits.
    pub(crate) fn text(&self) -> String {
        let mut text = HEAD.to_string();
        for (name, ceiling) in &self.0 {
            let _ = write!(text, "\n[{name}]\nlimit = {}\n", ceiling.limit);
            if let Some(why) = &ceiling.raised {
                let _ = writeln!(text, "raised = {}", toml::Value::String(why.clone()));
            }
        }
        text
    }

    /// What is wrong with the limits themselves: those `counts` lack or do not know, and those raised over the
    /// `committed` ones without a reason of their own.
    pub(crate) fn problems(&self, counts: &[Count], committed: Option<&Ceilings>) -> Vec<String> {
        let mut problems = Vec::new();
        for count in counts.iter().filter(|count| !self.0.contains_key(count.name)) {
            problems.push(format!(
                "{FILE}: no table [{}] with a limit for the {} {}",
                count.name,
                count.total(),
                count.what
            ));
        }
        for (name, ceiling) in &self.0 {
            if !counts.iter().any(|count| count.name == name) {
                problems.push(format!("{FILE}: nothing counts [{name}]; remove the table"));
            }
            let Some(before) = committed.and_then(|committed| committed.0.get(name)) else {
                continue;
            };
            let why = ceiling.raised.as_deref().map_or("", str::trim);
            if ceiling.limit > before.limit && (why.is_empty() || ceiling.raised == before.raised) {
                problems.push(format!(
                    "{FILE}: the limit of [{name}] rose from {} to {} without a reason; bring the count down, or say \
                     why it has to grow in a new `raised = \"why\"` of that table",
                    before.limit, ceiling.limit
                ));
            }
        }
        problems
    }

    /// The counts over their limit, each with it.
    fn over<'c>(&self, counts: &'c [Count]) -> Vec<(&'c Count, usize)> {
        counts
            .iter()
            .filter_map(|count| Some((count, self.0.get(count.name)?.limit)))
            .filter(|(count, limit)| count.total() > *limit)
            .collect()
    }

    /// A problem for each of `counts` over its limit; `before` counts the last commit and is asked only when there is
    /// one.
    pub(crate) fn exceeded(
        &self,
        counts: &[Count],
        before: impl FnOnce() -> Result<Vec<Count>, String>,
    ) -> Vec<String> {
        let over = self.over(counts);
        if over.is_empty() {
            return Vec::new();
        }
        let before = before();
        over.into_iter()
            .map(|(count, limit)| {
                let blamed = match &before {
                    Ok(before) => before
                        .iter()
                        .find(|then| then.name == count.name)
                        .and_then(|then| grown(&count.places, &then.places)),
                    Err(_) => None,
                };
                let blamed = blamed.unwrap_or_else(|| {
                    let why = match &before {
                        Ok(_) => "no file has more than in the last commit",
                        Err(why) => why,
                    };
                    format!("{why}; most are in {}", fullest(&count.places))
                });
                format!(
                    "{} {}, at most {limit} ([{}] in {FILE}): {}; {blamed}",
                    count.total(),
                    count.what,
                    count.name,
                    count.instead
                )
            })
            .collect()
    }

    /// The limits above their count, as a note for a run that passed.
    pub(crate) fn spare(&self, counts: &[Count]) -> Option<String> {
        let lower: Vec<String> = counts
            .iter()
            .filter_map(|count| Some((count, self.0.get(count.name)?.limit)))
            .filter(|(count, limit)| count.total() < *limit)
            .map(|(count, limit)| format!("{} {limit} → {}", count.name, count.total()))
            .collect();
        (!lower.is_empty()).then(|| format!("cargo xtask rules --lower would lower {}", lower.join(", ")))
    }

    /// Lowers each limit above its count to it, and says which; a limit below its count stays.
    pub(crate) fn lower(&mut self, counts: &[Count]) -> Vec<String> {
        let mut lowered = Vec::new();
        for count in counts {
            let total = count.total();
            if let Some(ceiling) = self.0.get_mut(count.name)
                && total < ceiling.limit
            {
                lowered.push(format!("{}: {} → {total}", count.name, ceiling.limit));
                ceiling.limit = total;
            }
        }
        lowered
    }
}

/// The files that hold more places `now` than `before`, those that grew most first, and those that hold fewer, since
/// moved code shows in both; `None` if none grew.
fn grown(now: &Places, before: &Places) -> Option<String> {
    let files: BTreeSet<&String> = now.keys().chain(before.keys()).collect();
    let held = |places: &Places, file: &String| places.get(file).map_or(0, Vec::len);
    let mut changed: Vec<(&String, usize, usize)> = files
        .into_iter()
        .map(|file| (file, held(before, file), held(now, file)))
        .collect();
    changed.sort_by_key(|(file, before, now)| (std::cmp::Reverse(before.abs_diff(*now)), *file));
    let named = |of: fn(usize, usize) -> bool| {
        let files: Vec<String> = changed
            .iter()
            .filter(|(_, before, now)| of(*before, *now))
            .map(|(file, before, now)| format!("{file} {before} → {now}"))
            .collect();
        (!files.is_empty()).then(|| first(files.into_iter()))
    };
    let mut said = format!("grown since the last commit: {}", named(|before, now| now > before)?);
    if let Some(fewer) = named(|before, now| now < before) {
        let _ = write!(said, "; fewer in {fewer}");
    }
    Some(said)
}

fn fullest(places: &Places) -> String {
    let mut files: Vec<(&str, usize)> = places.iter().map(|(file, at)| (file.as_str(), at.len())).collect();
    files.sort_by_key(|(file, n)| (std::cmp::Reverse(*n), *file));
    first(files.iter().map(|(file, n)| format!("{file} {n}")))
}

/// The first `NAMED` of `files`, and how many more there are.
fn first(files: impl ExactSizeIterator<Item = String>) -> String {
    let more = files.len().saturating_sub(NAMED);
    let named = files.take(NAMED).collect::<Vec<_>>().join(", ");
    if more == 0 {
        named
    } else {
        format!("{named} and {more} more files")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(name: &'static str, places: &[(&str, usize)]) -> Count {
        Count {
            name,
            what: "lookups",
            instead: "pass it",
            places: places
                .iter()
                .map(|(file, n)| ((*file).to_string(), vec![1; *n]))
                .collect(),
        }
    }

    fn ceilings(text: &str) -> Ceilings {
        Ceilings::parse(text).unwrap()
    }

    #[test]
    fn more_than_the_limit_fails_with_the_files_that_grew_and_fewer_passes() {
        let limits = ceilings("[a]\nlimit = 5\n");
        let now = [count("a", &[("src/x.rs", 3), ("src/y.rs", 2), ("src/z.rs", 2)])];
        let before = || Ok(vec![count("a", &[("src/x.rs", 1), ("src/y.rs", 3), ("src/z.rs", 1)])]);
        assert_eq!(
            limits.exceeded(&now, before),
            [
                "7 lookups, at most 5 ([a] in xtask/ceilings.toml): pass it; grown since the last commit: \
                 src/x.rs 1 → 3, src/z.rs 1 → 2; fewer in src/y.rs 3 → 2"
            ]
        );
        let asked = std::cell::Cell::new(false);
        let before = || {
            asked.set(true);
            Ok(Vec::new())
        };
        assert!(limits.exceeded(&[count("a", &[("src/x.rs", 5)])], before).is_empty());
        assert!(!asked.get(), "the last commit is counted only over a limit");
    }

    #[test]
    fn where_nothing_grew_or_git_does_not_answer_the_fullest_files_are_named() {
        let limits = ceilings("[a]\nlimit = 2\n");
        let now = || [count("a", &[("src/x.rs", 1), ("src/y.rs", 4)])];
        let same = limits.exceeded(&now(), || Ok(now().into()));
        assert!(
            same[0].ends_with("no file has more than in the last commit; most are in src/y.rs 4, src/x.rs 1"),
            "{same:?}"
        );
        let without = limits.exceeded(&now(), || Err("git: not found".to_string()));
        assert!(without[0].ends_with("git: not found; most are in src/y.rs 4, src/x.rs 1"));
        let many: Vec<String> = (0..NAMED + 2).map(|n| format!("src/{n:02}.rs")).collect();
        let places = many.iter().map(|file| (file.clone(), vec![1])).collect();
        assert!(fullest(&places).ends_with("src/07.rs 1 and 2 more files"));
    }

    #[test]
    fn a_raised_limit_needs_a_reason_of_its_own() {
        let counts = [count("a", &[])];
        let problems = |now: &str, then: &str| ceilings(now).problems(&counts, Some(&ceilings(then)));
        let refused = problems("[a]\nlimit = 6\n", "[a]\nlimit = 5\n");
        assert!(refused[0].contains("rose from 5 to 6 without a reason"), "{refused:?}");
        let old = "[a]\nlimit = 5\nraised = \"one\"\n";
        assert_eq!(problems("[a]\nlimit = 6\nraised = \"one\"\n", old).len(), 1);
        assert_eq!(problems("[a]\nlimit = 6\nraised = \" \"\n", old).len(), 1);
        assert!(problems("[a]\nlimit = 6\nraised = \"two\"\n", old).is_empty());
        assert!(problems("[a]\nlimit = 4\n", old).is_empty());
        assert!(ceilings("[a]\nlimit = 6\n").problems(&counts, None).is_empty());
    }

    #[test]
    fn a_missing_an_unknown_and_an_unreadable_table_fail() {
        let problems = ceilings("[b]\nlimit = 1\n").problems(&[count("a", &[("src/x.rs", 2)])], None);
        assert_eq!(
            problems,
            [
                "xtask/ceilings.toml: no table [a] with a limit for the 2 lookups",
                "xtask/ceilings.toml: nothing counts [b]; remove the table",
            ]
        );
        assert!(Ceilings::parse("[a]\nlimit = 1\nwhy = \"x\"\n").is_err());
    }

    #[test]
    fn lowering_takes_each_gain_and_raises_nothing() {
        let mut limits = ceilings("[a]\nlimit = 5\nraised = \"a \\\"new\\\" pane\"\n[b]\nlimit = 1\n");
        let counts = [count("a", &[("src/x.rs", 3)]), count("b", &[("src/x.rs", 2)])];
        assert_eq!(
            limits.spare(&counts).unwrap(),
            "cargo xtask rules --lower would lower a 5 → 3"
        );
        assert_eq!(limits.lower(&counts), ["a: 5 → 3"]);
        assert_eq!(limits.spare(&counts), None);
        let text = limits.text();
        assert!(text.starts_with("# The most places"), "{text}");
        assert!(text.contains("\n[a]\nlimit = 3\nraised = ") && text.contains("\n[b]\nlimit = 1\n"));
        assert_eq!(ceilings(&text), limits);
    }
}
