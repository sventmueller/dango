//! Test coverage in the panel (E350): the header's button that runs every test with it, enabled where a tool can, the
//! one that shows or hides what it found, and the list of the files.

use ide_core::explain::Explained;
use ide_ui_common::util::set_label;

use crate::model::unavailable;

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
    pub(crate) fn coverage_tools_found(&self) {
        let Some(button) = self.ivars().coverage.run.borrow().clone() else {
            return;
        };
        let ready = availability(
            self.ivars().folder.remote().is_some(),
            self.flow().tools(),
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
}

/// Whether any of `tools` can run with coverage on `path`, or why none can; of a `remote` workspace's tools, whose
/// PATH is the server's, only that Dango measures them is known. Before the tools are found, a click finds them.
fn availability(remote: bool, tools: &[(Tool, PathBuf)], path: Option<&str>) -> Result<(), Explained> {
    let mut why = Vec::new();
    for (tool, _) in tools {
        let ready = if remote {
            tool.coverage_measured()
        } else {
            tool.coverage_ready(path)
        };
        match ready {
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

#[cfg(test)]
mod tests {
    use splat_i18n::tf;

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
            Ok(()),
            "the PATH of a remote workspace's server is not this Mac's"
        );
        let bun = availability(true, &[(Tool::Bun, PathBuf::from("/p"))], None).unwrap_err();
        assert_eq!(bun.0, tf("{} misst keine Abdeckung.", &["bun test"]));
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
