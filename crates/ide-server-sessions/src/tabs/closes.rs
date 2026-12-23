//! The journal of the tabs the Mac closed whose close their server has not taken yet, on disk so that a close outlives
//! the app (E438, C11).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use ide_core::lane::DISK;

use super::plan::Closing;

/// Reads the journal off the main thread; `then` hears it on it, `None` where the read was interrupted. Whether the
/// disk took the work.
pub fn load(then: impl FnOnce(Option<io::Result<HashSet<Closing>>>) + 'static) -> bool {
    DISK.ask(|| read_file(&path()), crate::on_main(then)).is_ok()
}

fn path() -> PathBuf {
    ide_core::paths::data_dir().join("server-tab-closes.json")
}

/// Writes the closes `added` to the journal and takes `removed` out of it off the main thread; `then` hears on it how
/// that went. An error says that the disk takes no more work now.
pub fn change(
    added: HashSet<Closing>,
    removed: HashSet<Closing>,
    then: impl FnOnce(io::Result<()>) + 'static,
) -> io::Result<()> {
    let then = crate::on_main(then);
    DISK.ask(
        move || update_file(&path(), added, &removed),
        move |result| then(result.unwrap_or_else(|| Err(io::Error::other("tab close write was interrupted")))),
    )
    .map_err(|_| {
        io::Error::other(splat_i18n::t(
            "Die App ist gerade ausgelastet. Versuch es gleich noch einmal.",
        ))
    })
}

fn read_file(path: &Path) -> io::Result<HashSet<Closing>> {
    let Some(bytes) = atomic_write::read(path)? else {
        return Ok(HashSet::new());
    };
    match serde_json::from_slice(&bytes) {
        Ok(requests) => Ok(requests),
        // A valid document in a different format may belong to a newer app.
        Err(error) if serde_json::from_slice::<serde_json::Value>(&bytes).is_ok() => {
            Err(io::Error::new(io::ErrorKind::InvalidData, error))
        }
        Err(error) => {
            let backup = atomic_write::keep_bad(path)?;
            atomic_write::write_json(path, &Vec::<Closing>::new())?;
            ide_core::diag::report(
                "recovering tab closes",
                format!("{error}, original kept at {}", backup.display()),
            );
            Ok(HashSet::new())
        }
    }
}

/// Updates the existing journal on the single disk lane so additions and acknowledgements cannot overwrite each other.
fn update_file(path: &Path, added: HashSet<Closing>, removed: &HashSet<Closing>) -> io::Result<()> {
    let mut requests = read_file(path)?;
    requests.retain(|request| !removed.contains(request));
    requests.extend(added);
    let mut requests: Vec<_> = requests.into_iter().collect();
    requests.sort_by(|a, b| (&a.server, &a.workspace, &a.id).cmp(&(&b.server, &b.workspace, &b.id)));
    atomic_write::write_json(path, &requests)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::Scratch;

    fn request(id: &str) -> Closing {
        Closing {
            server: None,
            workspace: "workspace".into(),
            id: id.into(),
        }
    }

    #[test]
    fn new_closes_merge_with_old_ones_and_only_confirmed_closes_are_removed() {
        let scratch = Scratch::new("tab-close-journal");
        let path = scratch.path().join("closes.json");
        let first = request("first");
        let second = request("second");
        atomic_write::write_json(&path, &[&first]).unwrap();
        update_file(&path, HashSet::from([second.clone()]), &HashSet::new()).unwrap();
        assert_eq!(
            read_file(&path).unwrap(),
            HashSet::from([first.clone(), second.clone()])
        );
        update_file(&path, HashSet::new(), &HashSet::from([first])).unwrap();
        assert_eq!(read_file(&path).unwrap(), HashSet::from([second]));
    }

    #[test]
    fn malformed_json_is_preserved_before_new_closes_are_recorded() {
        let scratch = Scratch::new("tab-close-recover");
        let path = scratch.path().join("closes.json");
        let bad = atomic_write::bad_copy(&path);
        std::fs::write(&bad, b"older").unwrap();
        std::fs::write(&path, b"{broken").unwrap();
        let new = HashSet::from([request("new")]);
        update_file(&path, new.clone(), &HashSet::new()).unwrap();
        assert_eq!(std::fs::read(&bad).unwrap(), b"older");
        assert_eq!(std::fs::read(bad.with_extension("bad.1")).unwrap(), b"{broken");
        assert_eq!(read_file(&path).unwrap(), new);
    }

    #[test]
    fn an_unknown_journal_format_refuses_new_closes_and_keeps_its_contents() {
        let scratch = Scratch::new("tab-close-damaged");
        let path = scratch.path().join("closes.json");
        let damaged = br#"{"version":42}"#;
        std::fs::write(&path, damaged).unwrap();
        let result = update_file(&path, HashSet::from([request("new")]), &HashSet::new());
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(std::fs::read(&path).unwrap(), damaged);
    }
}
