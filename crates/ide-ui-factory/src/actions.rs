//! What an order's commands do, from its tab, a context menu or "Ablage ▸ Auftrag": the factory gets the command
//! through the host, after a sheet where the command needs words or can lose work (E101), and every view of the
//! folder shows the result.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Weak;

use ide_factory::{HunkId, InputKind, OrderId, Refusal};
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::{Files, Workspace};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSScrollView, NSTextField, NSTextView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::host::{State, host};
use crate::model::detail::{AcceptBlock, Command, Detail};
use crate::model::words;

/// Where a command runs: the window, its folder and the crate's state.
#[derive(Clone)]
pub(crate) struct Target {
    window: Workspace,
    root: PathBuf,
    state: Weak<State>,
}

impl Target {
    pub(crate) fn new(window: Workspace, root: PathBuf, state: Weak<State>) -> Target {
        Target { window, root, state }
    }

    pub(crate) fn window(&self) -> Workspace {
        self.window
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn state(&self) -> Option<std::rc::Rc<State>> {
        self.state.upgrade()
    }

    /// Every view of the folder reads the factory again.
    pub(crate) fn refresh(&self) {
        if let Some(state) = self.state() {
            crate::changed(&state, &self.root);
        }
    }
}

/// Runs `command` on the order `id`, as its model at this moment allows.
pub(crate) fn run_on(target: &Target, id: &OrderId, command: Command) {
    if let Some(detail) = host().factory(target.root()).order(id) {
        run(target, &detail, command, &BTreeSet::new());
    }
}

/// Runs `command` on `detail`'s order; `rejected` are the sections the user turned down at acceptance (G2, C55).
pub(crate) fn run(target: &Target, detail: &Detail, command: Command, rejected: &BTreeSet<HunkId>) {
    if !detail.can(command) {
        if command == Command::Accept && detail.accept_block() == Some(AcceptBlock::OpenDiffFirst) {
            tell(target, t("Bei hoher Risikoklasse zuerst den Diff öffnen."));
        }
        return;
    }
    if let Some(input) = detail.input(command, rejected) {
        confirm_rejected(target, input);
        return;
    }
    let id = detail.id().clone();
    match command {
        Command::Accept => accept(target, detail, rejected),
        Command::OpenDiff => {
            if host().open_diff(target.window().id(), target.root(), &id) {
                send(target, InputKind::DiffOpened(id));
            } else {
                // The tab's own diff counts as opened once every file in it was looked through.
                crate::order::open_review(target, &id);
            }
        }
        Command::OpenSession => host().open_session(target.window().id(), target.root(), &id),
        Command::OpenReport => open_reports(target, detail),
        Command::OpenTerminal => {
            if let Some(tree) = detail.worktree() {
                host().open_terminal(target.window().id(), Path::new(tree));
            }
        }
        Command::MergeRequest => {
            if let Some(branch) = detail.merge_branch() {
                host().open_merge_request(target.window().id(), target.root(), branch);
            }
        }
        Command::ShowChange => {
            if let Some(url) = detail.change_url() {
                host().open_change(target.window().id(), url);
            }
        }
        Command::BackToBuilder => ask_text(
            target,
            &tf("„{}“ zurück an den Builder", &[detail.title()]),
            t("Der Kommentar geht mit dem nächsten Zug an den Builder."),
            t("Zurückgeben"),
            "",
            move |target, text| send(target, InputKind::BackToBuilder(id, text)),
        ),
        Command::ChangeCriteria => ask_text(
            target,
            &tf("Kriterien von „{}“ ändern", &[detail.title()]),
            t("Ein Kriterium je Zeile. Die Änderung macht den Prüfbericht ungültig und geht an Builder und Prüfer."),
            t("Ändern"),
            detail.criteria_text(),
            move |target, text| send(target, InputKind::ChangeCriteria(id, text)),
        ),
        Command::Abort => abort(target, detail),
        Command::Delete => delete(target, detail),
        _ => {}
    }
}

/// Hands `input` to the factory and shows what it refused once it answered; then every view of the folder shows the
/// result.
pub(crate) fn send(target: &Target, input: InputKind) {
    host().factory(target.root()).send(input, told(target));
}

/// What hears what the factory of `target`'s folder refused of a command, and tells the user.
pub(crate) fn told(target: &Target) -> crate::Then<Vec<Refusal>> {
    under_way(target, |target, refused: Vec<Refusal>| refusals(target, &refused))
}

/// What hears the outcome of a command to the factory of `target`'s folder: until it comes, the folder's views say
/// that a command is under way; then `then` takes the outcome and every view of the folder reads the factory again.
pub(crate) fn under_way<T: 'static>(target: &Target, then: impl FnOnce(&Target, T) + 'static) -> crate::Then<T> {
    if let Some(state) = target.state() {
        *state.under_way.borrow_mut().entry(target.root.clone()).or_default() += 1;
    }
    target.refresh();
    let target = target.clone();
    Box::new(move |outcome| {
        if let Some(state) = target.state() {
            let mut under_way = state.under_way.borrow_mut();
            if let Some(count) = under_way.get_mut(&target.root) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    under_way.remove(&target.root);
                }
            }
        }
        target.refresh();
        then(&target, outcome);
    })
}

/// Whether a command to the factory of `root` has no outcome yet.
pub(crate) fn is_under_way(state: &State, root: &Path) -> bool {
    state.under_way.borrow().contains_key(root)
}

/// What the views say while a command to the factory has no outcome yet.
pub(crate) fn under_way_words() -> &'static str {
    t("Ein Befehl an die Software Factory läuft …")
}

/// Tells the user why the factory refused, if it did.
pub(crate) fn refusals(target: &Target, refused: &[Refusal]) {
    let words: Vec<String> = refused.iter().map(words::refusal).collect();
    if !words.is_empty() {
        tell(target, &words.join("\n"));
    }
}

fn tell(target: &Target, words: &str) {
    let Some(window) = target.window().window() else { return };
    Alert::new(window.mtm(), t("Die Software Factory hat den Befehl nicht ausgeführt"))
        .informative(words)
        .button(t("OK"), Role::Plain)
        .sheet(&window, |_| {});
}

/// Opens each Markdown file of the path scope the order wrote in its worktree or, once it is done, the copy the
/// take-over kept; says so when there is none.
fn open_reports(target: &Target, detail: &Detail) {
    let named = detail.reports().join(", ");
    let (folder, missing) = match detail.worktree() {
        Some(tree) => (
            PathBuf::from(tree),
            tf("Der Auftrag hat {} nicht geschrieben.", &[&named]),
        ),
        None => (
            ide_factory::reports::folder(target.root(), detail.id()),
            tf("Von {} ist keine Kopie gesichert.", &[&named]),
        ),
    };
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    let (target, reports) = (target.clone(), detail.reports().to_vec());
    ide_ui_common::disk::asked_here(
        mtm,
        &ide_core::lane::READS,
        "looking for an order's reports",
        move || written(&folder, &reports),
        move |written| {
            if written.is_empty() {
                tell(&target, &missing);
            }
            for path in written {
                target.window().open_file(&path);
            }
        },
    );
}

fn accept(target: &Target, detail: &Detail, rejected: &BTreeSet<HunkId>) {
    if let Some(input) = detail.accept(rejected) {
        confirm_rejected(target, input);
    }
}

/// Sends `input`, after asking first when its acceptance (G2) turns sections down (C55).
fn confirm_rejected(target: &Target, input: InputKind) {
    let count = rejected_count(&input);
    if count == 0 {
        send(target, input);
        return;
    }
    let Some(window) = target.window().window() else { return };
    let target = target.clone();
    Alert::new(window.mtm(), &tf("{} Abschnitte verwerfen und den Rest abnehmen?", &[&count.to_string()]))
        .informative(t(
            "Aus den übrigen Abschnitten entsteht ein neuer Stand. Prüfschritte und Prüfer laufen für ihn erneut, danach schließt die Abnahme für genau diesen Stand ab.",
        ))
        .button(t("Verwerfen und abnehmen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .sheet(&window, move |response| {
            if first(response) {
                send(&target, input);
            }
        });
}

fn abort(target: &Target, detail: &Detail) {
    let Some(window) = target.window().window() else { return };
    let id = detail.id().clone();
    let target = target.clone();
    Alert::new(window.mtm(), &tf("„{}“ abbrechen?", &[detail.title()]))
        .warning()
        .informative(t(
            "Der Worktree des Auftrags wird entfernt, mit allem, was noch nicht übernommen ist. Protokoll und Prüfbericht bleiben.",
        ))
        .button(t("Auftrag abbrechen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .sheet(&window, move |response| {
            if first(response) {
                send(&target, InputKind::Abort(id));
            }
        });
}

fn delete(target: &Target, detail: &Detail) {
    let Some(window) = target.window().window() else { return };
    let id = detail.id().clone();
    let target = target.clone();
    Alert::new(window.mtm(), &tf("„{}“ löschen?", &[detail.title()]))
        .warning()
        .informative(t(
            "Protokoll, Prüfbericht und die gesicherten Berichte des Auftrags werden gelöscht, und er verschwindet aus der Software Factory. Übernommener Code bleibt.",
        ))
        .button(t("Auftrag löschen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .sheet(&window, move |response| {
            if first(response) {
                send(&target, InputKind::Delete(id));
            }
        });
}

/// Asks in a sheet for a text that starts as `start`; `then` gets it unless the user cancels or leaves it empty.
fn ask_text(
    target: &Target,
    message: &str,
    info: &str,
    action: &str,
    start: &str,
    then: impl FnOnce(&Target, String) + 'static,
) {
    let Some(window) = target.window().window() else { return };
    let (scroll, view) = text_area(&window, start);
    view.setAccessibilityLabel(Some(&ns(message)));
    let target = target.clone();
    let typed = view.clone();
    Alert::new(window.mtm(), message)
        .informative(info)
        .accessory(&scroll)
        .focus(&view)
        .button(action, Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .sheet(&window, move |response| {
            let text = typed.string().to_string().trim().to_string();
            if first(response) && !text.is_empty() {
                then(&target, text);
            }
        });
}

/// A text view of several lines in a scroll view, for an alert's accessory.
pub(crate) fn text_area(window: &NSWindow, start: &str) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let mtm: MainThreadMarker = window.mtm();
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(360.0, 120.0));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setRichText(false);
    view.setFont(Some(&ide_ui_common::style::body()));
    view.setString(&ns(start));
    view.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);
    scroll.setDocumentView(Some(&view));
    (scroll, view)
}

/// A field of one line for an alert's accessory.
pub(crate) fn line_field(mtm: MainThreadMarker, start: &str, placeholder: &str) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(start), mtm);
    field.setPlaceholderString(Some(&ns(placeholder)));
    ide_ui_common::util::set_label(&field, Some(placeholder));
    field
}

/// The files of `reports` that lie in `folder`, in their order.
fn written(folder: &Path, reports: &[String]) -> Vec<PathBuf> {
    ide_core::main_guard::blocking("looking for an order's reports");
    reports
        .iter()
        .map(|report| folder.join(report))
        .filter(|path| path.is_file())
        .collect()
}

/// How many sections the acceptance (G2) of `input` turns down.
fn rejected_count(input: &InputKind) -> usize {
    match input {
        InputKind::Accept { rejected, .. }
        | InputKind::KeepBranch { rejected, .. }
        | InputKind::Publish { rejected, .. } => rejected.len(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunks(count: usize) -> Vec<HunkId> {
        (0..count).map(|n| HunkId(format!("h{n}"))).collect()
    }

    #[test]
    fn every_kind_of_acceptance_counts_its_rejected_sections() {
        let order = OrderId("o1".into());
        let accept = InputKind::Accept {
            order: order.clone(),
            fingerprint: "f".into(),
            rejected: hunks(2),
        };
        let keep = InputKind::KeepBranch {
            order: order.clone(),
            fingerprint: "f".into(),
            rejected: hunks(1),
        };
        let publish = InputKind::Publish {
            order,
            fingerprint: Some("f".into()),
            rejected: hunks(3),
            texts: ide_factory::publish::Outgoing::default(),
        };
        assert_eq!(rejected_count(&accept), 2);
        assert_eq!(rejected_count(&keep), 1);
        assert_eq!(rejected_count(&publish), 3);
    }

    #[test]
    fn an_acceptance_of_everything_and_other_inputs_ask_nothing() {
        let accept = InputKind::Accept {
            order: OrderId("o1".into()),
            fingerprint: "f".into(),
            rejected: Vec::new(),
        };
        assert_eq!(rejected_count(&accept), 0);
        assert_eq!(rejected_count(&InputKind::Abort(OrderId("o1".into()))), 0);
    }

    #[test]
    fn only_the_reports_written_as_files_open() {
        let dir = std::env::temp_dir().join(format!("factory-reports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/folder.md")).unwrap();
        std::fs::write(dir.join("docs/plan.md"), "plan").unwrap();
        std::fs::write(dir.join("notes.md"), "notes").unwrap();
        let reports = ["notes.md", "docs/missing.md", "docs/folder.md", "docs/plan.md"].map(String::from);
        assert_eq!(
            written(&dir, &reports),
            [dir.join("notes.md"), dir.join("docs/plan.md")]
        );
        assert!(written(&dir.join("absent"), &reports).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
