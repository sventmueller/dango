//! What the view does once commands finished, each read by its block, not by what the view shows: the problems a
//! failed command printed go to the app for the editor's marks (E349), and what its output suggests to run instead is
//! offered at its block, to be typed, never run (E348).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_terminal::fixes::{self, Fix};
use ide_terminal::problems::{self, MOST_LINES};
use ide_terminal::session::FinishedBlock;
use objc2::DefinedClass;
use objc2_app_kit::NSBeep;
use splat_i18n::tf;

use super::Blocks;
use crate::host::{FileProblem, Finished, PortHolder};
use crate::view::TerminalView;
use ide_ui_common::util::main_soon;

/// How many commands that finished at once are read; more come only from output replayed in bulk.
const MOST_BLOCKS: usize = 4;

/// A command the view offers at a failed block, to be typed into the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    /// The block whose command failed.
    pub(crate) block: u64,
    pub(crate) command: String,
    /// What the offer says before the command, such as the program that holds a port.
    pub(crate) reason: Option<String>,
}

impl Offer {
    /// What the offer's button says.
    pub(crate) fn title(&self) -> String {
        let offer = tf("Stattdessen eintippen: {}", &[&self.command]);
        match &self.reason {
            Some(reason) => format!("{reason} · {offer}"),
            None => offer,
        }
    }
}

impl Blocks {
    /// Reads the commands that finished since the last time, each by its block: the app hears of each, and the newest
    /// failed one may get an offer.
    pub(crate) fn commands_finished(&self, view: &TerminalView) {
        let after = self.seen.get();
        let lines = u64::try_from(MOST_LINES).unwrap_or(u64::MAX);
        let finished = view
            .with_session(|session| session.finished_after(after, MOST_BLOCKS, lines))
            .unwrap_or_default();
        let Some(newest) = finished.last().map(|block| block.block.id) else {
            return;
        };
        self.seen.set(Some(newest));
        if self.offer.borrow_mut().take().is_some() {
            self.update(view);
        }
        let remote = view.ivars().process.is_remote() || view.ivars().process.runs_ssh();
        for block in finished {
            if block.block.failed() && block.block.id == newest {
                offer(view, &block, remote);
            }
            let folder = match block.block.directory.as_deref() {
                Some(directory) if directory.is_local() => Some(directory.path.clone()),
                Some(_) => None,
                None => (!remote).then(|| view.ivars().process.cwd()),
            };
            if let Some(folder) = folder {
                report(view, block, folder);
            }
        }
    }

    /// Puts the offered command into the input without running it; whether it went in.
    pub(crate) fn accept_offer(&self, view: &TerminalView) -> bool {
        let Some(offer) = self.offer.borrow_mut().take() else {
            return false;
        };
        self.update(view);
        let typed = type_command(view, &offer.command);
        if !typed {
            NSBeep();
        }
        typed
    }

    fn set_offer(&self, view: &TerminalView, offer: Offer) {
        if !fixes::typeable(&offer.command) {
            return;
        }
        *self.offer.borrow_mut() = Some(offer);
        self.update(view);
    }
}

/// Types `command` where the user types: into the input field while it shows, else at the shell's prompt while its
/// line is empty. Text that would act as keys or run anything is refused, as a paste of it would be asked about.
fn type_command(view: &TerminalView, command: &str) -> bool {
    if !fixes::typeable(command) || ide_terminal::paste::paste_risk(command, false).is_some() {
        return false;
    }
    if let Some(field) = view.ivars().field.input().filter(|field| field.is_visible()) {
        field.set_text(command);
        return true;
    }
    view.with_session(|session| {
        let empty = session
            .typed_line()
            .is_some_and(|(typed, _)| typed.text.trim().is_empty());
        if empty {
            session.type_bytes(command.as_bytes().to_vec());
        }
        empty
    })
    .unwrap_or(false)
}

/// Offers what the output of the failed command in `finished` suggests; a port taken on another machine is not looked
/// up among the programs of this Mac.
fn offer(view: &TerminalView, finished: &FinishedBlock, remote: bool) {
    let command = finished.block.command.as_deref().unwrap_or_default();
    let block = finished.block.id;
    match fixes::fix(command, &finished.output) {
        Some(Fix::Command(command)) => view.ivars().blocks.set_offer(
            view,
            Offer {
                block,
                command,
                reason: None,
            },
        ),
        Some(Fix::Port(port)) if remote => view.ivars().blocks.set_offer(view, port_offer(block, port, None)),
        Some(Fix::Port(port)) => {
            let id = view.id();
            let session = view.ivars().blocks.session.get();
            let answer = move |holder: Option<PortHolder>| {
                let Some(view) = crate::find(id) else { return };
                let blocks = &view.ivars().blocks;
                if blocks.session.get() == session && blocks.seen.get() == Some(block) {
                    blocks.set_offer(&view, port_offer(block, port, holder));
                }
            };
            crate::host::ports_host().port_holder(port, Box::new(answer));
        }
        None => {}
    }
}

/// Ending the program that holds `port`, or with none known, asking who does.
fn port_offer(block: u64, port: u16, holder: Option<PortHolder>) -> Offer {
    match holder {
        Some(holder) => Offer {
            block,
            command: format!("kill {}", holder.pid),
            reason: Some(tf(
                "Port {} belegt von {} (PID {})",
                &[&port.to_string(), &holder.name, &holder.pid.to_string()],
            )),
        },
        None => Offer {
            block,
            command: format!("lsof -nP -iTCP:{port} -sTCP:LISTEN"),
            reason: Some(tf("Port {} ist schon belegt", &[&port.to_string()])),
        },
    }
}

/// Hands the app the command of `finished`, run in `folder`, with the problems it printed if it failed, read on the
/// work lane.
fn report(view: &TerminalView, finished: FinishedBlock, folder: PathBuf) {
    let FinishedBlock { block, output } = finished;
    let Some(code) = block.exit_code else { return };
    let Some(command) = block.command.as_deref().map(str::trim).filter(|c| !c.is_empty()) else {
        return;
    };
    let mut report = Finished {
        session: view.ivars().blocks.session.get(),
        block: block.id,
        command: command.to_string(),
        folder,
        failed: code != 0,
        problems: Vec::new(),
    };
    if !report.failed {
        crate::host::events_host().command_finished(view.id(), report);
        return;
    }
    let id = view.id();
    let folder = report.folder.clone();
    let read = move || located(&problems::scan(&output), &folder);
    let answer = move |found: Option<Vec<FileProblem>>| {
        report.problems = found.unwrap_or_default();
        main_soon(move || {
            if crate::find(id).is_some() {
                crate::host::events_host().command_finished(id, report);
            }
        });
    };
    if ide_core::lane::WORK.ask(read, answer).is_err() {
        ide_core::diag::report("reading a failed command's problems", "the work lane took no more work");
    }
}

/// `found` in the files that exist, their paths resolved in `folder` and as editor tabs know them.
fn located(found: &[problems::Problem], folder: &Path) -> Vec<FileProblem> {
    let mut files: HashMap<&str, Option<PathBuf>> = HashMap::new();
    found
        .iter()
        .filter_map(|problem| {
            let path = files
                .entry(problem.path.as_str())
                .or_insert_with(|| existing(folder, &problem.path))
                .clone()?;
            Some(FileProblem {
                path,
                problem: problem.clone(),
            })
        })
        .collect()
}

fn existing(folder: &Path, printed: &str) -> Option<PathBuf> {
    ide_core::main_guard::blocking("looking for a file a command named");
    let path = match printed.strip_prefix("~/") {
        Some(rest) => ide_core::home().join(rest),
        None => folder.join(printed),
    };
    path.canonicalize().ok().filter(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_keep_only_files_that_exist_found_in_the_commands_folder() {
        let folder = std::env::temp_dir().join(format!("ide-ui-terminal-finished-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::write(folder.join("src/main.rs"), "fn main() {}\n").unwrap();
        let found = problems::scan("src/main.rs:1:4: error: oops\nsrc/gone.rs:2:1: error: missing\n");
        let located = located(&found, &folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(located.len(), 1);
        assert!(located[0].path.ends_with("src/main.rs") && located[0].path.is_absolute());
        assert_eq!(located[0].problem.column, Some(4));
    }

    #[test]
    fn a_port_offer_ends_the_holder_or_asks_who_holds_it() {
        let holder = PortHolder {
            pid: 4242,
            name: "node".into(),
        };
        assert_eq!(port_offer(1, 3000, Some(holder)).command, "kill 4242");
        assert_eq!(port_offer(1, 3000, None).command, "lsof -nP -iTCP:3000 -sTCP:LISTEN");
    }
}
