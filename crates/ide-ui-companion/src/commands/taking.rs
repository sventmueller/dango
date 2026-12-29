//! Carrying out a command this Mac took: a lasting one only once the commands file says it runs (C17), and a prompt
//! that ran when the app quit reconciled against its thread when the iPhone asks again, as the server does (F17).

use std::rc::Rc;

use ide_companion::{Action, Command};
use ide_thread::{EntryKind, Lane, Thread};
use splat_i18n::t;

use super::ran::{self, Noted};
use super::{delete, execute, images, latency, millis_now};
use crate::State;
use crate::answer::Answer;
use crate::failed::Failed;

/// Carries out `command` of `record`, which this Mac took at `now` for its instance `prefix`: a prompt notes what its
/// thread held before it, and a lasting command waits until the commands file says it runs.
pub(super) fn take(cx: &Rc<State>, prefix: &str, record: String, command: Command, now: f64) {
    if let Action::Prompt { session, text, .. } = &command.action
        && let Some((_, tab)) = super::find_tab(cx, prefix, session)
    {
        let noted = Noted {
            session: session.clone(),
            text: text.trim().to_owned(),
            before: with_text(&tab.view_snapshot(), text),
        };
        cx.commands.ran.borrow_mut().note(&command.id, noted);
    }
    if ran::lasting(&command.action) {
        keep_then_run(cx, record, command);
    } else {
        run_taken(cx, prefix, record, command, now);
    }
}

/// What the thread of a prompt that ran when the app quit says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reconciled {
    /// One more user line has its text than before it went.
    Arrived,
    /// The tab still works or holds prompts back, so it may still go out.
    Busy,
    /// The thread holds as many lines with its text as before and the tab is idle: it did not arrive.
    Absent,
    /// The thread cannot tell, as more lines than one came, fewer than before are there or the thread is not read yet.
    Unknown,
}

/// What `now` user lines with the prompt's text, `before` it went, say, in a thread that is `empty` or not of a tab
/// that is `busy` or not.
pub(super) fn reconciled(now: usize, before: usize, empty: bool, busy: bool) -> Reconciled {
    match () {
        () if now == before + 1 => Reconciled::Arrived,
        () if now > before + 1 || now < before || empty => Reconciled::Unknown,
        () if busy => Reconciled::Busy,
        () => Reconciled::Absent,
    }
}

/// Reconciles `command` of `record`, a prompt that ran when the app quit, against its tab's thread as `noted`: one
/// that arrived is answered done, one provably absent runs now, one the tab may still send waits for the next ask, and
/// one the thread cannot tell about stays unclear.
pub(super) fn reconcile(cx: &Rc<State>, prefix: &str, record: String, command: Command, noted: &Noted) {
    let found = super::find_tab(cx, prefix, &noted.session).map(|(_, tab)| {
        let thread = tab.view_snapshot();
        let empty = thread.entries(&Lane::Main).is_empty();
        let now = with_text(&thread, &noted.text);
        reconciled(now, noted.before, empty, ide_ui_agent::holds_prompts(&tab))
    });
    let result = match found.unwrap_or(Reconciled::Unknown) {
        Reconciled::Busy => return,
        Reconciled::Absent => {
            cx.commands.ran.borrow_mut().runs_again(&command.id);
            return take(cx, prefix, record, command, millis_now());
        }
        Reconciled::Arrived => Ok(()),
        Reconciled::Unknown => Err(Failed::Unclear(ran::unknown())),
    };
    crate::taken::ended(cx, &command.id, &result);
    Answer::new(cx, &command.id).finish(result);
    delete(cx, &record);
}

/// How many user lines of `thread` say `text`.
fn with_text(thread: &Thread, text: &str) -> usize {
    (thread.entries(&Lane::Main).iter())
        .filter(|entry| matches!(&entry.kind, EntryKind::UserMessage(message) if message.text.trim() == text.trim()))
        .count()
}

/// Writes that the lasting `command` runs to the commands file before it runs, so a Mac that stops meanwhile answers
/// it unclear instead of running it a second time; one that could not be written, as the disk lane was full or the
/// write failed, or that came before the instance's commands file was known, does not run now and is taken again on
/// a later read.
fn keep_then_run(cx: &Rc<State>, record: String, command: Command) {
    let kept = cx.commands.ran.borrow().to_keep();
    let Some((file, kept)) = kept else {
        // No commands file yet to keep it in: it waits in iCloud for a read once there is one.
        cx.commands.ran.borrow_mut().drop_it(&command.id);
        return;
    };
    #[cfg(test)]
    if cx.commands.keeps_at_once.get() {
        let kept = ide_core::atomic_write::write_json(&file, &kept).is_ok();
        let prefix = cx.link().map(|link| link.prefix.clone()).unwrap_or_default();
        return match kept {
            true => run_taken(cx, &prefix, record, command, millis_now()),
            false => not_kept(cx, &command.id),
        };
    }
    let (id, back) = (command.id.clone(), cx.back());
    let queued = ide_core::lane::DISK.ask(
        move || ide_core::atomic_write::write_json(&file, &kept),
        move |written| {
            let kept = matches!(written, Some(Ok(())));
            crate::back::on_main(back, move |cx| match (kept, cx.link()) {
                (true, Some(link)) => {
                    let prefix = link.prefix.clone();
                    run_taken(cx, &prefix, record, command, millis_now());
                }
                _ => not_kept(cx, &command.id),
            });
        },
    );
    if queued.is_err() {
        not_kept(cx, &id);
    }
}

/// The lasting command `id` could not be kept as running, so it did not run: it is forgotten, to be taken again once
/// its record is read anew.
fn not_kept(cx: &State, id: &str) {
    ide_core::diag::report(
        "keeping the commands this Mac took",
        "a command waits until it can be kept",
    );
    cx.commands.ran.borrow_mut().drop_it(id);
    cx.commands.backoff.borrow_mut().failed(id, millis_now());
}

/// Carries out `command` of `record`, which this Mac took at `now` for its instance `prefix`.
fn run_taken(cx: &Rc<State>, prefix: &str, record: String, command: Command, now: f64) {
    super::seen(cx, now);
    latency(&format!(
        "carry out {} sent {:.0} ms ago",
        command.id,
        now - command.sent
    ));
    if command.expired(now) {
        Answer::new(cx, &command.id).refuse(t("Der Befehl kam zu spät auf dem Mac an."));
        delete(cx, &record);
        return;
    }
    if command.spoken && !super::reply::takes_spoken(cx, prefix, &command.action) {
        Answer::new(cx, &command.id).refuse(t("Das geht nur am Bildschirm."));
        delete(cx, &record);
        return;
    }
    match &command.action {
        action if !action.images().is_empty() => images::with_images(cx, record, command),
        action => {
            execute(cx, prefix, action, Vec::new(), Answer::new(cx, &command.id));
            delete(cx, &record);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_that_ran_when_the_app_quit_runs_again_only_where_its_thread_proves_it_absent() {
        assert_eq!(reconciled(2, 1, false, false), Reconciled::Arrived);
        assert_eq!(reconciled(1, 1, false, false), Reconciled::Absent, "F17");
        assert_eq!(
            reconciled(1, 1, false, true),
            Reconciled::Busy,
            "the tab may still send it"
        );
        assert_eq!(
            reconciled(3, 1, false, false),
            Reconciled::Unknown,
            "two lines could be it"
        );
        assert_eq!(reconciled(0, 1, false, false), Reconciled::Unknown);
        assert_eq!(
            reconciled(0, 0, true, false),
            Reconciled::Unknown,
            "a thread not read yet tells nothing"
        );
    }
}
