//! The tab's outbox on the disk (E429): the prompts that have not gone out for sure and the composer's draft, written
//! per thread off the main thread whenever they change and read back as the tab opens again.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use ide_thread::UserMessage;
use ide_ui_common::util::{main_after, main_soon};
use ide_ui_common::workspace_host::Notices;
use splat_i18n::t;

use crate::model::outbox::{self, Draft, Found, Saved};
use crate::tab::AgentTab;
use crate::tab_ref::TabRef;

/// How long typing rests before the draft is written.
const DRAFT_PAUSE: Duration = Duration::from_secs(2);

/// What the tab last handed to its outbox file.
#[derive(Default)]
pub(crate) struct OutboxFile {
    /// `None` until the file was read back, so that no write takes the place of what it held.
    written: RefCell<Option<Saved>>,
    draft_due: Cell<bool>,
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

    /// Writes the outbox when its prompts or, with `draft`, its draft changed since the last write.
    fn write(&self, tab: &AgentTab, draft: bool) {
        let Some(file) = OutboxFile::file(tab) else { return };
        let saved = tab.state.borrow().outbox(OutboxFile::draft(tab));
        {
            let mut written = self.written.borrow_mut();
            let Some(last) = written.as_ref() else { return };
            if last.pending == saved.pending && (!draft || last.draft == saved.draft) {
                return;
            }
            *written = Some(saved.clone());
        }
        let queued = ide_core::lane::UPKEEP.try_run(move || {
            if let Err(error) = outbox::write(&file, &saved) {
                ide_core::diag::report("keeping the prompts that have not gone out", error);
            }
        });
        if queued.is_err() {
            ide_core::diag::report(
                "keeping the prompts that have not gone out",
                "the upkeep lane took no work",
            );
            *self.written.borrow_mut() = Some(Saved::default());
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
            ide_core::diag::report(
                "reading the prompts that had not gone out",
                "the read lane took no work",
            );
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
        }
    }

    /// Takes in what the outbox kept: its queue goes first, a prompt whose fate cannot be asked back goes to the
    /// composer, and the draft fills an empty one; an outbox found under another thread moves to this one's file.
    fn restored(&self, tab: &AgentTab, found: Found) {
        let (saved, moved) = match found {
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
        *self.written.borrow_mut() = Some(Saved::default());
        self.write(tab, true);
        drop_moved(tab, moved);
        tab.refresh_queue();
        tab.send_queued();
    }

    /// Ends the outbox with the tab: a quit keeps it for the next start, closing the tab drops it with its queue.
    pub(crate) fn close(&self, tab: &AgentTab) {
        if ide_ui_common::workbench::is_quitting() {
            return self.write(tab, true);
        }
        *self.written.borrow_mut() = None;
        let Some(file) = OutboxFile::file(tab) else { return };
        let queued = ide_core::lane::UPKEEP.try_run(move || {
            if let Err(error) = ide_core::atomic_write::remove(&file) {
                ide_core::diag::report("dropping the prompts of a closed tab", error);
            }
        });
        if queued.is_err() {
            ide_core::diag::report("dropping the prompts of a closed tab", "the upkeep lane took no work");
        }
    }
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
        });
    }
}

/// Takes the files `moved` away once the tab's own file holds what they did; the write before it is on the same
/// lane, so a write that failed leaves them.
fn drop_moved(tab: &AgentTab, moved: Vec<std::path::PathBuf>) {
    let Some(own) = OutboxFile::file(tab).filter(|_| !moved.is_empty()) else {
        return;
    };
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if !own.exists() {
            return;
        }
        for file in moved {
            if let Err(error) = ide_core::atomic_write::remove(&file) {
                ide_core::diag::report("moving the prompts that had not gone out", error);
            }
        }
    });
    if queued.is_err() {
        ide_core::diag::report(
            "moving the prompts that had not gone out",
            "the upkeep lane took no work",
        );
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
