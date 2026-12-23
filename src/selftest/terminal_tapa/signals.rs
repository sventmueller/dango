//! What a terminal's program asks of a user who looks elsewhere: notifications by OSC 9 and OSC 777 and progress by
//! OSC 9;4 from a terminal behind another tab, shown as the red dot and the ring on its tab and the bar on the Dock
//! icon, until the next prompt ends the progress and the keyboard in the terminal takes the dot away.

use ide_terminal::event::{Progress, ProgressState};

use super::super::{check, helpers};
use super::{Run, bring_back, controller_of, stop, wait};
use crate::probe::Signals;
use crate::window::TabId;
use ide_ui_terminal::probe::TerminalProbe;
use ide_window_model::terminals::progress::Tone;

/// A notification by OSC 9, one with a title by OSC 777, one by OSC 99 that wants to hear of its closing, the query
/// of OSC 99 for the notifications still shown and progress at 40 % by OSC 9;4, then a program that waits for a line,
/// during which the progress lasts.
const SIGNALS: &str = "printf '\\033]9;tapa-osc9\\007\\033]777;notify;tapa-title;tapa-osc777\\007\\033]99;i=t1:c=1;tapa-osc99\\033\\\\\
                       \\033]99;i=q1:p=alive;\\033\\\\\\033]9;4;1;40\\007'; head -n 1 >/dev/null\r";

fn signals(run: &Run) -> Option<Signals> {
    crate::probe::signals_of_view(run.id)
}

/// The notifications the terminal of `run` asked for after the first `before` of all of them.
fn heard_since(run: &Run, before: usize) -> Vec<crate::probe::Heard> {
    crate::probe::heard_notifications()
        .into_iter()
        .skip(before)
        .filter(|heard| heard.view == run.id)
        .collect()
}

/// Puts the AI tab `other` in front of the terminal and has its program send the notifications and the progress.
pub(super) fn behind(run: Run, other: TabId) {
    let (Some(controller), Some(view)) = (controller_of(&run), ide_ui_terminal::probe::view(run.id)) else {
        return stop(&run, "the terminal and the folder's window are open");
    };
    controller.tabs().select(other);
    let hidden = controller.tabs().selected() == Some(other);
    let before = (
        crate::probe::heard_notifications().len(),
        crate::probe::notifications_posted(),
    );
    let prompts = view.prompts();
    // Behind the other tab the terminal's window is off screen, so the line goes to the shell directly, not as keys.
    view.with_session(|session| session.write(SIGNALS.as_bytes().to_vec()));
    let asked = run.clone();
    let reported = move || {
        heard_since(&asked, before.0).len() >= 3
            && answers(&asked).len() >= 2
            && signals(&asked).is_some_and(|shown| shown.progress.is_some())
    };
    helpers::wait_within(std::time::Duration::from_secs(10), reported, move |_| {
        notified(&run, hidden, before);
        answered(&run);
        progressed(&run);
        if let Some(view) = ide_ui_terminal::probe::view(run.id) {
            view.with_session(|session| session.write(b"\r".to_vec()));
        }
        ended(run, prompts);
    });
}

/// Both notifications were heard, posted with the names of the workspace and the tab, and put the red dot on the
/// terminal's tab.
fn notified(run: &Run, hidden: bool, before: (usize, usize)) {
    let heard = heard_since(run, before.0);
    let posted = crate::probe::notifications_posted() - before.1;
    let shown = signals(run);
    let workspace = controller_of(run).map(|c| crate::window::workspaces::title_of(&c));
    let said = |body: &str| {
        heard.iter().any(|heard| {
            let message = &heard.message;
            message.body == body
                && workspace.as_deref() == Some(message.title.as_str())
                && !message.subtitle.is_empty()
                && heard.posted
        })
    };
    check(
        "OSC 9 and OSC 777 from a terminal behind another tab become notifications and put the red dot on its tab",
        hidden
            && said("tapa-osc9")
            && said("tapa-title: tapa-osc777")
            && posted >= 2
            && shown.as_ref().is_some_and(|shown| shown.waits && shown.red_dot),
        format!("behind {hidden}, {posted} posted, {heard:?}, tab {shown:?}"),
    );
}

/// What the app answered the terminal of `run` about its notifications of OSC 99.
fn answers(run: &Run) -> Vec<String> {
    crate::probe::notification_answers(&crate::window::app(), run.id)
}

/// The notification of OSC 99, which macOS does not show in the self-test, closes at once and says so to the program
/// that asked to hear of it, and the query finds none still shown, as `kitten notify -w` needs to end.
fn answered(run: &Run) {
    let answers = answers(run);
    check(
        "OSC 99 hears that a notification macOS does not show closed, and which are still shown",
        answers.contains(&"\x1b]99;i=t1:p=close;\x1b\\".to_string())
            && answers.contains(&"\x1b]99;i=q1:p=alive;\x1b\\".to_string()),
        format!("{answers:?}"),
    );
}

/// The progress shows as the bar on the Dock icon, and on the terminal's tab as the ring unless the red dot of its
/// notification stands there, which comes first.
fn progressed(run: &Run) {
    let shown = signals(run);
    let dock = crate::probe::dock_progress();
    let forty = Progress {
        state: ProgressState::Normal,
        percent: Some(40),
    };
    let at_forty = |ring: Option<ide_window_model::terminals::progress::Ring>| {
        ring.is_some_and(|ring| ring.tone == Tone::Normal && ring.percent == Some(40) && ring.filled.is_some())
    };
    check(
        "OSC 9;4 shows the program's progress as a bar on the Dock icon and on the tab, where the red dot of a \
         notification comes before the ring",
        shown.as_ref().is_some_and(|shown| {
            shown.progress == Some(forty) && (at_forty(shown.ring) || (shown.red_dot && shown.ring.is_none()))
        }) && at_forty(dock),
        format!("tab {shown:?}, Dock {dock:?}"),
    );
}

/// The next prompt ends the progress on the tab and the Dock icon; back in front with the keyboard, the terminal's
/// tab loses its dot.
fn ended(run: Run, prompts: usize) {
    let over = move |view: &crate::terminal::TerminalView| {
        view.prompts() > prompts
            && crate::probe::signals_of_view(view.id())
                .is_some_and(|shown| shown.progress.is_none() && shown.ring.is_none())
            && crate::probe::dock_progress().is_none()
    };
    wait(&run.clone(), 10, over, move |over| {
        let after = signals(&run);
        let dock = crate::probe::dock_progress();
        bring_back(&run);
        let seen = run.clone();
        helpers::wait_within(
            std::time::Duration::from_secs(5),
            move || signals(&seen).is_some_and(|shown| !shown.waits && !shown.red_dot),
            move |seen| {
                check(
                    "the progress ends with the next prompt, and the red dot goes once the terminal is in front with \
                     the keyboard",
                    over && seen,
                    format!("at the prompt {after:?}, Dock {dock:?}; in front {:?}", signals(&run)),
                );
                super::selection::smart(run);
            },
        );
    });
}
