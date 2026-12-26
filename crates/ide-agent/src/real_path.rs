//! Where a path really leads, whatever exists of it.

use std::path::{Component, Path, PathBuf};

/// How many links one path may lead through before it names nothing; macOS itself follows 32.
const MAX_LINKS: usize = 40;

/// `path` with `.` and `..` resolved by name and symbolic links resolved through its longest existing part, also a
/// link to something that does not exist yet, which a write through it would create; empty when its links do not end.
pub(crate) fn real(path: &Path) -> PathBuf {
    let mut plain = lexical(path);
    for _ in 0..=MAX_LINKS {
        let mut existing = plain.clone();
        let mut rest = Vec::new();
        while std::fs::symlink_metadata(&existing).is_err() {
            let Some(name) = existing.file_name().map(std::ffi::OsStr::to_os_string) else {
                break;
            };
            rest.push(name);
            if !existing.pop() {
                break;
            }
        }
        let mut out = match existing.canonicalize() {
            Ok(real) => real,
            Err(_) => match dangling_target(&existing) {
                Some(target) => {
                    plain = target;
                    plain.extend(rest.iter().rev());
                    continue;
                }
                None => existing,
            },
        };
        out.extend(rest.iter().rev());
        return out;
    }
    PathBuf::new()
}

/// Where the link at `link`, which does not resolve, points: its target against the real folder it lies in; `None`
/// where it is no link.
fn dangling_target(link: &Path) -> Option<PathBuf> {
    let target = std::fs::read_link(link).ok()?;
    let folder = link.parent()?.canonicalize().ok()?;
    Some(lexical(&folder.join(target)))
}

/// `path` with `.` and `..` resolved by name.
fn lexical(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            other => plain.push(other),
        }
    }
    plain
}
