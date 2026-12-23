//! Reading the tar stream the archive job sends (E210), in own code rather than a `tar` of this Mac: GNU's long names,
//! pax headers, archives one after the other as `xargs` makes them, and nothing trusted. A path is kept only relative,
//! without `..`, and as the copy asked for it; what is neither a file nor a link is refused.

use std::collections::BTreeMap;

const BLOCK: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Member<'a> {
    /// A regular file with its bytes.
    File { path: String, data: &'a [u8] },
    /// A symbolic link with its target as written.
    Link { path: String, target: String },
    /// A second name of a file earlier in the archive.
    Hard { path: String, target: String },
    /// A folder, device, pipe or anything else, which the copy refuses.
    Other { path: String },
}

impl Member<'_> {
    pub(crate) fn path(&self) -> &str {
        match self {
            Member::File { path, .. }
            | Member::Link { path, .. }
            | Member::Hard { path, .. }
            | Member::Other { path } => path,
        }
    }
}

/// Why an archive cannot be read on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Broken(pub(crate) String);

/// The members of `bytes`, their paths as the archive wrote them; a header that does not add up ends the reading with
/// what came before it and the reason.
pub(crate) fn members(bytes: &[u8]) -> (Vec<Member<'_>>, Option<Broken>) {
    let mut found = Vec::new();
    let mut at = 0;
    let mut long_name: Option<String> = None;
    let mut long_link: Option<String> = None;
    let mut pax: BTreeMap<String, String> = BTreeMap::new();
    while at + BLOCK <= bytes.len() {
        let header = &bytes[at..at + BLOCK];
        at += BLOCK;
        if header.iter().all(|b| *b == 0) {
            continue;
        }
        if !checksum_holds(header) {
            return (found, Some(Broken("a header's checksum is wrong".into())));
        }
        let Some(size) = number(&header[124..136]).and_then(|n| usize::try_from(n).ok()) else {
            return (found, Some(Broken("a header's size is unreadable".into())));
        };
        let Some(data) = at.checked_add(size).and_then(|end| bytes.get(at..end)) else {
            return (found, Some(Broken("the archive is cut off".into())));
        };
        at += size.div_ceil(BLOCK) * BLOCK;
        let kind = header[156];
        match kind {
            b'L' => long_name = Some(text(data)),
            b'K' => long_link = Some(text(data)),
            b'x' => pax = records(data),
            b'g' => {}
            _ => {
                let path = pax
                    .remove("path")
                    .or_else(|| long_name.take())
                    .unwrap_or_else(|| name(header));
                let target = pax
                    .remove("linkpath")
                    .or_else(|| long_link.take())
                    .unwrap_or_else(|| text(&header[157..257]));
                pax.clear();
                long_name = None;
                long_link = None;
                found.push(match kind {
                    b'0' | 0 | b'7' => Member::File { path, data },
                    b'2' => Member::Link { path, target },
                    b'1' => Member::Hard { path, target },
                    _ => Member::Other { path },
                });
            }
        }
    }
    (found, None)
}

/// The name of a ustar header: its prefix and name.
fn name(header: &[u8]) -> String {
    let own = text(&header[..100]);
    let ustar = &header[257..262] == b"ustar";
    let prefix = if ustar { text(&header[345..500]) } else { String::new() };
    if prefix.is_empty() {
        own
    } else {
        format!("{prefix}/{own}")
    }
}

/// A field up to its first NUL, as UTF-8 where it is; other bytes become replacement characters, which no listed name
/// has, so such a member is refused.
fn text(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// A numeric field: octal digits, or GNU's base-256 with the top bit set.
fn number(field: &[u8]) -> Option<u64> {
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        let mut value: u64 = u64::from(field[0] & 0x7f);
        for byte in &field[1..] {
            value = value.checked_mul(256)?.checked_add(u64::from(*byte))?;
        }
        return Some(value);
    }
    let digits = text(field);
    let digits = digits.trim_matches(|c: char| c == ' ' || c == '\0');
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(digits, 8).ok()
}

fn checksum_holds(header: &[u8]) -> bool {
    let Some(stored) = number(&header[148..156]) else {
        return false;
    };
    let unsigned: u64 = header
        .iter()
        .enumerate()
        .map(|(i, b)| if (148..156).contains(&i) { 32 } else { u64::from(*b) })
        .sum();
    let signed: i64 = header
        .iter()
        .enumerate()
        .map(|(i, b)| {
            if (148..156).contains(&i) {
                32
            } else {
                i64::from(i8::from_ne_bytes([*b]))
            }
        })
        .sum();
    stored == unsigned || i64::try_from(stored).is_ok_and(|stored| stored == signed)
}

/// The records of a pax header: `length key=value\n` each.
fn records(data: &[u8]) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut at = 0;
    while at < data.len() {
        let Some(space) = data[at..].iter().position(|b| *b == b' ') else {
            break;
        };
        let Some(length) = std::str::from_utf8(&data[at..at + space])
            .ok()
            .and_then(|n| n.parse::<usize>().ok())
        else {
            break;
        };
        let Some(record) = data.get(at + space + 1..at + length) else {
            break;
        };
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        if let Some(equals) = record.iter().position(|b| *b == b'=')
            && let (Ok(key), Ok(value)) = (
                std::str::from_utf8(&record[..equals]),
                std::str::from_utf8(&record[equals + 1..]),
            )
        {
            found.insert(key.to_string(), value.to_string());
        }
        if length == 0 {
            break;
        }
        at += length;
    }
    found
}

/// `path` relative to the copy's root, as the listing names it: no absolute path, no `..`, no empty or NUL part and
/// nothing of a `.git`.
pub(crate) fn safe(path: &str) -> Option<String> {
    let path = crate::list::relative(path);
    if path.is_empty() || path.starts_with('/') || path.contains('\0') {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|part| *part != ".").collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == ".." || crate::git_name::is_git_name(part))
    {
        return None;
    }
    Some(parts.join("/"))
}

/// Whether the link at `path` with `target` leads to a place inside the copy whatever other links the copy has now or
/// gets later: relative, climbing only at its start and never above the root.
///
/// A `..` after a name climbs from wherever that name leads, which another link decides, so such a target is refused.
/// Without one, the climb starts in the folder that holds the link, a real one since no write goes through a link, and
/// every name after it leads to a file, a folder or a link held to the same rule.
pub(crate) fn link_stays_inside(path: &str, target: &str) -> bool {
    if target.is_empty() || target.starts_with('/') || target.contains('\0') {
        return false;
    }
    let mut depth = path.split('/').count().saturating_sub(1);
    let mut named = false;
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." if named || depth == 0 => return false,
            ".." => depth -= 1,
            _ => named = true,
        }
    }
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A ustar header for `path` of `kind` with `size` bytes and the link `target`.
    pub(crate) fn header(path: &str, kind: u8, size: usize, target: &str) -> Vec<u8> {
        let mut block = vec![0u8; BLOCK];
        block[..path.len().min(100)].copy_from_slice(&path.as_bytes()[..path.len().min(100)]);
        block[100..107].copy_from_slice(b"0000644");
        block[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        block[156] = kind;
        block[157..157 + target.len()].copy_from_slice(target.as_bytes());
        block[257..263].copy_from_slice(b"ustar\0");
        block[263..265].copy_from_slice(b"00");
        block[148..156].copy_from_slice(b"        ");
        let sum: u32 = block.iter().map(|b| u32::from(*b)).sum();
        block[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        block
    }

    /// An archive of `members`: path, kind, content and link target.
    pub(crate) fn archive(members: &[(&str, u8, &[u8], &str)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (path, kind, data, target) in members {
            bytes.extend(header(path, *kind, data.len(), target));
            bytes.extend_from_slice(data);
            bytes.resize(bytes.len().div_ceil(BLOCK) * BLOCK, 0);
        }
        bytes.extend(vec![0u8; BLOCK * 2]);
        bytes
    }

    #[test]
    fn files_links_and_long_names_are_read_across_concatenated_archives() {
        let long = format!("./{}/deep.rs", "d".repeat(120));
        let mut bytes = archive(&[("./a.rs", b'0', b"fn a() {}\n", ""), ("./l", b'2', b"", "a.rs")]);
        bytes.extend(archive(&[
            ("././@LongLink", b'L', long.as_bytes(), ""),
            ("ignored", b'0', b"x", ""),
        ]));
        let (found, broken) = members(&bytes);
        assert_eq!(broken, None);
        assert_eq!(
            found,
            vec![
                Member::File {
                    path: "./a.rs".into(),
                    data: b"fn a() {}\n"
                },
                Member::Link {
                    path: "./l".into(),
                    target: "a.rs".into()
                },
                Member::File { path: long, data: b"x" },
            ]
        );
    }

    #[test]
    fn a_pax_header_names_the_next_member() {
        let record = "21 path=ü/long name\n";
        let bytes = archive(&[("PaxHeader/x", b'x', record.as_bytes(), ""), ("x", b'0', b"y", "")]);
        let (found, _) = members(&bytes);
        assert_eq!(found[0].path(), "ü/long name");
    }

    #[test]
    fn a_broken_or_cut_off_archive_keeps_what_came_before() {
        let mut bytes = archive(&[("a", b'0', b"1", ""), ("b", b'0', &[7u8; 2000], "")]);
        bytes.truncate(BLOCK * 3);
        let (found, broken) = members(&bytes);
        assert_eq!(found.len(), 1);
        assert!(broken.is_some());
        let mut wrong = archive(&[("a", b'0', b"1", "")]);
        wrong[0] = b'b';
        assert!(members(&wrong).1.is_some(), "a wrong checksum stops");
    }

    #[test]
    fn only_relative_paths_without_climbing_are_safe() {
        assert_eq!(safe("./src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(safe("src/./a.rs").as_deref(), Some("src/a.rs"));
        for bad in ["/etc/passwd", "../x", "a/../../x", "a//b", "", "./", "a/\0"] {
            assert_eq!(safe(bad), None, "{bad:?}");
        }
        assert!(link_stays_inside("a/l", "../b"));
        assert!(link_stays_inside("l", "a/./b"));
        assert!(!link_stays_inside("l", "../x"));
        assert!(!link_stays_inside("a/l", "../../x"));
        assert!(!link_stays_inside("l", "/etc"));
        assert!(!link_stays_inside("l", ""));
    }

    #[test]
    fn nothing_a_volume_takes_for_git_is_safe() {
        for bad in [
            ".git",
            ".git/config",
            "vendor/sub/.git",
            ".GIT/config",
            ".g\u{200c}it/config",
            "\u{feff}.Gi\u{206f}t/hooks/pre-commit",
            ".git./config",
            ".git . ",
            "GIT~1/config",
            ".git::$INDEX_ALLOCATION/config",
            ".git\\config",
        ] {
            assert_eq!(safe(bad), None, "{bad:?}");
        }
        for good in [
            ".gitignore",
            ".gitmodules",
            ".github/x.yml",
            "git/a",
            "a.git",
            "x.git/config",
            "git~2",
        ] {
            assert_eq!(safe(good).as_deref(), Some(good));
        }
    }

    #[test]
    fn a_link_climbs_only_before_its_first_name_as_another_link_may_take_that_name() {
        assert!(link_stays_inside("x/y/d", "../.."));
        assert!(link_stays_inside("x/y/l", ".././../secret"));
        assert!(!link_stays_inside("x/y/l", "d/../../secret"));
        assert!(!link_stays_inside("x/y/l", "../d/../secret"));
        assert!(!link_stays_inside("x/y/l", "d/.."));
    }
}
