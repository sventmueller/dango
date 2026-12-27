//! Stopping a turn only on purpose: a press of Esc or ⌘. that reaches the tab, the stop button, or the stop in the
//! activity list, never a command that merely arrives as `cancelOperation:` or `complete:`; and a notice at the
//! window's foot that says which one stopped it.

use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};
use splat_i18n::t;

/// The key code of Esc.
const ESCAPE: u16 = 53;
/// The key code of the full stop, which with ⌘ cancels on macOS.
const PERIOD: u16 = 47;

/// How long after a message went out the send button, which turns into the stop button, ignores a click, so a
/// second click of the one meant to send does not stop the turn it started.
const AFTER_SEND: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Esc or ⌘. in the tab.
    Key,
    /// The stop button beside the composer.
    Button,
    /// The stop of the turn in the activity list.
    Activity,
    /// A command from the iPhone companion.
    Remote,
    /// The agent that started this one.
    Agent,
}

impl Stop {
    /// What the notice at the window's foot says.
    pub fn notice(self) -> &'static str {
        match self {
            Stop::Key => t("Gestoppt mit Esc"),
            Stop::Button => t("Gestoppt mit dem Stopp-Knopf"),
            Stop::Activity => t("Gestoppt in der Aktivität"),
            Stop::Remote => t("Gestoppt vom iPhone"),
            Stop::Agent => t("Gestoppt von dem Agenten, der ihn gestartet hat"),
        }
    }
}

/// The log's name in the log folder.
const LOG: &str = "stops.log";
/// How large the log grows before it starts anew, its lines so far kept as `stops.log.1`.
const LOG_BYTES: u64 = 64 * 1024;

/// Writes down that `by` stopped the turn of the `agent` tab with the thread `thread` in `~/Library/Logs`, as the
/// window's notice fades and the system log keeps the app's lines only a short while; a stop that ends work nobody
/// meant to end can be traced then. The tab's title stays out, as an agent tab is titled with its first prompt.
pub fn record(by: Stop, agent: &str, thread: &str) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let line = line(seconds, by, agent, thread);
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if let Err(error) = write(&ide_core::logs_dir().join(LOG), &line) {
            ide_core::diag::report("writing down a stop", error);
        }
    });
    if queued.is_err() {
        ide_core::diag::report("writing down a stop", "the upkeep lane is full");
    }
}

fn line(seconds: u64, by: Stop, agent: &str, thread: &str) -> String {
    format!("{seconds} {by:?} {agent} {thread}")
}

/// Adds `line` to the log at `path`, after removing a log an older version wrote: it holds the tabs' titles, for an
/// agent tab its first prompt, readable by every user, which this version's log never is.
fn write(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut older = path.as_os_str().to_owned();
    older.push(".1");
    for log in [path, std::path::Path::new(&older)] {
        if std::fs::metadata(log).is_ok_and(|meta| meta.permissions().mode() & 0o077 != 0) {
            std::fs::remove_file(log)?;
        }
    }
    ide_health::log_file::append(path, line, LOG_BYTES)
}

/// Whether a key with `code` pressed with `flags` means stop: Esc on its own, or ⌘.
pub fn is_stop_key(code: u16, flags: NSEventModifierFlags) -> bool {
    let held = flags
        & (NSEventModifierFlags::Command
            | NSEventModifierFlags::Option
            | NSEventModifierFlags::Control
            | NSEventModifierFlags::Shift);
    (code == ESCAPE && held.is_empty()) || (code == PERIOD && held == NSEventModifierFlags::Command)
}

/// Whether the event the app handles now is a press of a key that means stop.
pub fn stop_key_pressed(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm)
        .currentEvent()
        .is_some_and(|event| {
            event.r#type() == NSEventType::KeyDown && is_stop_key(event.keyCode(), event.modifierFlags())
        })
}

/// Whether a click of the stop button at `now` comes too soon after the message sent at `sent` to mean stop.
pub fn too_soon_after_send(sent: Option<Instant>, now: Instant) -> bool {
    sent.is_some_and(|sent| now.saturating_duration_since(sent) < AFTER_SEND)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_esc_alone_and_command_period_mean_stop() {
        assert!(is_stop_key(ESCAPE, NSEventModifierFlags::empty()));
        assert!(
            is_stop_key(ESCAPE, NSEventModifierFlags::CapsLock),
            "caps lock is no modifier one holds"
        );
        assert!(is_stop_key(PERIOD, NSEventModifierFlags::Command));
        assert!(
            !is_stop_key(ESCAPE, NSEventModifierFlags::Option),
            "⌥Esc asks for completions"
        );
        assert!(!is_stop_key(ESCAPE, NSEventModifierFlags::Command));
        assert!(!is_stop_key(PERIOD, NSEventModifierFlags::empty()), "a typed full stop");
        assert!(
            !is_stop_key(96, NSEventModifierFlags::empty()),
            "F5 asks for completions too"
        );
    }

    /// The log names the agent and its thread, not the tab's title, which for an agent tab is its first prompt, and a
    /// log an older version wrote with titles in it goes.
    #[test]
    fn a_stop_is_written_down_without_the_tabs_title_and_for_the_user_alone() {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(line(42, Stop::Key, "claude", "t1f-2a-0"), "42 Key claude t1f-2a-0");
        let dir = ide_core::testing::scratch("agent-stops");
        let path = dir.join("logs").join(LOG);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "41 Button fix the login bug with my password hunter22\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write(&path, &line(42, Stop::Key, "claude", "t1f-2a-0")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "42 Key claude t1f-2a-0\n");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        for n in 0..LOG_BYTES / 16 {
            write(&path, &line(n, Stop::Activity, "codex", "t1")).unwrap();
        }
        assert!(std::fs::metadata(&path).unwrap().len() <= LOG_BYTES + 64);
        assert!(path.with_extension("log.1").exists(), "the log started anew");
    }

    #[test]
    fn a_second_click_right_after_sending_does_not_stop() {
        let now = Instant::now();
        assert!(too_soon_after_send(Some(now), now + Duration::from_millis(300)));
        assert!(!too_soon_after_send(Some(now), now + AFTER_SEND));
        assert!(!too_soon_after_send(None, now));
    }
}
