//! The tab's outbox on the disk (E429): the prompts that have not gone out for sure and the composer's draft, written
//! per thread off the main thread whenever they change and read back as the tab opens again.

use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use ide_core::lane::InOrder;
use ide_thread::UserMessage;
use ide_ui_common::util::{main_after, main_soon};
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::model::keeping::{Keeping, Kept};
use crate::model::outbox::{self, Draft, Found, Saved};
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

/// How long typing rests before the draft is written.
const DRAFT_PAUSE: Duration = Duration::from_secs(2);
/// How long a tab whose file could not be read for too much else to read waits before it asks again.
const READ_AGAIN: Duration = Duration::from_millis(200);
/// How often a file that cannot be read is read again, about 5 s, before it is put aside.
const READS: u32 = 25;

/// The tab's outbox file as the tab writes it.
pub(crate) struct OutboxFile {
    keeping: RefCell<Keeping>,
    /// The writes, one after the other, and never refused: a prompt waits for its own.
    writes: InOrder,
    draft_due: Cell<bool>,
    /// How often the file could not be read.
    unread: Cell<u32>,
}

impl Default for OutboxFile {
    fn default() -> OutboxFile {
        OutboxFile {
            keeping: RefCell::default(),
            writes: InOrder::new(&ide_core::lane::UPKEEP),
            draft_due: Cell::default(),
            unread: Cell::default(),
        }
    }
}

impl OutboxFile {
    fn file(tab: &AgentTab) -> Option<std::path::PathBuf> {
        outbox::file_in(&outbox::dir(), tab.thread_id.as_str())
    }

    fn draft(tab: &AgentTab) -> Draft {
        Draft {
            text: tab.composer.text(),
            attachments: tab.composer.field.attachments(),
        }
    }

    /// Writes the outbox when its prompts changed since the last write; the draft goes along.
    pub(crate) fn save(&self, tab: &AgentTab) {
        self.write(tab, false);
    }

    /// Writes the outbox and tells `done` on the main thread whether it is on the disk.
    pub(crate) fn save_then(&self, tab: &AgentTab, done: Kept) {
        if OutboxFile::file(tab).is_none() {
            return done(true);
        }
        if self.keeping.borrow().is_refused() {
            return done(false);
        }
        self.keeping.borrow_mut().wait(done);
        self.write(tab, false);
    }

    fn now(tab: &AgentTab) -> Saved {
        Saved {
            folder: Some(tab.cwd.clone()),
            ..tab.state.borrow().outbox(OutboxFile::draft(tab))
        }
    }

    /// Writes the outbox where [`Keeping::due`] asks for it.
    fn write(&self, tab: &AgentTab, draft: bool) {
        let Some(file) = OutboxFile::file(tab) else { return };
        let saved = OutboxFile::now(tab);
        let due = self.keeping.borrow_mut().due(&saved, draft);
        let Some(number) = due else { return };
        let back = TabRef::of(tab);
        self.writes.run(move || {
            let written = ide_core::lane::contained(|| outbox::write(&file, &saved));
            let kept = matches!(written, Some(Ok(())));
            if let Some(Err(error)) = written {
                ide_core::diag::report("keeping the prompts that have not gone out", error);
            }
            main_soon(move || {
                if let Some(tab) = back.get() {
                    tab.composer.outbox.wrote(number, kept);
                }
            });
        });
    }

    fn wrote(&self, number: u64, kept: bool) {
        let waited = self.keeping.borrow_mut().wrote(number, kept);
        for done in waited {
            done(kept);
        }
    }

    /// The user typed or attached: the draft is written once typing rests.
    pub(super) fn draft_changed(&self, tab: &AgentTab) {
        if self.draft_due.replace(true) {
            return;
        }
        let back = TabRef::of(tab);
        main_after(DRAFT_PAUSE, move || {
            if let Some(tab) = back.get() {
                tab.composer.outbox.draft_due.set(false);
                tab.composer.outbox.write(&tab, true);
            }
        });
    }

    /// Reads back what the outbox of the tab's thread kept, off the main thread, once the tab knows the session it
    /// continues, which it learns right after it is built.
    pub(crate) fn restore(tab: &AgentTab) {
        let back = TabRef::of(tab);
        main_soon(move || {
            if let Some(tab) = back.get() {
                tab.composer.outbox.find(&tab);
            }
        });
    }

    fn find(&self, tab: &AgentTab) {
        let wanted = OutboxFile::wanted(tab);
        let back = TabRef::of(tab);
        let queued = ide_core::lane::READS.ask(
            move || outbox::find(&outbox::dir(), &wanted),
            move |found| {
                main_soon(move || {
                    if let Some(tab) = back.get() {
                        tab.composer.outbox.restored(&tab, found.unwrap_or(Found::Nothing));
                    }
                });
            },
        );
        if queued.is_err() {
            ide_core::diag::report(outbox::READING, "the read lane took no work");
            OutboxFile::find_again(tab);
        }
    }

    fn find_again(tab: &AgentTab) {
        let back = TabRef::of(tab);
        main_after(READ_AGAIN, move || {
            if let Some(tab) = back.get() {
                tab.composer.outbox.find(&tab);
            }
        });
    }

    /// The tab's file is there and cannot be read: it is read again for a while, and one that could not even be put
    /// aside then stays as it is, so the tab keeps and sends nothing.
    fn unreadable(&self, tab: &AgentTab) {
        self.unread.set(self.unread.get() + 1);
        if self.unread.get() <= READS {
            return OutboxFile::find_again(tab);
        }
        let waited = self.keeping.borrow_mut().refuse();
        for done in waited {
            done(false);
        }
    }

    /// What the tab looks for among the outboxes: its thread's, its session's under an earlier thread id, or, for a
    /// new conversation, what tabs of its folder kept that never had a session and so do not come back.
    fn wanted(tab: &AgentTab) -> outbox::Wanted {
        let state = tab.state.borrow();
        let thread = state.thread();
        let open = (tab.agents())
            .map(|cx| {
                (cx.agent_tabs.tabs.borrow().iter())
                    .filter(|other| other.key != tab.key)
                    .map(|other| other.thread_id.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let session =
            (state.resume().map(|resume| resume.session.clone())).or_else(|| thread.session().map(str::to_string));
        outbox::Wanted {
            thread: tab.thread_id.as_str().to_string(),
            fresh: session.is_none() && thread.entries(&ide_thread::Lane::Main).is_empty(),
            session,
            cwd: tab.cwd.clone(),
            agent: tab.agent.id().to_string(),
            open,
            last: tab.composer.outbox.unread.get() >= READS,
        }
    }

    /// Takes in what the outbox kept: its queue goes first, a prompt whose fate cannot be asked back goes to the
    /// composer, and the draft fills an empty one; an outbox found under another thread moves to this one's file.
    fn restored(&self, tab: &AgentTab, found: Found) {
        // A quit added what the tab held to the file meanwhile.
        if !self.keeping.borrow().is_reading() {
            return;
        }
        let (saved, moved) = match found {
            Found::Unreadable => return self.unreadable(tab),
            Found::Nothing => (Saved::default(), Vec::new()),
            Found::Own(saved) => (saved, Vec::new()),
            Found::Moved(saved, path) => (saved, vec![path]),
            Found::Orphans(orphans) => {
                for (saved, _) in &orphans {
                    give_back_orphan(tab, saved);
                }
                (Saved::default(), orphans.into_iter().map(|(_, path)| path).collect())
            }
        };
        let (give_back, draft) = tab.state.borrow_mut().restore_outbox(saved);
        if tab.composer.text().trim().is_empty() && !tab.composer.field.has_attachments() && !draft.is_empty() {
            tab.composer.set_text(&draft.text);
            tab.composer.field.set_attachments(draft.attachments);
        }
        for message in &give_back {
            tab.give_back(message);
        }
        self.keeping.borrow_mut().read_back();
        self.write(tab, true);
        self.drop_moved(tab, moved);
        tab.refresh_queue();
        tab.send_queued();
        tab.parking.prompts_restored(tab);
    }

    /// Ends the outbox with the tab: a quit keeps it for the next start, closing the tab drops it with its queue.
    pub(crate) fn close(&self, tab: &AgentTab) {
        if crate::host::host().is_quitting() {
            return self.keep(tab);
        }
        self.keeping.borrow_mut().close();
        let Some(file) = OutboxFile::file(tab) else { return };
        self.writes.run(move || {
            if let Err(error) = ide_core::atomic_write::remove(&file) {
                ide_core::diag::report("dropping the prompts of a closed tab", error);
            }
        });
    }

    /// Brings what the tab holds to its file for the next start, beside what that held where the tab did not read it
    /// back yet. Nothing goes out or is written after it.
    fn keep(&self, tab: &AgentTab) {
        if self.keeping.borrow().is_reading() {
            let (wanted, saved) = (OutboxFile::wanted(tab), OutboxFile::now(tab));
            if !saved.is_empty() {
                let wanted = outbox::Wanted { last: true, ..wanted };
                self.writes.run(move || {
                    if let Err(error) = outbox::add(&outbox::dir(), &wanted, saved) {
                        ide_core::diag::report("keeping the prompts that have not gone out", error);
                    }
                });
            }
        } else {
            self.write(tab, true);
        }
        self.keeping.borrow_mut().close();
    }

    /// Takes the files `moved` away once the tab's own file holds what they did; the write before it comes first, so
    /// one that failed leaves them.
    fn drop_moved(&self, tab: &AgentTab, moved: Vec<std::path::PathBuf>) {
        let Some(own) = OutboxFile::file(tab).filter(|_| !moved.is_empty()) else {
            return;
        };
        self.writes.run(move || {
            if !own.exists() {
                return;
            }
            for file in moved {
                if let Err(error) = ide_core::atomic_write::remove(&file) {
                    ide_core::diag::report("moving the prompts that had not gone out", error);
                }
            }
        });
    }
}

/// The last writes of the tabs' outboxes as the app quits.
pub struct LastWrites {
    /// Ends once the outboxes that hold prompts are on the disk.
    prompts: Receiver<Infallible>,
    /// Ends once those of the other tabs are, which hold a draft at most.
    drafts: Receiver<Infallible>,
}

/// Has every open tab write what it holds for the next start as the app quits; after it no tab sends a prompt.
pub fn keep_for_next_start(state: &crate::State) -> LastWrites {
    let ((prompt, prompts), (draft, drafts)) = (channel(), channel());
    for tab in state.tabs() {
        let done = if tab.state.borrow().holds_prompts() {
            &prompt
        } else {
            &draft
        };
        tab.composer.outbox.keep(&tab);
        let done: Sender<Infallible> = done.clone();
        tab.composer.outbox.writes.run(move || drop(done));
    }
    LastWrites { prompts, drafts }
}

impl LastWrites {
    /// Waits for the prompts until `prompts`, and for the drafts alone no longer than `drafts`; whether all prompts
    /// are written.
    pub fn wait(&self, drafts: Instant, prompts: Instant) -> bool {
        let written = ended(&self.prompts, prompts);
        ended(&self.drafts, drafts);
        written
    }
}

/// Whether every sender of `writes` was dropped before `until`.
fn ended(writes: &Receiver<Infallible>, until: Instant) -> bool {
    let left = until.saturating_duration_since(Instant::now());
    matches!(writes.recv_timeout(left), Err(RecvTimeoutError::Disconnected))
}

/// Gives every prompt and the draft of `saved`, an outbox of another conversation, back to the composer.
fn give_back_orphan(tab: &AgentTab, saved: &Saved) {
    for pending in &saved.pending {
        tab.give_back(&pending.message);
    }
    if !saved.draft.is_empty() {
        tab.give_back(&UserMessage {
            text: saved.draft.text.clone(),
            attachments: saved.draft.attachments.clone(),
            message_id: None,
            actor: None,
        });
    }
}

impl AgentTab {
    /// Puts the text and attachments of `message`, which did not go out, back into the composer, before what the user
    /// typed since.
    pub(crate) fn give_back(&self, message: &UserMessage) {
        let typed = self.composer.text();
        let text = match (message.text.trim().is_empty(), typed.trim().is_empty()) {
            (_, true) => message.text.clone(),
            (true, false) => typed,
            (false, false) => format!("{}\n\n{typed}", message.text),
        };
        self.composer.set_text(&text);
        let mut attachments = message.attachments.clone();
        attachments.extend(
            self.composer
                .field
                .attachments()
                .into_iter()
                .filter(|a| !message.attachments.contains(a)),
        );
        self.composer.field.set_attachments(attachments);
        self.refresh_chips();
    }

    /// Whether `message` fits into the outbox; if not, it goes back to the composer and the window says why (E435).
    pub(super) fn makes_room(&self, message: &UserMessage) -> bool {
        if self.state.borrow().has_room(message) {
            return true;
        }
        self.give_back(message);
        self.controller
            .show_notice(t("Die Warteschlange ist voll; die Nachricht wurde nicht gesendet"));
        false
    }
}
