//! The sheets of the Git panel and the diff tab: confirmations, git's output, findings of the secrets check and the
//! name of a new branch.

use ide_git::PullMode;
use ide_ui_common::alert::{self, Alert, Role, first};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSFont, NSScrollView, NSTextField, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::ns;

/// Asks before something that cannot be undone; `then` runs when the user agrees.
pub(crate) fn confirm(window: &NSWindow, message: &str, info: &str, action: &str, then: impl FnOnce() + 'static) {
    Alert::new(window.mtm(), message)
        .warning()
        .informative(info)
        .button(action, Role::Destructive)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(window, agreed(then));
}

/// Offers to save the open documents `names` before a stash action, which sees only the files on disk; `then` runs
/// when the user chooses to save.
pub(crate) fn save_first(window: &NSWindow, names: &[String], then: impl FnOnce() + 'static) {
    let message = match names {
        [one] => tf("„{}“ hat ungesicherte Änderungen.", &[one]),
        many => tf("{} Dateien haben ungesicherte Änderungen.", &[&many.len().to_string()]),
    };
    Alert::new(window.mtm(), &message)
        .informative(t(
            "Der Stash sieht nur, was auf der Platte steht. Sichere zuerst, damit deine Änderungen dabei sind.",
        ))
        .button(t("Sichern"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(window, agreed(then));
}

/// Asks for the message of a new stash entry and whether untracked files go along; `then` gets both.
pub(crate) fn stash_options(window: &NSWindow, then: impl FnOnce(String, bool) + 'static) {
    let mtm = window.mtm();
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    field.setPlaceholderString(Some(&ns(t("Nachricht (freiwillig)"))));
    ide_ui_common::util::set_label(&field, Some(t("Nachricht (freiwillig)")));
    // SAFETY: Without a target and an action the checkbox sends nothing; its state is read when the sheet ends.
    let untracked = unsafe {
        objc2_app_kit::NSButton::checkboxWithTitle_target_action(
            &ns(t("Mit nicht versionierten Dateien")),
            None,
            None,
            mtm,
        )
    };
    let stack = objc2_app_kit::NSStackView::new(mtm);
    stack.setOrientation(objc2_app_kit::NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
    stack.setSpacing(ide_ui_common::style::space::M);
    stack.addArrangedSubview(&field);
    stack.addArrangedSubview(&untracked);
    field.widthAnchor().constraintEqualToConstant(260.0).setActive(true);
    scale::follow(&stack);
    stack.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(260.0), scaled(54.0)),
    ));
    let alert = Alert::new(mtm, t("Änderungen stashen"))
        .informative(t(
            "Die Änderungen verlassen die Arbeitskopie und lassen sich später wieder anwenden.",
        ))
        .button(t("Stashen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&stack)
        .focus(&field);
    let typed = field.clone();
    alert.sheet(window, move |response| {
        if first(response) {
            let with = untracked.state() == objc2_app_kit::NSControlStateValueOn;
            then(typed.stringValue().to_string().trim().to_string(), with);
        }
    });
}

/// Asks once whether `provider`, which is not on this Mac, may get the request for a commit message, and says what
/// goes there (E101); `then` runs when the user allows it.
#[cfg(feature = "messages")]
pub(crate) fn consent(window: &NSWindow, provider: &str, then: impl FnOnce() + 'static) {
    Alert::new(window.mtm(), &tf("Änderungen an {} senden?", &[provider]))
        .informative(&tf(
            "Für die Commit-Nachricht gehen an {}: der vorgemerkte Diff, ohne Vorgemerktes alle Änderungen, der Name des Branches und die letzten zehn Betreffzeilen. Vorher prüft gitleaks diesen Text auf Secrets; bei einem Fund geht nichts hinaus. Die Erlaubnis lässt sich in den Einstellungen unter „Agent“ zurücknehmen.",
            &[provider],
        ))
        .button(t("Erlauben"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(window, agreed(then));
}

/// Shows what git or a hook printed.
pub(crate) fn output(window: &NSWindow, message: &str, text: &str) {
    Alert::new(window.mtm(), message)
        .button(t("OK"), Role::Plain)
        .accessory(&text_box(window, text))
        .sheet(window, |_| {});
}

/// Lists possible secrets before a commit or push; `then` learns whether the user goes on anyway.
#[cfg(feature = "secrets")]
pub(crate) fn secrets(
    window: &NSWindow,
    findings: &[ide_git::Finding],
    action: &str,
    then: impl FnOnce(bool) + 'static,
) {
    let lines: Vec<String> = findings
        .iter()
        .map(|f| {
            let place = match &f.commit {
                Some(commit) => tf(
                    "{}:{} in {}",
                    &[&f.file.display().to_string(), &f.line.to_string(), commit.short()],
                ),
                None => format!("{}:{}", f.file.display(), f.line),
            };
            format!("{place}\n    {} — {}", f.rule, f.description)
        })
        .collect();
    let message = match findings.len() {
        1 => t("Möglicherweise ein Secret gefunden").to_string(),
        n => tf("Möglicherweise {} Secrets gefunden", &[&n.to_string()]),
    };
    Alert::new(window.mtm(), &message)
        .critical()
        .informative(t(
            "gitleaks hält diese Stellen für Zugangsdaten. Prüf sie, bevor sie das Repository verlassen.",
        ))
        .accessory(&text_box(window, &lines.join("\n")))
        .button(action, Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .sheet(window, move |response| then(first(response)));
}

/// Asks how to join a branch that diverged from its upstream; `then` gets the choice, `None` when the user cancels.
pub(crate) fn pull_mode(window: &NSWindow, then: impl FnOnce(Option<PullMode>) + 'static) {
    Alert::new(
        window.mtm(),
        t("Lokaler und entfernter Branch sind auseinandergelaufen"),
    )
    .informative(t(
        "Zusammenführen legt einen Merge-Commit an; Rebase setzt deine Commits auf die neuen des Remotes. Beides verwirft nichts.",
    ))
    .button(t("Zusammenführen"), Role::Plain)
    .button(t("Rebase"), Role::Plain)
    .button(t("Abbrechen"), Role::Plain)
    .sheet(window, move |response| {
        then(match response {
            r if r == NSAlertFirstButtonReturn => Some(PullMode::Merge),
            r if r == NSAlertSecondButtonReturn => Some(PullMode::Rebase),
            _ => None,
        });
    });
}

/// Asks, under `title`, for the name of a new branch that starts where `info` says; `then` gets it unless the user
/// cancels or leaves it empty.
pub(crate) fn branch_name(window: &NSWindow, title: &str, info: &str, then: impl FnOnce(String) + 'static) {
    let mtm = window.mtm();
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(260.0), scaled(24.0)),
    ));
    field.setPlaceholderString(Some(&ns(t("feature/name"))));
    let alert = Alert::new(mtm, title)
        .informative(info)
        .button(t("Anlegen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field);
    let typed = field.clone();
    alert.sheet(window, move |response| {
        let name = typed.stringValue().to_string().trim().to_string();
        if first(response) && !name.is_empty() {
            then(name);
        }
    });
}

/// Asks for the name of a new tag at the commit `short` and for its message; `then` gets them unless the user cancels or
/// leaves the name empty, without a message for a tag that is only a name (E570).
pub(crate) fn tag(window: &NSWindow, short: &str, then: impl FnOnce(String, Option<String>) + 'static) {
    let mtm = window.mtm();
    let field = |placeholder: &str| {
        let field = NSTextField::textFieldWithString(&ns(""), mtm);
        field.setPlaceholderString(Some(&ns(placeholder)));
        field
    };
    let (name, message) = (field("v1.0"), field(t("freiwillig")));
    let titles = [t("Name:"), t("Nachricht:")].map(|title| ide_ui_common::util::label(mtm, title));
    let gap = ide_ui_common::style::space::M;
    let widest = titles.iter().map(|title| title.fittingSize().width).fold(0.0, f64::max);
    let grid = objc2_app_kit::NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
    grid.setRowSpacing(gap);
    grid.setColumnSpacing(gap);
    grid.setRowAlignment(objc2_app_kit::NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0)
        .setXPlacement(objc2_app_kit::NSGridCellPlacement::Trailing);
    for (title, field) in titles.iter().zip([&name, &message]) {
        // Titles and fields together are as wide as the single field of the other sheets.
        let width = (260.0 - gap - widest).max(140.0);
        field.widthAnchor().constraintEqualToConstant(width).setActive(true);
        ide_ui_common::util::set_title_element(field, title);
        grid.addRowWithViews(&objc2_foundation::NSArray::from_slice(&[
            &**title as &objc2_app_kit::NSView,
            field,
        ]));
    }
    scale::follow(&grid);
    grid.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), grid.fittingSize()));
    let info = tf(
        "Er zeigt auf Commit {} und wird mit einer Nachricht zum annotierten Tag. Er bleibt lokal, auf dem Remote entsteht er nicht.",
        &[short],
    );
    Alert::new(mtm, t("Neuer Tag"))
        .informative(&info)
        .button(t("Anlegen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&grid)
        .focus(&name)
        .sheet(window, move |response| {
            let typed = |field: &NSTextField| field.stringValue().to_string().trim().to_string();
            let (name, message) = (typed(&name), typed(&message));
            if first(response) && !name.is_empty() {
                then(name, Some(message).filter(|message| !message.is_empty()));
            }
        });
}

/// The completion of a sheet that runs `then` when its first button ended it.
fn agreed(then: impl FnOnce() + 'static) -> impl FnOnce(objc2_app_kit::NSModalResponse) + 'static {
    move |response| {
        if first(response) {
            then();
        }
    }
}

/// A scrolling box of monospaced text that can be selected and copied.
fn text_box(window: &NSWindow, text: &str) -> Retained<NSScrollView> {
    let font = NSFont::monospacedSystemFontOfSize_weight(
        ide_ui_common::style::SMALL,
        ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
    );
    let scroll = alert::text::field(window.mtm(), NSSize::new(460.0, 200.0), &font, text, None);
    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
    scroll
}
