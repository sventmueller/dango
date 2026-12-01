//! `/review`: what the agent reviews, the uncommitted changes, the changes against a base branch, a commit, or what
//! instructions ask for. The review runs as a turn of the conversation; with instructions typed after the command it
//! starts at once.

use objc2_app_kit::NSTextField;
use splat_i18n::t;

use super::backend::Backend;
use super::model::{Blocked, ReviewTarget};
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use crate::ui;
use ide_core::explain::Explained;

/// The base branch the form offers first.
const BASE: &str = "main";

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Backend, rest: &str) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    show(tab, open);
    if !rest.is_empty() {
        start(tab, ReviewTarget::Custom(rest.to_string()));
    }
}

/// The choice of what to review, the fields each choice needs, and Start.
fn show(tab: &AgentTab, open: &Open) {
    let mtm = tab.mtm;
    open.clear_fields();
    let targets: Vec<(&str, Blocked)> = [
        t("Nicht committete Änderungen"),
        t("Änderungen gegen einen Basis-Branch"),
        t("Ein Commit"),
        t("Eigene Anweisungen"),
    ]
    .into_iter()
    .map(|name| (name, None))
    .collect();
    let base = rows::field(mtm, open, "base", t("Basis-Branch"));
    if let Some(field) = (&*base as &objc2::runtime::AnyObject).downcast_ref::<NSTextField>() {
        field.setStringValue(&ide_ui_common::util::ns(BASE));
    }
    open.frame.set_rows(&[
        rows::labelled(
            mtm,
            t("Prüfen"),
            &rows::choice(mtm, open, "target", t("Prüfen"), &targets),
        ),
        rows::labelled(mtm, t("Branch"), &base),
        rows::labelled(
            mtm,
            t("Commit"),
            &rows::field(mtm, open, "commit", t("SHA des Commits")),
        ),
        rows::labelled(
            mtm,
            t("Anweisungen"),
            &rows::field(mtm, open, "custom", t("Worauf soll der Review achten?")),
        ),
    ]);
    open.frame.set_notice(None);
    let go = rows::button(mtm, open, t("Review starten"), |tab| {
        let Some(open) = tab.dialog.borrow().clone() else {
            return;
        };
        match target(&open) {
            Ok(target) => start(tab, target),
            Err(why) => open.frame.set_notice(Some(why)),
        }
    });
    go.setKeyEquivalent(&ide_ui_common::util::ns("\r"));
    open.frame.set_buttons(&[ui::view(&go)]);
}

/// What the form asks to review, or what it lacks for that.
fn target(open: &Open) -> Result<ReviewTarget, &'static str> {
    target_of(
        open.chosen("target").unwrap_or(0),
        &open.text("base"),
        &open.text("commit"),
        &open.text("custom"),
    )
}

/// The target the choice `chosen` stands for with the form's texts, or what it lacks.
fn target_of(chosen: usize, base: &str, commit: &str, custom: &str) -> Result<ReviewTarget, &'static str> {
    match chosen {
        0 => Ok(ReviewTarget::Uncommitted),
        1 if base.is_empty() => Err(t("Der Branch fehlt.")),
        1 => Ok(ReviewTarget::BaseBranch(base.to_string())),
        2 if commit.is_empty() => Err(t("Der Commit fehlt.")),
        2 => Ok(ReviewTarget::Commit {
            sha: commit.to_string(),
            title: None,
        }),
        _ if custom.is_empty() => Err(t("Die Anweisungen fehlen.")),
        _ => Ok(ReviewTarget::Custom(custom.to_string())),
    }
}

/// Starts the review of `target`; the overlay closes once it runs, as it shows in the conversation.
fn start(tab: &AgentTab, target: ReviewTarget) {
    let Some(open) = tab.dialog.borrow().clone() else {
        return;
    };
    open.frame.set_notice(Some(t("Wird ausgeführt …")));
    let done = answer(
        tab.mtm,
        &open,
        |tab, open, result: Result<(), Explained>| match result {
            Ok(()) => tab.close_dialog(),
            Err(why) => open.frame.set_notice(Some(&why.0)),
        },
    );
    super::backend::of(tab).review(target, Box::new(done));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_needs_its_own_field() {
        assert_eq!(target_of(0, "", "", ""), Ok(ReviewTarget::Uncommitted));
        assert_eq!(
            target_of(1, "main", "", ""),
            Ok(ReviewTarget::BaseBranch("main".into()))
        );
        assert_eq!(target_of(1, "", "abc", "x"), Err(t("Der Branch fehlt.")));
        assert_eq!(
            target_of(2, "main", "abc123", ""),
            Ok(ReviewTarget::Commit {
                sha: "abc123".into(),
                title: None
            })
        );
        assert_eq!(target_of(2, "main", "", ""), Err(t("Der Commit fehlt.")));
        assert_eq!(
            target_of(3, "main", "", "auth"),
            Ok(ReviewTarget::Custom("auth".into()))
        );
        assert_eq!(target_of(3, "main", "", ""), Err(t("Die Anweisungen fehlen.")));
    }
}
