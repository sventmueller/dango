use std::os::unix::fs::symlink;

use ide_core::lane::Lane;
use ide_core::testing::Scratch;
use ide_document::StoreError;

use super::*;

const KIND: PromptKind = PromptKind::Build;

/// A machine with its folder and the copy of it here, which it alone writes.
struct Machine {
    lane: Lane,
    there: Scratch,
    copy: Scratch,
    refuses: Option<io::ErrorKind>,
}

impl Machine {
    fn new(name: &str) -> Machine {
        Machine {
            lane: Lane::new("template-machine", 1, 8),
            there: Scratch::new(&format!("{name}-there")),
            copy: Scratch::new(&format!("{name}-copy")),
            refuses: None,
        }
    }

    /// The template's file there, in its folder.
    fn template(&self) -> PathBuf {
        let path = path(self.there.path(), KIND);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }

    fn make(&self) -> io::Result<()> {
        make_there(self, self.copy.path(), KIND, "Build {{title}}")
    }

    fn there(&self, path: &Path) -> PathBuf {
        self.there.path().join(path.strip_prefix(self.copy.path()).unwrap())
    }

    fn follow(&self, path: &Path) {
        if let Ok(bytes) = std::fs::read(self.there(path)) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
    }
}

impl Store for Machine {
    fn lane(&self) -> &Lane {
        &self.lane
    }

    fn write(&self, path: &Path, bytes: &[u8], expected: Option<Checksum>) -> Result<(), StoreError> {
        let there = self.there(path);
        let now = std::fs::read(&there).ok().map(|held| Checksum::of(&held));
        let differs = expected.is_some() && now != expected;
        if !differs {
            std::fs::write(&there, bytes)?;
        }
        self.follow(path);
        if differs { Err(StoreError::Changed) } else { Ok(()) }
    }

    fn create(&self, path: &Path, new: New<'_>) -> io::Result<()> {
        if let Some(kind) = self.refuses {
            return Err(kind.into());
        }
        let there = self.there(path);
        match new {
            New::Folder => std::fs::create_dir(there),
            New::File(bytes) => {
                write_new(&there, std::str::from_utf8(bytes).unwrap())?;
                self.follow(path);
                Ok(())
            }
        }
    }

    fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn delete(&self, _path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn holds(&self, path: &Path) -> bool {
        path.exists()
    }
}

#[test]
fn a_machine_without_the_template_gets_it_and_the_copy_follows() {
    let machine = Machine::new("template-none");
    machine.make().unwrap();
    for root in [&machine.there, &machine.copy] {
        assert_eq!(
            std::fs::read_to_string(path(root.path(), KIND)).unwrap(),
            "Build {{title}}"
        );
    }
}

#[test]
fn a_template_only_the_machine_has_comes_into_the_copy_as_it_is() {
    for held in ["Theirs", ""] {
        let machine = Machine::new("template-theirs");
        std::fs::write(machine.template(), held).unwrap();
        machine.make().unwrap();
        for root in [&machine.there, &machine.copy] {
            assert_eq!(std::fs::read_to_string(path(root.path(), KIND)).unwrap(), held);
        }
    }
}

#[test]
fn a_link_on_the_machine_that_leads_nowhere_stays_and_is_said() {
    let machine = Machine::new("template-link");
    let elsewhere = machine.there.path().join("elsewhere.md");
    symlink(&elsewhere, machine.template()).unwrap();
    assert_eq!(machine.make().unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert!(!elsewhere.exists());
    assert!(machine.template().is_symlink());
}

#[test]
fn a_machine_that_refuses_leaves_the_copy_as_it_is_and_says_why() {
    let mut machine = Machine::new("template-refused");
    machine.refuses = Some(io::ErrorKind::PermissionDenied);
    assert_eq!(machine.make().unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(std::fs::read_dir(machine.copy.path()).unwrap().count(), 0);
}

#[test]
fn a_template_the_copy_holds_asks_the_machine_nothing() {
    let mut machine = Machine::new("template-held");
    machine.make().unwrap();
    machine.refuses = Some(io::ErrorKind::NotConnected);
    machine.make().unwrap();
}

#[test]
fn a_template_is_not_written_into_a_missing_folder() {
    let dir = Scratch::new("template-missing");
    let folder = dir.path().join("gone");
    assert!(write_new(&folder.join("build.md"), "Build").is_err());
    assert!(!folder.exists());
}

#[test]
fn a_template_here_is_written_only_where_nothing_stands() {
    let dir = Scratch::new("template-here");
    let file = path(dir.path(), KIND);
    for text in ["Build {{title}}", "other"] {
        make_here(&file, text).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Build {{title}}");
    }
    assert!(write_new(&file, "other").is_err());
    let elsewhere = dir.path().join("elsewhere.md");
    let link = path(dir.path(), PromptKind::Review);
    symlink(&elsewhere, &link).unwrap();
    assert!(make_here(&link, "Review").is_err());
    assert!(!elsewhere.exists(), "nothing is written where a dangling link leads");
}
