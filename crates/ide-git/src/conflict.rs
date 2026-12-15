//! The versions of a file with a merge conflict that git keeps in the index (E345): the common ancestor at stage 1,
//! our side at stage 2 and theirs at stage 3, each there only where that side has the file.

use std::path::Path;

use crate::diff::literal_args;
use crate::error::{Error, Result};
use crate::neutral::Policy;
use crate::path::{nul_fields, relative};
use crate::repo::Repository;
use crate::status::Conflict;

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
fn blobs<'a>(repo: &Repository, names: impl Iterator<Item = &'a str>) -> Result<Vec<Vec<u8>>> {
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
