use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_document::recovery::Sealer;
use ide_document::{ChangedOnDisk, Document};

use super::*;
use crate::held::recovery::{Job, LONGEST};
use crate::view::{EditorState, Kept};

struct Plain;

impl Sealer for Plain {
    fn seal(&self, plain: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(plain.to_vec())
    }

    fn open(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(sealed.to_vec())
    }
}

/// A keychain that refused the key, as when the user denied access, is asked once a session, not on every copy,
/// save and close; one that has not answered yet is asked again.
#[test]
fn only_a_key_still_to_come_is_asked_for_again() {
    let asked = Cell::new(0);
    let place = OnceCell::new();
    let waiting = || {
        asked.set(asked.get() + 1);
        Err(NoCopies::Waiting)
    };
    assert!(matches!(settle(&place, waiting), Sealing::Waiting));
    assert!(matches!(settle(&place, waiting), Sealing::Waiting));
    assert_eq!(asked.get(), 2);
    let refused = || {
        asked.set(asked.get() + 1);
        Err(NoCopies::Never(String::from("denied")))
    };
    for _ in 0..3 {
        assert!(matches!(settle(&place, refused), Sealing::Never));
    }
    assert_eq!(asked.get(), 3, "the refusal stays");
    let place = OnceCell::new();
    let found = || {
        let dir = std::env::temp_dir().join("ide-ui-editor-sealing");
        Ok(Recovery::sealed(dir, Arc::new(Plain)))
    };
    assert!(matches!(settle(&place, found), Sealing::At(_)));
    let known = settle(&place, || -> Result<Recovery, NoCopies> { panic!("asked again") });
    assert!(matches!(known, Sealing::At(_)));
}

/// A lane the test runs by hand: it holds the jobs until the test runs them, in any order, and refuses while full.
#[derive(Default)]
struct HeldLane {
    jobs: RefCell<VecDeque<Job>>,
    refusing: Cell<Option<Refused>>,
}

impl HeldLane {
    fn run_oldest(&self) {
        let job = self.jobs.borrow_mut().pop_front().expect("a job waits");
        job();
    }

    fn run_newest(&self) {
        let job = self.jobs.borrow_mut().pop_back().expect("a job waits");
        job();
    }

    fn run_all(&self) {
        while !self.jobs.borrow().is_empty() {
            self.run_oldest();
        }
    }

    fn waiting(&self) -> usize {
        self.jobs.borrow().len()
    }
}

struct Bench {
    lane: Rc<HeldLane>,
    cx: State,
    recovery: Recovery,
    dir: ide_core::testing::Scratch,
    id: RecoveryId,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir = ide_core::testing::scratch(&format!("ui-editor-{name}"));
        let lane = Rc::new(HeldLane::default());
        let theirs = Rc::clone(&lane);
        let copies = RecoveryCopies::on(Box::new(move |job| match theirs.refusing.get() {
            Some(why) => Err(why),
            None => {
                theirs.jobs.borrow_mut().push_back(job);
                Ok(())
            }
        }));
        let recovery = Recovery::sealed(dir.join("recovery"), Arc::new(Plain));
        copies.place.set(Some(recovery.clone())).unwrap();
        let editor = EditorState {
            recovery_copies: copies,
            ..EditorState::default()
        };
        Bench {
            lane,
            cx: State::new(Kept {
                editor,
                ..Kept::default()
            }),
            recovery,
            dir,
            id: RecoveryId::new(),
        }
    }

    /// Asks for a copy of `document`, as the timer does once its changes are due.
    fn store(&self, document: &Document) {
        let content = Content {
            snapshot: document.snapshot(),
            title: None,
            project: None,
        };
        write_copy(&self.cx, self.recovery.clone(), self.id.clone(), content);
    }

    /// The text and base of the copy on disk, as a restart after a crash finds it.
    fn copy(&self) -> Option<(String, String)> {
        let pending = self.recovery.pending().unwrap();
        if !pending.iter().any(|pending| pending.id == self.id) {
            return None;
        }
        let text = self
            .recovery
            .restore(&self.id)
            .unwrap()
            .into_document()
            .text()
            .to_string();
        let base =
            std::fs::read_to_string(self.recovery.dir().join(format!("{}.base", self.id.as_str()))).unwrap_or_default();
        Some((text, base))
    }

    fn is_due(&self) -> bool {
        self.cx
            .copies()
            .due
            .borrow_mut()
            .due(Instant::now() + LONGEST)
            .contains(&self.id)
    }
}

fn file_with(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("file.txt");
    std::fs::write(&path, text).unwrap();
    path
}

/// Text typed while a save of earlier text runs stays recoverable: the save ends without removing the copy, the copy
/// due next holds the new text over the saved one, and saving that leaves no copy behind.
#[test]
fn text_typed_during_a_save_stays_recoverable() {
    for written_before in [false, true] {
        let bench = Bench::new(&format!("typed-during-save-{written_before}"));
        let path = file_with(&bench.dir, "start");
        let mut document = Document::open(&path).unwrap();
        document.replace_all("A").unwrap();
        let save_a = document.begin_save(ChangedOnDisk::Refuse, None).unwrap();
        document.replace_all("B").unwrap();
        if written_before {
            bench.store(&document);
            bench.lane.run_all();
            assert_eq!(bench.copy(), Some(("B".into(), "start".into())));
        }
        document.end_save(save_a.run().unwrap());
        after_save(&bench.cx, &bench.id, document.is_dirty());
        bench.lane.run_all();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "A");
        assert!(document.is_dirty(), "B is not saved");
        if written_before {
            assert_eq!(bench.copy(), Some(("B".into(), "start".into())), "the copy of B stays");
        }
        assert!(bench.is_due(), "B is copied again without another key press");
        bench.store(&document);
        bench.lane.run_all();
        assert_eq!(
            bench.copy(),
            Some(("B".into(), "A".into())),
            "after a crash B comes back over A"
        );

        document.end_save(document.begin_save(ChangedOnDisk::Refuse, None).unwrap().run().unwrap());
        after_save(&bench.cx, &bench.id, document.is_dirty());
        bench.lane.run_all();
        assert_eq!(bench.copy(), None, "no outdated copy is left");
    }
}

/// With the lane full, a removal waits for room instead of happening at once on the calling thread, an older write
/// queued before it does not bring the copy back, and the removal still happens once there is room.
#[test]
fn a_full_lane_keeps_writes_and_removals_in_order() {
    let bench = Bench::new("full-lane");
    let path = file_with(&bench.dir, "start");
    let mut document = Document::open(&path).unwrap();
    document.replace_all("B").unwrap();
    bench.store(&document);
    bench.lane.run_all();
    document.replace_all("C").unwrap();
    bench.store(&document);
    bench.lane.refusing.set(Some(Refused::Full));
    document.end_save(document.begin_save(ChangedOnDisk::Refuse, None).unwrap().run().unwrap());
    after_save(&bench.cx, &bench.id, document.is_dirty());
    assert_eq!(
        bench.copy(),
        Some(("B".into(), "start".into())),
        "nothing removed on this thread"
    );
    assert!(bench.cx.copies().removals.borrow().contains(&bench.id));
    bench.lane.run_all();
    assert_eq!(
        bench.copy(),
        Some(("B".into(), "start".into())),
        "the older write of C gave way"
    );
    bench.lane.refusing.set(None);
    for id in std::mem::take(&mut *bench.cx.copies().removals.borrow_mut()) {
        drop_copy(&bench.cx, id);
    }
    bench.lane.run_all();
    assert_eq!(bench.copy(), None);
}

/// A removal asked for while the lane was full gives way to text typed afterwards, whose copy then stays.
#[test]
fn a_removal_waiting_for_room_gives_way_to_newer_text() {
    let bench = Bench::new("removal-gives-way");
    let path = file_with(&bench.dir, "start");
    let mut document = Document::open(&path).unwrap();
    bench.lane.refusing.set(Some(Refused::Stopped));
    after_save(&bench.cx, &bench.id, false);
    bench.lane.refusing.set(None);
    document.replace_all("D").unwrap();
    bench.store(&document);
    assert!(bench.cx.copies().removals.borrow().is_empty());
    bench.lane.run_all();
    assert_eq!(bench.copy(), Some(("D".into(), "start".into())));
}

/// Jobs of one copy that run out of order, as with more threads on the lane, act only in the latest turn: an older
/// removal leaves a newer copy, and an older write neither overwrites a newer one nor brings back a removed one.
#[test]
fn only_the_latest_request_of_a_copy_acts() {
    let bench = Bench::new("latest-acts");
    let path = file_with(&bench.dir, "start");
    let mut document = Document::open(&path).unwrap();
    document.replace_all("E").unwrap();
    bench.store(&document);
    bench.lane.run_all();

    drop_copy(&bench.cx, bench.id.clone());
    document.replace_all("F").unwrap();
    bench.store(&document);
    assert_eq!(bench.lane.waiting(), 2);
    bench.lane.run_newest();
    bench.lane.run_oldest();
    assert_eq!(
        bench.copy(),
        Some(("F".into(), "start".into())),
        "the older removal left F"
    );

    document.replace_all("G").unwrap();
    bench.store(&document);
    drop_copy(&bench.cx, bench.id.clone());
    bench.lane.run_newest();
    bench.lane.run_oldest();
    assert_eq!(bench.copy(), None, "the older write of G did not bring the copy back");
}
