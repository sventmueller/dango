//! What the shell integration reported about the shell (OSC 633 P), for the suggestions in raw mode and the colours of
//! the input field: whether it draws suggestions of its own, its `PATH`, and the names it runs without a program.

use std::path::Path;

use ide_suggest::Runnable;
use ide_terminal::ShellReport;

/// The shell of one session, as far as it reported.
#[derive(Debug, Default)]
pub(crate) struct Shell {
    /// The shell draws suggestions of its own, as fish and zsh-autosuggestions do, so the terminal draws none.
    pub(crate) own_suggestions: bool,
    /// The shell's folder is on another machine, whose programs cannot be looked for here.
    pub(crate) remote: bool,
    has_path: bool,
    has_names: bool,
    runnable: Runnable,
    /// Names were left out of the current list, which was said once.
    refused: bool,
    /// A lookup could not say yet, as a folder of the `PATH` was still being listed.
    waiting: bool,
}

impl Shell {
    pub(crate) fn report(&mut self, report: ShellReport) {
        match report {
            ShellReport::OwnSuggestions(own) => self.own_suggestions = own,
            ShellReport::Path(path) => {
                self.runnable.set_path(&path);
                self.has_path = true;
            }
            ShellReport::Names(names) => {
                self.runnable.clear_names();
                self.refused = false;
                self.add_names(&names);
            }
            ShellReport::MoreNames(more) => self.add_names(&more),
        }
    }

    fn add_names(&mut self, names: &str) {
        self.has_names = true;
        let refused = self.runnable.add_names(names);
        if refused > 0 && !self.refused {
            self.refused = true;
            ide_core::diag::report(
                "keeping the shell's names",
                format!(
                    "left out {refused} and any more past {} names or {} bytes",
                    ide_suggest::MOST_NAMES,
                    ide_suggest::MOST_NAME_BYTES
                ),
            );
        }
    }

    /// Whether the shell runs `word` as a command in `folder`; none before it reported its names and `PATH`, for a
    /// shell on another machine, and while the folders of its `PATH` are still being listed.
    pub(crate) fn knows(&mut self, word: &str, folder: &Path, home: &Path) -> Option<bool> {
        if self.remote || !self.has_names || !self.has_path {
            return None;
        }
        let known = self.runnable.knows(word, folder, home);
        self.waiting |= known.is_none();
        known
    }

    /// Whether a lookup since the last call could not say yet but soon will, so the colours are worth finding again.
    pub(crate) fn take_waiting(&mut self) -> bool {
        std::mem::take(&mut self.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_parts_join_and_nothing_is_known_before_both_reports() {
        let dir = std::env::temp_dir();
        let mut shell = Shell::default();
        assert_eq!(shell.knows("ll", &dir, &dir), None);
        shell.report(ShellReport::Names("gst".into()));
        shell.report(ShellReport::MoreNames("ll".into()));
        assert_eq!(shell.knows("ll", &dir, &dir), None, "no PATH yet");
        shell.report(ShellReport::Path("/usr/bin:/bin".into()));
        assert_eq!(shell.knows("ll", &dir, &dir), Some(true));
        assert_eq!(listed(&mut shell, "ls"), Some(true));
        assert_eq!(listed(&mut shell, "no-such-tool"), Some(false));
        shell.remote = true;
        assert_eq!(shell.knows("no-such-tool", &dir, &dir), None);
    }

    /// What `knows` says once the folders of the `PATH` are listed, which it asks for and says it waits for.
    fn listed(shell: &mut Shell, word: &str) -> Option<bool> {
        let dir = std::env::temp_dir();
        shell.take_waiting();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let known = shell.knows(word, &dir, &dir);
            if known.is_some() || std::time::Instant::now() > until {
                return known;
            }
            assert!(shell.take_waiting(), "a lookup that cannot say yet says it waits");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// A program that prints the report in a loop must not fill the memory: names past the most kept are left out.
    #[test]
    fn names_past_the_most_kept_are_left_out() {
        let dir = std::env::temp_dir();
        let mut shell = Shell::default();
        shell.report(ShellReport::Path("/no-such-folder-here".into()));
        shell.report(ShellReport::Names("first".into()));
        let chunk = |at: usize| (at..at + 100).map(|n| format!("n{n}")).collect::<Vec<_>>().join(" ");
        for at in (0..70_000).step_by(100) {
            shell.report(ShellReport::MoreNames(chunk(at)));
        }
        assert_eq!(shell.knows("first", &dir, &dir), Some(true));
        assert_eq!(shell.knows("n100", &dir, &dir), Some(true));
        assert_ne!(shell.knows("n69999", &dir, &dir), Some(true), "past the most kept");
        shell.report(ShellReport::Names("again".into()));
        assert_eq!(shell.knows("again", &dir, &dir), Some(true), "a new list starts over");
        assert_ne!(shell.knows("n100", &dir, &dir), Some(true));
    }

    /// How long 3000 parts of names took, each followed by a key.
    fn many_parts() -> std::time::Duration {
        let dir = std::env::temp_dir();
        let mut shell = Shell::default();
        shell.report(ShellReport::Path("/no-such-folder-here".into()));
        shell.report(ShellReport::Names("first".into()));
        let started = std::time::Instant::now();
        for at in (0..60_000).step_by(20) {
            let chunk = (at..at + 20).map(|n| format!("n{n}")).collect::<Vec<_>>().join(" ");
            shell.report(ShellReport::MoreNames(chunk));
            assert_eq!(shell.knows("first", &dir, &dir), Some(true));
        }
        started.elapsed()
    }

    #[test]
    fn many_parts_of_names_keep_the_first() {
        many_parts();
    }

    /// The shell sends its names in parts of under 4 KiB; each part is taken in once, not all of them again on the
    /// next key, which made a long list quadratic.
    #[test]
    #[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
    fn budget_each_part_of_the_names_is_read_once() {
        let took = many_parts();
        ide_core::perf::durations("ide-ui-terminal: 3000 parts of the shell's names", &[took]);
        assert!(took < std::time::Duration::from_secs(3), "{took:?}");
    }
}
