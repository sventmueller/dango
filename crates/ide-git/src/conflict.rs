//! The versions of a file with a merge conflict that git keeps in the index (E345): the common ancestor at stage 1,
//! our side at stage 2 and theirs at stage 3, each there only where that side has the file.

use std::ffi::OsString;
use std::path::Path;

use crate::diff::literal_args;
use crate::error::{Error, Result};
use crate::path::{nul_fields, relative};
use crate::repo::Repository;
use crate::status::Conflict;
use crate::untrusted::Policy;

/// The versions git holds of one file with a conflict; a side without the file has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictStages {
    pub kind: Conflict,
    /// Stage 1, the version both sides started from.
    pub base: Option<Vec<u8>>,
    /// Stage 2, the version of the branch that was checked out.
    pub ours: Option<Vec<u8>>,
    /// Stage 3, the version of the branch merged in.
    pub theirs: Option<Vec<u8>>,
}

impl Conflict {
    /// The conflict whose stages 1, 2 and 3 are present as given; `None` when none is.
    pub fn of_stages(base: bool, ours: bool, theirs: bool) -> Option<Conflict> {
        Some(match (base, ours, theirs) {
            (true, false, false) => Conflict::BothDeleted,
            (false, true, false) => Conflict::AddedByUs,
            (true, true, false) => Conflict::DeletedByThem,
            (false, false, true) => Conflict::AddedByThem,
            (true, false, true) => Conflict::DeletedByUs,
            (false, true, true) => Conflict::BothAdded,
            (true, true, true) => Conflict::BothModified,
            (false, false, false) => return None,
        })
    }

    /// Whether git keeps a version both sides started from.
    pub fn has_base(self) -> bool {
        matches!(
            self,
            Conflict::BothDeleted | Conflict::DeletedByThem | Conflict::DeletedByUs | Conflict::BothModified
        )
    }

    /// Whether our side has the file.
    pub fn has_ours(self) -> bool {
        matches!(
            self,
            Conflict::AddedByUs | Conflict::DeletedByThem | Conflict::BothAdded | Conflict::BothModified
        )
    }

    /// Whether their side has the file.
    pub fn has_theirs(self) -> bool {
        matches!(
            self,
            Conflict::AddedByThem | Conflict::DeletedByUs | Conflict::BothAdded | Conflict::BothModified
        )
    }

    /// Whether one side deleted the file the other changed, which is settled by keeping or deleting it.
    pub fn is_deletion(self) -> bool {
        matches!(self, Conflict::DeletedByUs | Conflict::DeletedByThem)
    }
}

/// The versions git holds of `path`, a file with a conflict; `None` when it has none. Only in a trusted folder on
/// this Mac (E22): under [`Policy::Untrusted`] and for a remote workspace this reads nothing and answers `None`.
pub fn conflict_stages(repo: &Repository, path: &Path) -> Result<Option<ConflictStages>> {
    if repo.policy() != Policy::Trusted || repo.git().server().is_some() {
        return Ok(None);
    }
    let relative = relative(repo.root(), path)?;
    let mut args = vec!["ls-files".into(), "-u".into(), "-z".into(), "--".into()];
    args.extend(literal_args(&[relative]));
    let listed = repo.git().ok(repo.call(args))?;
    let mut names: [Option<String>; 3] = [None, None, None];
    for record in nul_fields(&listed.stdout) {
        let (stage, name) = entry(record).ok_or_else(|| Error::Unexpected {
            what: String::from_utf8_lossy(record).into_owned(),
        })?;
        if let Some(slot) = stage.checked_sub(1).and_then(|at| names.get_mut(at)) {
            *slot = Some(name);
        }
    }
    let [base, ours, theirs] = &names;
    let Some(kind) = Conflict::of_stages(base.is_some(), ours.is_some(), theirs.is_some()) else {
        return Ok(None);
    };
    let mut bodies = blobs(repo, names.iter().flatten().map(String::as_str))?.into_iter();
    let mut next = |present: bool| if present { bodies.next() } else { None };
    Ok(Some(ConflictStages {
        kind,
        base: next(base.is_some()),
        ours: next(ours.is_some()),
        theirs: next(theirs.is_some()),
    }))
}

/// The contents of the blobs `names`, in order, through one `git cat-file --batch`.
pub(crate) fn blobs<'a>(repo: &Repository, names: impl Iterator<Item = &'a str>) -> Result<Vec<Vec<u8>>> {
    let mut input = Vec::new();
    for name in names {
        input.extend_from_slice(name.as_bytes());
        input.push(b'\n');
    }
    let output = repo.git().ok(repo.call(["cat-file", "--batch"]).input(input))?;
    let mut out = output.stdout.as_slice();
    let mut bodies = Vec::new();
    while !out.is_empty() {
        let unexpected = || Error::Unexpected {
            what: "cat-file output".into(),
        };
        let end = out.iter().position(|&byte| byte == b'\n').ok_or_else(unexpected)?;
        let header = std::str::from_utf8(out.get(..end).unwrap_or_default()).map_err(|_| unexpected())?;
        let mut fields = header.split(' ');
        let (_, kind, size) = (fields.next(), fields.next(), fields.next());
        let size: usize = size.and_then(|size| size.parse().ok()).ok_or_else(unexpected)?;
        if kind != Some("blob") {
            return Err(unexpected());
        }
        bodies.push(out.get(end + 1..end + 1 + size).ok_or_else(unexpected)?.to_vec());
        out = out.get(end + 2 + size..).unwrap_or_default();
    }
    Ok(bodies)
}

/// The stage and the object name of a record of `git ls-files -u -z`: `<mode> <object> <stage>\t<path>`.
fn entry(record: &[u8]) -> Option<(usize, String)> {
    let tab = record.iter().position(|&byte| byte == b'\t')?;
    let head = std::str::from_utf8(record.get(..tab)?).ok()?;
    let mut fields = head.split(' ');
    let (_mode, name, stage) = (fields.next()?, fields.next()?, fields.next()?);
    Some((stage.parse().ok()?, name.to_string()))
}

/// Stages `content` as the version of `path`, a file whose conflict the user settled, whatever the working tree holds
/// by now: the bytes go into git as `git add` would put them, with the mode the index has for the file.
pub fn stage_content(repo: &Repository, path: &Path, content: Vec<u8>) -> Result<()> {
    let relative = relative(repo.root(), path)?;
    let mut target = OsString::from("--path=");
    target.push(&relative);
    let hashed = repo
        .call(["hash-object", "-w", "--stdin"])
        .args([target])
        .input(content);
    let blob = repo.git().ok(hashed)?.text();
    let mode = index_mode(repo, &relative)?;
    let update = repo
        .call(["update-index", "--add", "--cacheinfo", mode.as_str(), blob.as_str()])
        .args([relative.as_os_str()]);
    repo.git().ok(update).map(drop)
}

/// The mode the index has for `relative`: its merged entry's, else ours, theirs or the base's in a conflict, else a
/// plain file's.
fn index_mode(repo: &Repository, relative: &Path) -> Result<String> {
    let mut args: Vec<OsString> = ["ls-files", "--stage", "-z", "--"].map(OsString::from).to_vec();
    args.extend(literal_args(&[relative.to_path_buf()]));
    let listed = repo.git().ok(repo.call(args))?;
    let preferred = nul_fields(&listed.stdout)
        .filter_map(index_entry)
        .min_by_key(|(stage, _)| match stage {
            0 => 0,
            2 => 1,
            3 => 2,
            _ => 3,
        });
    Ok(preferred.map_or_else(|| "100644".to_string(), |(_, mode)| mode))
}

/// The stage and mode of a record of `git ls-files --stage -z`.
fn index_entry(record: &[u8]) -> Option<(u8, String)> {
    let tab = record.iter().position(|&byte| byte == b'\t')?;
    let head = std::str::from_utf8(record.get(..tab)?).ok()?;
    let mut fields = head.split(' ');
    let (mode, _blob, stage) = (fields.next()?, fields.next()?, fields.next()?);
    let octal = !mode.is_empty() && mode.bytes().all(|byte| (b'0'..=b'7').contains(&byte));
    octal.then_some((stage.parse().ok()?, mode.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_set_of_stages_names_the_conflict_git_status_reports() {
        for kind in [
            Conflict::BothDeleted,
            Conflict::AddedByUs,
            Conflict::DeletedByThem,
            Conflict::AddedByThem,
            Conflict::DeletedByUs,
            Conflict::BothAdded,
            Conflict::BothModified,
        ] {
            assert_eq!(
                Conflict::of_stages(kind.has_base(), kind.has_ours(), kind.has_theirs()),
                Some(kind)
            );
        }
        assert_eq!(Conflict::of_stages(false, false, false), None);
        assert!(Conflict::DeletedByUs.is_deletion() && !Conflict::BothAdded.is_deletion());
    }

    #[test]
    fn a_record_of_the_unmerged_files_gives_its_stage_and_object() {
        assert_eq!(
            entry(b"100644 0123abcd 2\tdir/a file.txt"),
            Some((2, "0123abcd".to_string()))
        );
        assert_eq!(entry(b"no tab here"), None);
    }
}
