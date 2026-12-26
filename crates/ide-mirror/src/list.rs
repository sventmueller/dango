//! Reading what the listing there printed (`scripts::listing`): the exact names, then one line of `stat` per name.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::scripts::{Flavour, WHOLE};

/// What a file there is, as the copy compares it: a new inode, a new change time or another size means new content; the
/// mode with its type bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stat {
    /// The inode there.
    pub inode: u64,
    /// The change time there, in seconds.
    pub ctime: i64,
    /// The nanoseconds of the change time, 0 where `stat` or the file system gives only seconds, `UNSURE` where
    /// the file changed in the second the listing ran.
    #[serde(default)]
    pub ctime_ns: u32,
    pub size: u64,
    /// The mode with the type bits.
    pub mode: u32,
}

const TYPE: u32 = 0o170_000;

/// The `ctime_ns` of a file whose change time in whole seconds cannot tell a later write in the same second apart.
pub(crate) const UNSURE: u32 = u32::MAX;

impl Stat {
    /// Whether a write after the listing could keep this stat, so that only fetching again tells.
    pub fn unsure(&self) -> bool {
        self.ctime_ns == UNSURE
    }

    pub fn is_link(&self) -> bool {
        self.mode & TYPE == 0o120_000
    }

    pub fn is_file(&self) -> bool {
        self.mode & TYPE == 0o100_000
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Listed {
    /// The time there when the listing ran, in seconds.
    pub(crate) now: Option<i64>,
    /// Git holds its index there, so the files may be changing.
    pub(crate) lock: bool,
    /// Every folder and file could be read; only then may the copy delete what the listing lacks.
    pub(crate) complete: bool,
    /// The files and links by their path relative to the folder.
    pub(crate) entries: BTreeMap<String, Stat>,
    /// Names the copy cannot keep: with a line break, not in UTF-8, or one this Mac may take for `.git`.
    pub(crate) unnamed: Vec<String>,
}

/// `name` relative to the folder, without the `./` that `find` puts before it.
pub(crate) fn relative(name: &str) -> &str {
    let mut name = name;
    while let Some(rest) = name.strip_prefix("./") {
        name = rest;
    }
    name
}

/// What the listing printed as `out`, `stat` speaking as `flavour`; an error for output that is not a whole listing.
pub(crate) fn parse(out: &[u8], flavour: Flavour) -> Result<Listed, String> {
    let mut listed = Listed {
        complete: true,
        ..Listed::default()
    };
    let mut at = 0;
    let length = loop {
        let end = out[at..]
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("the listing ended before its names")?;
        let line = String::from_utf8_lossy(&out[at..at + end]).into_owned();
        at += end + 1;
        match line.as_str() {
            "lock" => listed.lock = true,
            "partial" => listed.complete = false,
            _ => {
                if let Some(now) = line.strip_prefix("now ") {
                    listed.now = now.trim().parse().ok();
                } else if let Some(length) = line.strip_prefix("list ") {
                    break length.trim().parse::<usize>().map_err(|e| e.to_string())?;
                }
            }
        }
    };
    let names = out.get(at..at + length).ok_or("the listing's names are cut off")?;
    at += length;
    listed.complete &= out[at..].ends_with(WHOLE);
    let mut known = BTreeSet::new();
    // Git lists a `package.json` of a `node_modules` it does not ignore, and the search for type declarations again.
    let mut repeated = BTreeSet::new();
    for name in names.split(|b| *b == 0).filter(|name| !name.is_empty()) {
        match std::str::from_utf8(name) {
            Ok(name) if !name.contains('\n') && !name.split('/').any(crate::git_name::is_git_name) => {
                let name = relative(name).to_string();
                if known.contains(&name) {
                    repeated.insert(name);
                } else {
                    known.insert(name);
                }
            }
            _ => listed.unnamed.push(String::from_utf8_lossy(name).into_owned()),
        }
    }
    for line in out[at..].split(|b| *b == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else { continue };
        let Some((name, mut stat)) = stat_line(line, flavour) else {
            continue;
        };
        if stat.ctime_ns == 0 && listed.now.is_some_and(|now| stat.ctime >= now) {
            stat.ctime_ns = UNSURE;
        }
        let name = relative(name);
        if !known.contains(name) || repeated.contains(name) && listed.entries.contains_key(name) {
            continue;
        }
        if listed.entries.insert(name.to_string(), stat).is_some() {
            return Err(format!("{name} is listed twice"));
        }
    }
    Ok(listed)
}

/// The name and stat of one line `stat` printed as `flavour` speaks, for a file or a link.
pub(crate) fn stat_line(line: &str, flavour: Flavour) -> Option<(&str, Stat)> {
    let mut fields = line.splitn(5, ' ');
    let inode = fields.next()?.parse().ok()?;
    let (ctime, ctime_ns) = change_time(fields.next()?)?;
    let size = fields.next()?.parse().ok()?;
    let mode = u32::from_str_radix(fields.next()?, flavour.mode_radix()).ok()?;
    let name = fields.next()?;
    let stat = Stat {
        inode,
        ctime,
        ctime_ns,
        size,
        mode,
    };
    (stat.is_file() || stat.is_link()).then_some((name, stat))
}

/// Seconds and nanoseconds of a change time printed as `secs` or `secs.fraction`.
fn change_time(field: &str) -> Option<(i64, u32)> {
    let (secs, fraction) = field.split_once('.').unwrap_or((field, ""));
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits: String = fraction.chars().chain(std::iter::repeat('0')).take(9).collect();
    Some((secs.parse().ok()?, digits.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(head: &str, names: &[&[u8]], stats: &str) -> Vec<u8> {
        let mut list = Vec::new();
        for name in names {
            list.extend_from_slice(name);
            list.push(0);
        }
        let mut out = format!("{head}list {}\n", list.len()).into_bytes();
        out.extend_from_slice(&list);
        out.extend_from_slice(stats.as_bytes());
        out.extend_from_slice(WHOLE);
        out
    }

    #[test]
    fn names_and_their_stat_lines_make_the_entries() {
        let out = output(
            "lock\n",
            &[b"./src/a b.rs", b"./link", b"./bad\nname", b"\xff"],
            "12 1700000000 5 81a4 ./src/a b.rs\n13 1700000001 3 a1ff ./link\n9 1 1 81a4 ./bad\nname\n",
        );
        let listed = parse(&out, Flavour::Gnu).unwrap();
        assert!(listed.lock && listed.complete);
        assert_eq!(listed.entries.len(), 2, "{listed:?}");
        let file = listed.entries["src/a b.rs"];
        assert!(file.is_file() && file.size == 5 && file.mode & 0o777 == 0o644);
        assert!(listed.entries["link"].is_link());
        assert_eq!(listed.unnamed.len(), 2);
    }

    #[test]
    fn a_git_folder_the_server_lists_all_the_same_is_none_of_the_entries() {
        let out = output(
            "",
            &[b"./.git/config", b"./sub/.GIT", b"./.gitignore"],
            "1 1 1 81a4 ./.git/config\n2 1 1 81a4 ./sub/.GIT\n3 1 1 81a4 ./.gitignore\n",
        );
        let listed = parse(&out, Flavour::Gnu).unwrap();
        assert_eq!(listed.entries.keys().collect::<Vec<_>>(), [".gitignore"]);
        assert_eq!(listed.unnamed, ["./.git/config", "./sub/.GIT"]);
    }

    #[test]
    fn a_name_both_searches_list_counts_once_but_a_stat_line_without_a_second_name_is_refused() {
        let twice = "5 1 2 81a4 node_modules/p/package.json\n";
        let out = output(
            "",
            &[b"node_modules/p/package.json", b"./node_modules/p/package.json"],
            &twice.repeat(2),
        );
        let listed = parse(&out, Flavour::Gnu).unwrap();
        assert_eq!(listed.entries.len(), 1, "{listed:?}");
        let once = output("", &[b"a"], "5 1 2 81a4 a\n6 1 2 81a4 a\n");
        assert!(parse(&once, Flavour::Gnu).is_err());
    }

    #[test]
    fn bsd_stat_prints_the_mode_in_octal() {
        let out = output("partial\n", &[b"a"], "7 2 0 100755 a\n");
        let listed = parse(&out, Flavour::Bsd).unwrap();
        assert!(!listed.complete);
        assert_eq!(listed.entries["a"].mode & 0o777, 0o755);
    }

    #[test]
    fn a_change_time_keeps_its_fraction_and_whole_seconds_of_the_listing_second_are_unsure() {
        let out = output(
            "now 1700000005\n",
            &[b"fine", b"old", b"same", b"later"],
            "1 1700000005.012000000 1 100644 fine\n2 1700000004 1 100644 old\n\
             3 1700000005 1 100644 same\n4 1700000006.000000000 1 100644 later\n",
        );
        let listed = parse(&out, Flavour::Bsd).unwrap();
        assert_eq!(listed.now, Some(1_700_000_005));
        assert_eq!(listed.entries["fine"].ctime_ns, 12_000_000);
        assert!(!listed.entries["fine"].unsure());
        assert!(!listed.entries["old"].unsure());
        assert!(listed.entries["same"].unsure());
        assert!(listed.entries["later"].unsure());
        assert_eq!(change_time("5.1234567891"), Some((5, 123_456_789)));
        assert_eq!(change_time("5.x"), None);
    }

    #[test]
    fn a_listing_whose_stat_lines_are_cut_is_not_complete() {
        let out = output("", &[b"./a", b"./b"], "1 1 1 81a4 ./a\n2 1 1 81a4 ./b\n");
        assert!(parse(&out, Flavour::Gnu).unwrap().complete);
        let cut = parse(&out[..out.len() - WHOLE.len() - 5], Flavour::Gnu).unwrap();
        assert_eq!(cut.entries.keys().collect::<Vec<_>>(), ["a"]);
        assert!(!cut.complete, "b may still be there");
    }

    #[test]
    fn a_listing_cut_off_is_an_error() {
        let out = output("", &[b"./a", b"./b"], "");
        assert!(parse(&out[..out.len() - WHOLE.len() - 3], Flavour::Gnu).is_err());
        assert!(parse(b"lock\n", Flavour::Gnu).is_err());
        let twice = output("", &[b"a"], "1 1 1 81a4 a\n1 1 1 81a4 ./a\n");
        assert!(parse(&twice, Flavour::Gnu).is_err());
    }
}
