//! What an iPhone app for TestFlight is built from: other sessions work in the same checkout, so the upload goes ahead
//! only if nothing changed while the app was built.

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::git::Git;
use crate::*;

/// The variable that names the fingerprint of the released content, which alone a deploy lets the app be built from.
pub(crate) const RELEASED: &str = "XTASK_RELEASED_CONTENT";

/// The content of the checkout as the build of the app began.
pub(super) struct Source {
    since: Duration,
    fingerprint: String,
    /// The recorded messages of the protocol the app speaks.
    pub(super) messages: String,
}

impl Source {
    /// The checkout `git` as it is now; an error where it does not hold the content `released`, if one is named.
    pub(super) fn of(sh: &mut dyn Shell, git: &Git, released: Option<&str>) -> Result<Source, String> {
        // Taken before the content is read, so that no change after it goes unnoticed.
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let fingerprint = match released {
            Some(released) => {
                holds(sh, git, released)?;
                released.to_string()
            }
            None => seal::fingerprint(sh, git, seal::Content::WorkingTree)?,
        };
        Ok(Source {
            since,
            fingerprint,
            messages: released::messages(sh, git.dir())?,
        })
    }

    /// Refuses once anything the app may be built from is not as it was or was written since, even with the same
    /// content.
    pub(super) fn unchanged(&self, sh: &mut dyn Shell, git: &Git) -> Result<(), String> {
        if seal::fingerprint(sh, git, seal::Content::WorkingTree)? != self.fingerprint {
            return Err("the source changed while the iPhone app was built; nothing was uploaded".into());
        }
        let siblings = seal::SIBLINGS.map(|name| git.sibling(name));
        for checkout in std::iter::once(git).chain(siblings.iter().filter(|sibling| sibling.dir().exists())) {
            let listed = checkout.output(sh, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"])?;
            for file in listed.split('\0').filter(|file| !file.is_empty()) {
                let path = checkout.dir().join(file);
                if changed(&path).is_some_and(|at| at > self.since) {
                    return Err(format!(
                        "{} was written while the iPhone app was built; nothing was uploaded",
                        path.display()
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Refuses unless `main` is checked out with everything committed and holds the released content `fingerprint`.
pub(crate) fn holds(sh: &mut dyn Shell, git: &Git, fingerprint: &str) -> Result<(), String> {
    if seal::ready(sh, git)? == fingerprint {
        Ok(())
    } else {
        Err("the checkout no longer holds the released content".into())
    }
}

/// When the file at `path` last changed, since 1970: its change time, which unlike the modification time no program can
/// set back.
fn changed(path: &Path) -> Option<Duration> {
    let meta = path.symlink_metadata().ok()?;
    let seconds = u64::try_from(meta.ctime()).ok()?;
    let nanos = u32::try_from(meta.ctime_nsec()).ok()?;
    Some(Duration::new(seconds, nanos))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository with the recorded messages of a protocol.
    fn checkout(name: &str) -> (std::path::PathBuf, Git) {
        let (dir, git) = seal::tests::repository(name);
        let list = git.dir().join(released::FILE);
        std::fs::create_dir_all(list.with_file_name("6")).unwrap();
        std::fs::write(list.with_file_name("6").join("calls.json"), "{}\n").unwrap();
        std::fs::write(&list, "").unwrap();
        git.output(&mut System, &["add", "--all"]).unwrap();
        git.output(&mut System, &["commit", "--quiet", "--no-gpg-sign", "-m", "protocol"])
            .unwrap();
        (dir, git)
    }

    #[test]
    fn an_app_is_uploaded_only_if_nothing_was_written_while_it_was_built() {
        let (dir, git) = checkout("companion-source");
        let source = Source::of(&mut System, &git, None).unwrap();
        assert!(source.messages.contains("6/calls.json"), "{}", source.messages);
        source.unchanged(&mut System, &git).unwrap();
        let file = git.dir().join("a.txt");
        let before = std::fs::read(&file).unwrap();
        std::fs::write(&file, "work of another session\n").unwrap();
        let error = source.unchanged(&mut System, &git).unwrap_err();
        assert!(error.starts_with("the source changed"), "{error}");
        std::fs::write(&file, before).unwrap();
        let error = source.unchanged(&mut System, &git).unwrap_err();
        assert!(error.contains("a.txt was written while"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_releases_app_is_built_from_the_released_content_alone() {
        let (dir, git) = checkout("companion-source-released");
        let released = seal::fingerprint(&mut System, &git, seal::Content::Head).unwrap();
        Source::of(&mut System, &git, Some(&released)).unwrap();
        std::fs::write(git.dir().join("a.txt"), "work of another session\n").unwrap();
        assert!(Source::of(&mut System, &git, Some(&released)).is_err());
        git.output(&mut System, &["commit", "--quiet", "--no-gpg-sign", "-am", "more"])
            .unwrap();
        let error = Source::of(&mut System, &git, Some(&released)).err().unwrap();
        assert_eq!(error, "the checkout no longer holds the released content");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
