//! Saving in generated orders: edits, saves, writes and deletions of another program between and amid them, failures
//! at each step and undo, checked after each against what the file and the document must hold (E528).

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

use ide_core::testing::scratch;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;
use crate::disk::Moment;
use crate::{Edit, Outcome};

/// What another program or the system does.
#[derive(Debug, Clone, Copy)]
enum Meddling {
    Write,
    /// Puts a new file in the place of the old one, as editors and git do.
    Replace,
    /// Writes what the file holds already.
    Touch,
    Delete,
    /// The write fails there; only amid a save.
    Fail,
}

#[derive(Debug, Clone)]
enum Step {
    Edit(usize, usize, String),
    Undo,
    /// Saves, with what happens at a moment of it, and whether the user types on meanwhile.
    Save(Option<(Moment, Meddling)>, bool),
    Outside(Meddling),
    /// Looks at the file and follows it; of changes on both sides, keeps the document's text if `true` and settles
    /// nothing else.
    Look(bool),
}

fn step() -> impl Strategy<Value = Step> {
    let moment = prop_oneof![Just(Moment::Half), Just(Moment::Checked), Just(Moment::Placed)];
    let outside = prop_oneof![
        Just(Meddling::Write),
        Just(Meddling::Replace),
        Just(Meddling::Touch),
        Just(Meddling::Delete)
    ];
    let amid = prop_oneof![4 => outside.clone(), 1 => Just(Meddling::Fail)];
    prop_oneof![
        3 => (any::<usize>(), any::<usize>(), "[a-c\n]{0,6}").prop_map(|(a, b, text)| Step::Edit(a, b, text)),
        1 => Just(Step::Undo),
        4 => (proptest::option::of((moment, amid)), any::<bool>()).prop_map(|(race, typing)| Step::Save(race, typing)),
        2 => outside.prop_map(Step::Outside),
        2 => any::<bool>().prop_map(Step::Look),
    ]
}

/// A document with its file, and what both must hold.
struct World {
    dir: ide_core::testing::Scratch,
    path: PathBuf,
    document: Document,
    /// What the file holds; `None` once it is gone.
    file: Option<String>,
    /// What the document last knew the file to hold.
    known: String,
    /// The document knows that the file is gone.
    gone: bool,
    undo: Vec<Edit>,
    foreign: usize,
}

const START: &str = "one\ntwo\n";

impl World {
    /// With `linked`, the file has a second name, so that a save writes into it rather than replace it.
    fn new(linked: bool) -> World {
        let dir = scratch("save-orders");
        let path = dir.join("a.txt");
        fs::write(&path, START).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        if linked {
            fs::hard_link(&path, dir.join("b.txt")).unwrap();
        }
        World {
            document: Document::open(&path).unwrap(),
            dir,
            path,
            file: Some(START.into()),
            known: START.into(),
            gone: false,
            undo: Vec::new(),
            foreign: 0,
        }
    }

    fn text(&self) -> String {
        self.document.text().to_string()
    }

    fn edit(&mut self, a: usize, b: usize, new: &str) {
        let text = self.text();
        let (a, b) = (a % (text.len() + 1), b % (text.len() + 1));
        let range = a.min(b)..a.max(b).min(a.min(b) + 8);
        let change = self
            .document
            .apply(Edit {
                range_utf16: range,
                text: new.into(),
            })
            .unwrap();
        self.undo.push(Edit {
            range_utf16: change.new_utf16(),
            text: text[change.bytes.clone()].into(),
        });
    }

    /// A text no other write of the test has the length of, so that no two of them share a stamp.
    fn foreign_text(&mut self) -> String {
        self.foreign += 1;
        format!("{}\n", "x".repeat(self.foreign * 1000))
    }

    fn outside(&mut self, what: Meddling) {
        let text = self.foreign_text();
        self.file = meddle(&self.path, what, &text, self.file.as_deref());
    }

    fn save(&mut self, race: Option<(Moment, Meddling)>, typing: bool) -> Result<(), TestCaseError> {
        let linked = fs::metadata(&self.path).is_ok_and(|meta| meta.nlink() > 1);
        let race = race.filter(|(moment, what)| match what {
            // Once the new file is in place, nothing is left that could fail the save.
            Meddling::Fail => *moment == Moment::Half || !linked && *moment == Moment::Checked,
            // A write into the file itself has no moment at which another program's could be put back.
            _ => !linked,
        });
        let text = self.text();
        let foreign = self.foreign_text();
        let job = self.document.begin_save(ChangedOnDisk::Refuse, None).unwrap();
        if typing {
            self.edit(0, 0, "typed ");
        }
        let path = self.path.clone();
        let held = RefCell::new(self.file.clone());
        let whole = Cell::new(true);
        let result = job.run_pausing(&|moment| {
            let now = fs::read_to_string(&path).ok();
            if !linked && moment != Moment::Placed {
                whole.set(whole.get() && now == *held.borrow());
            }
            match race {
                Some((at, Meddling::Fail)) if at == moment => Err(io::ErrorKind::StorageFull.into()),
                Some((at, what)) if at == moment => {
                    *held.borrow_mut() = meddle(&path, what, &foreign, now.as_deref());
                    Ok(())
                }
                _ => Ok(()),
            }
        });
        prop_assert!(whole.get(), "the file changed before the new one was whole");
        self.check_save(result, race, text, &foreign)
    }

    /// Whether `result` is what a save of `text` amid `race` must come to, and takes it.
    fn check_save(
        &mut self,
        result: Result<Saved, SaveError>,
        race: Option<(Moment, Meddling)>,
        text: String,
        foreign: &str,
    ) -> Result<(), TestCaseError> {
        if self.file.as_ref().is_some_and(|held| *held != self.known) {
            prop_assert!(matches!(result, Err(SaveError::ChangedOnDisk)), "{result:?}");
            return Ok(());
        }
        // A target that is missing is not looked at a last time.
        let race = race.filter(|(moment, _)| *moment != Moment::Checked || self.file.is_some());
        match race {
            Some((_, Meddling::Fail)) => {
                prop_assert!(matches!(result, Err(SaveError::Io(_))), "{result:?}");
                return Ok(());
            }
            Some((Moment::Half | Moment::Checked, Meddling::Write | Meddling::Replace)) => {
                prop_assert!(matches!(result, Err(SaveError::ChangedOnDisk)), "{result:?}");
                self.file = Some(foreign.into());
                return Ok(());
            }
            Some((Moment::Placed, Meddling::Write | Meddling::Replace)) => self.file = Some(foreign.into()),
            Some((Moment::Placed, Meddling::Delete)) => self.file = None,
            _ => self.file = Some(text.clone()),
        }
        prop_assert!(result.is_ok(), "{result:?}");
        prop_assert!(self.document.end_save(result.unwrap()));
        self.known = text;
        self.gone = false;
        Ok(())
    }

    fn look(&mut self, keep: bool) -> Result<(), TestCaseError> {
        let text = self.text();
        let found = self.document.disk_look().unwrap().run().unwrap();
        let outcome = self.document.take_found(found).unwrap();
        let Some(file) = self.file.clone() else {
            let told = self.gone && matches!(outcome, Outcome::Unchanged);
            prop_assert!(told || matches!(outcome, Outcome::Removed), "{outcome:?}");
            self.gone = true;
            return Ok(());
        };
        if let Outcome::Diverged(disk) = outcome {
            prop_assert!(file != self.known && text != self.known && text != file);
            if !keep {
                return Ok(());
            }
            self.document.adopt_disk(disk, &text).unwrap();
        }
        // The text is the file's only where the document had none of its own to lose.
        let wanted = if text == self.known { &file } else { &text };
        prop_assert_eq!(&self.text(), wanted);
        if self.text() != text {
            self.undo.clear();
        }
        self.known = file;
        self.gone = false;
        Ok(())
    }

    fn check(&self) -> Result<(), TestCaseError> {
        prop_assert_eq!(fs::read_to_string(&self.path).ok(), self.file.clone());
        prop_assert_eq!(self.document.is_dirty(), self.gone || self.text() != self.known);
        let mut names: Vec<_> = fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.retain(|name| name != "a.txt" && name != "b.txt");
        prop_assert!(names.is_empty(), "left behind: {names:?}");
        Ok(())
    }
}

/// Does `what` to the file at `path`, which holds `held`; what it holds then.
fn meddle(path: &Path, what: Meddling, text: &str, held: Option<&str>) -> Option<String> {
    match what {
        Meddling::Write => fs::write(path, text).unwrap(),
        Meddling::Replace => {
            let new = path.with_extension("new");
            fs::write(&new, text).unwrap();
            fs::rename(&new, path).unwrap();
        }
        Meddling::Touch => {
            let held = held?;
            fs::write(path, held).unwrap();
            return Some(held.into());
        }
        Meddling::Delete => {
            if held.is_some() {
                fs::remove_file(path).unwrap();
            }
            return None;
        }
        Meddling::Fail => return held.map(str::to_string),
    }
    Some(text.into())
}

proptest! {
    #![proptest_config(Config {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x005a_7e0d),
        ..Config::default()
    })]

    #[test]
    fn no_order_of_saves_and_foreign_writes_loses_one_or_leaves_half_a_file(
        linked in any::<bool>(),
        steps in proptest::collection::vec(step(), 1..24),
    ) {
        let mut world = World::new(linked);
        for step in steps {
            match step {
                Step::Edit(a, b, text) => world.edit(a, b, &text),
                Step::Undo => {
                    if let Some(edit) = world.undo.pop() {
                        world.document.apply(edit).unwrap();
                    }
                }
                Step::Save(race, typing) => world.save(race, typing)?,
                Step::Outside(what) => world.outside(what),
                Step::Look(keep) => world.look(keep)?,
            }
            world.check()?;
        }
    }
}

#[test]
fn bytes_replace_a_file_only_while_it_holds_what_was_read() {
    let dir = scratch("replace-bytes");
    let (path, link) = (dir.join("a.txt"), dir.join("link.txt"));
    fs::write(&path, "read").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
    std::os::unix::fs::symlink("a.txt", &link).unwrap();
    replace_bytes(&link, b"read", b"\xFF new").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"\xFF new");
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o750);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());

    let changed = replace_bytes(&path, b"read", b"newer");
    assert!(matches!(changed, Err(SaveError::ChangedOnDisk)), "{changed:?}");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o440)).unwrap();
    let locked = replace_bytes(&path, b"\xFF new", b"newer");
    assert!(
        matches!(locked, Err(SaveError::ReadOnly(ReadOnly::Protected))),
        "{locked:?}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"\xFF new");
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        replace_bytes(&path, b"\xFF new", b"newer"),
        Err(SaveError::Io(_))
    ));
    assert!(!path.exists());
}
