//! Reading the tar stream the archive job sends (E210), in own code rather than a `tar` of this Mac: GNU's long names,
//! pax headers, archives one after the other as `xargs` makes them, and nothing trusted. A path is kept only relative,
//! without `..`, and as the copy asked for it; what is neither a file nor a link is refused.

use ide_base::tar::{BLOCK, Damage, Header, Names};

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
    let mut names = Names::default();
    let mut rest = bytes;
    while let Some((block, after)) = rest.split_first_chunk::<BLOCK>() {
        rest = after;
        if block.iter().all(|byte| *byte == 0) {
            continue;
        }
        let header = match Header::read(block) {
            Ok(header) => header,
            Err(Damage::Checksum) => return (found, Some(Broken("a header's checksum is wrong".into()))),
            Err(Damage::Number) => {
                return (
                    found,
                    Some(Broken("a header holds something else than a number".into())),
                );
            }
        };
        let size = usize::try_from(header.size).unwrap_or(usize::MAX);
        let Some((data, after)) = rest.split_at_checked(size) else {
            return (found, Some(Broken("the archive is cut off".into())));
        };
        let padding = size.next_multiple_of(BLOCK) - size;
        rest = after.get(padding..).unwrap_or_default();
        if header.is_extension() {
            names.extend(&header, data);
            continue;
        }
        let Header {
            name: path,
            link: target,
            kind,
            ..
        } = names.apply(header);
        found.push(match kind {
            b'0' | 0 | b'7' => Member::File { path, data },
            b'2' => Member::Link { path, target },
            b'1' => Member::Hard { path, target },
            _ => Member::Other { path },
        });
    }
    (found, None)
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
    use ide_base::tar::testing;

    use super::*;

    /// An archive of `members`: path, kind, content and link target.
    pub(crate) fn archive(members: &[(&str, u8, &[u8], &str)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (path, kind, data, target) in members {
            bytes.extend(testing::entry(path, *kind, data, target, 0o644));
        }
        bytes.extend(testing::end());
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
