use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use ide_core::lane::Lane;
use ide_core::testing::Scratch;

use super::*;

const OLD: &[u8] = b"[limits]\nreview_rounds = 1\n";
const THEIRS: &[u8] = b"[limits]\nreview_rounds = 2\n";
const MINE: &[u8] = b"[limits]\nreview_rounds = 3\n";

/// A project folder whose workflow file holds `bytes`, if any, with the file's path.
fn project(name: &str, bytes: Option<&[u8]>) -> (Scratch, PathBuf) {
    let dir = Scratch::new(name);
    let path = dir.path().join(WORKFLOW_FILE);
    if let Some(bytes) = bytes {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
    }
    (dir, path)
}

#[test]
fn a_file_changed_since_the_dialog_opened_is_kept_until_the_user_overwrites_it() {
    let (dir, path) = project("wf-changed", Some(OLD));
    let opened = Opened::read(dir.path());
    assert_eq!(opened.text().map(str::as_bytes), Some(OLD));
    std::fs::write(&path, THEIRS).unwrap();
    assert_eq!(
        write_here(&path, MINE, &opened, OnChange::Refuse),
        Err(Unsaved::Changed)
    );
    assert_eq!(std::fs::read(&path).unwrap(), THEIRS);
    assert_eq!(write_here(&path, MINE, &opened, OnChange::Overwrite), Ok(()));
    assert_eq!(std::fs::read(&path).unwrap(), MINE);
}

#[test]
fn a_file_that_came_or_went_meanwhile_counts_as_changed() {
    let (dir, path) = project("wf-came", None);
    let opened = Opened::read(dir.path());
    assert_eq!((opened.text(), opened.unread()), (None, None));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, THEIRS).unwrap();
    assert_eq!(
        write_here(&path, MINE, &opened, OnChange::Refuse),
        Err(Unsaved::Changed)
    );
    let opened = Opened::read(dir.path());
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        write_here(&path, MINE, &opened, OnChange::Refuse),
        Err(Unsaved::Changed)
    );
    assert!(!path.exists());
}

#[test]
fn the_first_save_makes_the_folder_and_a_later_one_keeps_the_files_mode_and_link() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = project("wf-first", None);
    let opened = Opened::read(dir.path());
    assert_eq!(write_here(&path, OLD, &opened, OnChange::Refuse), Ok(()));
    assert_eq!(std::fs::read(&path).unwrap(), OLD);
    let shared = dir.path().join("shared.toml");
    std::fs::rename(&path, &shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink(&shared, &path).unwrap();
    let opened = Opened::read(dir.path());
    assert_eq!(write_here(&path, MINE, &opened, OnChange::Refuse), Ok(()));
    assert_eq!(std::fs::read(&shared).unwrap(), MINE);
    assert!(path.symlink_metadata().unwrap().is_symlink());
    assert_eq!(std::fs::metadata(&shared).unwrap().permissions().mode() & 0o777, 0o640);
}

#[test]
fn a_file_that_is_no_text_is_not_replaced_unasked() {
    let (dir, path) = project("wf-binary", Some(b"\xff\xfe"));
    let opened = Opened::read(dir.path());
    assert_eq!(opened.text(), None);
    assert!(
        opened.unread().is_some(),
        "a missing file and one it cannot read differ"
    );
    assert_eq!(
        write_here(&path, MINE, &opened, OnChange::Refuse),
        Err(Unsaved::Changed)
    );
}

/// A machine's files by path, a folder holding nothing.
struct Machine {
    lane: Lane,
    files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
}

impl Machine {
    fn holding(path: &Path, bytes: Option<&[u8]>) -> Machine {
        let files = bytes.map(|bytes| {
            [
                (path.parent().unwrap().to_path_buf(), Vec::new()),
                (path.to_path_buf(), bytes.to_vec()),
            ]
        });
        Machine {
            lane: Lane::new("wf-machine", 1, 8),
            files: Mutex::new(files.into_iter().flatten().collect()),
        }
    }

    fn held(&self, path: &Path) -> Option<Vec<u8>> {
        self.files.lock().unwrap().get(path).cloned()
    }
}

impl Store for Machine {
    fn lane(&self) -> &Lane {
        &self.lane
    }

    fn write(&self, path: &Path, bytes: &[u8], expected: Option<Checksum>) -> Result<(), StoreError> {
        let mut files = self.files.lock().unwrap();
        let now = files.get(path).map(|held| Checksum::of(held));
        if expected.is_some() && now != expected && now != Some(Checksum::of(bytes)) {
            return Err(StoreError::Changed);
        }
        files.insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn create(&self, path: &Path, new: New<'_>) -> io::Result<()> {
        let mut files = self.files.lock().unwrap();
        if files.contains_key(path) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if path.ends_with(WORKFLOW_FILE) && !files.contains_key(path.parent().unwrap()) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let bytes = if let New::File(bytes) = new { bytes } else { &[] };
        files.insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn delete(&self, _path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn holds(&self, path: &Path) -> bool {
        self.held(path).is_some()
    }
}

#[test]
fn a_machines_file_is_written_only_over_what_the_dialog_read() {
    let path = Path::new("/copy").join(WORKFLOW_FILE);
    let machine = Machine::holding(&path, Some(THEIRS));
    let stale = Opened {
        text: None,
        held: Some(Checksum::of(OLD)),
        unread: None,
    };
    for opened in [stale, Opened::default()] {
        assert_eq!(
            write_there(&machine, &path, MINE, &opened, OnChange::Refuse),
            Err(Unsaved::Changed)
        );
        assert_eq!(machine.held(&path).as_deref(), Some(THEIRS));
    }
    let overwritten = write_there(&machine, &path, MINE, &Opened::default(), OnChange::Overwrite);
    assert_eq!(overwritten, Ok(()));
    assert_eq!(machine.held(&path).as_deref(), Some(MINE));
}

#[test]
fn a_machine_without_the_file_gets_it_with_its_folder() {
    let path = Path::new("/copy").join(WORKFLOW_FILE);
    let machine = Machine::holding(&path, None);
    let saved = write_there(&machine, &path, MINE, &Opened::default(), OnChange::Refuse);
    assert_eq!(saved, Ok(()));
    assert_eq!(machine.held(&path).as_deref(), Some(MINE));
}
