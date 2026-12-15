//! Running the tests with coverage (E350): every tool that can runs all of its tests through the supervisor as a plain
//! run does, in a trusted folder of this Mac only (E22), its report written into the panel's scratch folder; once a
//! run ended its report is read on the disk lane. A remote workspace's tests run on its server, whose reports would
//! need the server to hand them back, so coverage is for folders of this Mac only and its button says so.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ide_core::explain::Explained;

use ide_test::coverage::{Coverage, Unavailable};
use ide_ui_common::util::set_label;

use crate::coverage::Pending;

use super::*;

impl TestsPanel {
    /// The header's buttons for coverage: run every test with it, and show or hide what it found.
    pub(super) fn coverage_buttons(&self) -> [Retained<NSButton>; 2] {
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let button =
            |name: &str, title: &str, action| ide_ui_common::panel::header_button(mtm, name, title, Some(me), action);
        let run = button(
            "chart.bar.doc.horizontal",
            t("Alle Tests mit Abdeckung ausführen"),
            sel!(ideTestsRunCoverage:),
        );
        let shown = button("eye", t("Abdeckung anzeigen"), sel!(ideTestsShowCoverage:));
        shown.setButtonType(objc2_app_kit::NSButtonType::PushOnPushOff);
        shown.setState(NSControlStateValueOn);
        *self.ivars().coverage.run.borrow_mut() = Some(run.clone());
        self.coverage_tools_found();
        [run, shown]
    }

    /// The folder's tools are known: the button that runs with coverage is enabled where one of them can, and says
    /// what is missing where none can.
    pub(super) fn coverage_tools_found(&self) {
        let Some(button) = self.ivars().coverage.run.borrow().clone() else {
            return;
        };
        let ready = availability(
            self.ivars().remote.is_some(),
            &self.ivars().tools.borrow(),
            login_path().as_deref(),
        );
        let title = t("Alle Tests mit Abdeckung ausführen");
        let said = match &ready {
            Ok(()) => title.to_string(),
            Err(why) => format!("{title} – {why}"),
        };
        button.setEnabled(ready.is_ok());
        button.setToolTip(Some(&ns(&said)));
        set_label(&button, Some(&said));
    }

    /// "Abdeckung anzeigen" was switched by `sender`.
    pub(super) fn coverage_shown(&self, sender: Option<&AnyObject>) {
        let on = sender
            .and_then(|s| s.downcast_ref::<NSButton>())
            .is_none_or(|b| b.state() == NSControlStateValueOn);
        self.ivars().coverage.shown.borrow_mut().hidden = !on;
        self.coverage_changed();
    }

    /// Runs every test of each tool that can with coverage, after finding the tools where they are not known yet.
    pub(crate) fn run_with_coverage(&self) {
        if self.ivars().remote.is_some() {
            self.say(t("Abdeckung gibt es nur für Ordner dieses Macs"));
            return;
        }
        if !self.may_run(true) {
            return;
        }
        if self.ivars().tools.borrow().is_empty() {
            self.ivars().listed.set(true);
            self.find_tools(|panel| {
                panel.list_found(false);
                panel.start_coverage();
            });
        } else {
            self.start_coverage();
        }
    }

    fn start_coverage(&self) {
        let path = login_path();
        let tools = self.ivars().tools.borrow().clone();
        self.ivars().coverage.shown.borrow_mut().start(SystemTime::now());
        for (tool, folder) in tools {
            match tool.coverage(&folder, &Scope::All, &self.scratch(), path.as_deref()) {
                Ok(plan) => {
                    self.ivars().board.borrow_mut().started(tool, &Scope::All);
                    let key = self.launch(tool, plan.command, Some(Scope::All));
                    self.ivars().coverage.shown.borrow_mut().wait_for(Pending {
                        key,
                        tool,
                        folder,
                        report: plan.report,
                        format: plan.format,
                    });
                }
                Err(why) => self.ivars().coverage.shown.borrow_mut().note(unavailable(tool, why)),
            }
        }
        self.show();
        self.coverage_changed();
        self.say_coverage_notes();
    }

    /// Runs with the keys `ended` ended: the reports of those with coverage are read on the disk lane.
    pub(super) fn coverage_runs_ended(&self, ended: &[u64]) {
        for key in ended {
            let pending = self.ivars().coverage.shown.borrow_mut().ended(*key);
            if let Some(pending) = pending {
                self.read_coverage(pending);
            }
        }
    }

    fn read_coverage(&self, pending: Pending) {
        let Pending {
            tool,
            folder,
            report,
            format,
            ..
        } = pending;
        let id = self.id();
        let queued = ide_core::lane::DISK.ask(
            move || ide_test::coverage::read_file(&format, &report, &folder),
            move |read| {
                main_soon(move || {
                    let (coverage, written) = read.unwrap_or_default();
                    crate::with_panel(id, |panel| panel.coverage_read(tool, &coverage, written));
                });
            },
        );
        if queued.is_err() {
            self.coverage_read(tool, &Coverage::default(), BTreeMap::new());
        }
    }

    /// The report of `tool` was read, with when its files were last written; one without a file names what the tool
    /// needs for it.
    fn coverage_read(&self, tool: Tool, coverage: &Coverage, written: BTreeMap<PathBuf, SystemTime>) {
        {
            let mut shown = self.ivars().coverage.shown.borrow_mut();
            shown.read();
            shown.wrote(written);
            if coverage.is_empty() {
                shown.note(match tool.coverage_needs() {
                    Some(needs) => tf(
                        "{} schrieb keinen Abdeckungsbericht; dafür braucht es {}.",
                        &[tool.name(), needs],
                    ),
                    None => tf("{} schrieb keinen Abdeckungsbericht.", &[tool.name()]),
                });
            } else {
                shown.took(coverage);
            }
        }
        self.coverage_changed();
        self.say_coverage_notes();
    }

    fn say_coverage_notes(&self) {
        let notes = self.ivars().coverage.shown.borrow_mut().notes_if_done();
        if !notes.is_empty() {
            self.say(&notes.join(" "));
        }
    }

    /// The list and the editors' marks show the coverage as it is now.
    fn coverage_changed(&self) {
        let rows = self.ivars().coverage.shown.borrow().rows(self.root());
        self.ivars().coverage.list.show(rows);
        crate::coverage::redraw(self);
    }
}

/// The login shell's PATH, where the programs that measure coverage are looked for.
fn login_path() -> Option<String> {
    let env = ide_ui_common::workspace_host::try_environment(Duration::ZERO).unwrap_or_default();
    ide_process::tool::var(&env, "PATH").map(str::to_string)
}

/// Whether any of `tools` can run with coverage on `path`, or why none can; a remote workspace's cannot. Before the
/// tools are found, a click finds them.
fn availability(remote: bool, tools: &[(Tool, PathBuf)], path: Option<&str>) -> Result<(), Explained> {
    if remote {
        return Err(Explained(t("Abdeckung gibt es nur für Ordner dieses Macs").to_string()));
    }
    let mut why = Vec::new();
    for (tool, _) in tools {
        match tool.coverage_ready(path) {
            Ok(()) => return Ok(()),
            Err(not) => why.push(unavailable(*tool, not)),
        }
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(Explained(why.join(" ")))
    }
}

/// What the panel says of `tool`, which cannot run with coverage.
fn unavailable(tool: Tool, why: Unavailable) -> String {
    match why {
        Unavailable::Missing(program) => tf("Abdeckung für {} braucht {}.", &[tool.name(), program]),
        Unavailable::Unsupported => tf("{} misst keine Abdeckung.", &[tool.name()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_runs_where_one_tool_can_and_says_what_is_missing_where_none_can() {
        let cargo = (Tool::Cargo, PathBuf::from("/p"));
        let go = (Tool::Go, PathBuf::from("/p/backend"));
        assert_eq!(availability(false, &[], None), Ok(()), "a click finds the tools first");
        assert_eq!(availability(false, &[cargo.clone(), go], None), Ok(()));
        let missing = availability(false, std::slice::from_ref(&cargo), Some("/nonexistent")).unwrap_err();
        assert_eq!(
            missing.0,
            tf("Abdeckung für {} braucht {}.", &["cargo test", "cargo-llvm-cov"])
        );
        let bun = availability(false, &[(Tool::Bun, PathBuf::from("/p"))], None).unwrap_err();
        assert_eq!(bun.0, tf("{} misst keine Abdeckung.", &["bun test"]));
        assert_eq!(
            availability(true, &[cargo], None),
            Err(Explained(t("Abdeckung gibt es nur für Ordner dieses Macs").to_string())),
            "a remote workspace's reports stay on its server"
        );
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
