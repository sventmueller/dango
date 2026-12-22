//! The views of the CI panel: the buttons in the panel's title row, the tabs for runs, merge requests and issues,
//! problems, the list and the empty states.

use std::cell::Cell;

use ide_ui_common::style::{BODY, EXPLANATION_WIDTH, small_system, space};
use ide_ui_common::ui_size::{self, Aspect};
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControlSize, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation,
    NSMenu, NSScrollView, NSSegmentStyle, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView,
    NSStackViewDistribution, NSStackViewGravity, NSTextAlignment, NSTextField, NSUserInterfaceLayoutOrientation,
    NSView,
};
use splat_i18n::{t, tf};

use super::model;
use super::model::{Phase, Tab};
use super::panel::CiPanel;
use ide_ui_common::util::{
    activate, borderless_button, context_menu, item, ns, pin_edges, pin_sides, set_action, set_double_action,
    set_target,
};
#[cfg(feature = "selftest")]
mod selftest_probe;

/// How far the panel's content keeps from the sidebar's edges: as far as the panel's title.
const MARGIN: f64 = 8.0;
/// The room the symbol and the close button take beside a problem's text, at the default interface size.
const PROBLEM_ROOM: f64 = 40.0;
/// How far above the page's middle an empty state sits, at the default interface size.
const EMPTY_LIFT: f64 = 40.0;
pub(crate) struct Ui {
    pub(crate) page: Retained<NSView>,
    empty: Retained<NSView>,
    content: Retained<NSStackView>,
    /// The buttons for the panel's title row.
    pub(crate) header: Retained<NSStackView>,
    pub(crate) buttons: Buttons,
    pub(crate) tabs: Retained<NSSegmentedControl>,
    problem_row: Retained<NSStackView>,
    problem_label: Retained<NSTextField>,
    pub(crate) outline: Retained<objc2_app_kit::NSOutlineView>,
    no_runs: Retained<NSTextField>,
    /// Whether the empty state offers the browser login, and whether it can be pressed.
    browser: Cell<Option<bool>>,
}

/// The title row's buttons that depend on the tab and the runs.
pub(crate) struct Buttons {
    pub(crate) start: Retained<NSButton>,
    pub(crate) rerun: Retained<NSButton>,
    pub(crate) cancel: Retained<NSButton>,
    pub(crate) add: Retained<NSButton>,
}

impl Ui {
    pub(crate) fn new(mtm: MainThreadMarker, panel: &CiPanel) -> Ui {
        let page = NSView::new(mtm);
        let empty = NSView::new(mtm);
        let content = NSStackView::new(mtm);
        content.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        content.setAlignment(NSLayoutAttribute::Leading);
        content.setDistribution(NSStackViewDistribution::Fill);
        ui_size::follow_spacing(&content, space::S);
        for view in [&*empty, &content as &NSView] {
            page.addSubview(view);
            pin_edges(view, &page);
        }
        let (header, buttons) = header(mtm, panel);
        let tabs = tabs(mtm, panel);
        let (problem_row, problem_label) = problem_row(mtm, panel);
        follow_problem_width(&problem_label, &page);
        let (list, outline) = outline(mtm, panel);
        let no_runs = NSTextField::wrappingLabelWithString(&ns(t("Für diesen Commit gibt es keine Läufe.")), mtm);
        no_runs.setTextColor(Some(&NSColor::secondaryLabelColor()));
        ui_size::set_font(&no_runs, &small_system());
        for (view, inset) in [
            (&*tabs as &NSView, MARGIN),
            (&problem_row, MARGIN),
            (&no_runs, MARGIN),
            (&list, 0.0),
        ] {
            content.addArrangedSubview(view);
            pin_sides(view, &content, inset);
            view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Vertical);
        }
        list.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
        for hidden in [&*problem_row as &NSView, &no_runs, &content, &header] {
            hidden.setHidden(true);
        }
        Ui {
            page,
            empty,
            content,
            header,
            buttons,
            tabs,
            problem_row,
            problem_label,
            outline,
            no_runs,
            browser: Cell::new(None),
        }
    }

    /// Shows the runs when the service answered, else why not and what helps.
    pub(crate) fn show_phase(&self, panel: &CiPanel, phase: &Phase) {
        let mtm = panel.mtm();
        self.content.setHidden(*phase != Phase::Ready);
        self.header.setHidden(*phase != Phase::Ready);
        self.empty.setHidden(*phase == Phase::Ready);
        for subview in self.empty.subviews().iter() {
            subview.removeFromSuperview();
        }
        self.browser.set(None);
        let unknown;
        let failed;
        let (symbol_name, title, detail, button): (&str, &str, &str, Option<(&str, Sel)>) = match phase {
            Phase::Ready => return,
            Phase::Loading => ("checkmark.seal", t("CI"), t("Die Läufe werden gelesen …"), None),
            Phase::Untrusted => (
                "lock.shield",
                t("Ordner nicht vertraut"),
                t(
                    "CI fragt erst nach Läufen, wenn du diesem Ordner vertraust: sein Remote bestimmt, wohin die App sich verbindet.",
                ),
                Some((t("Ordner vertrauen …"), sel!(ideCiTrust:))),
            ),
            Phase::NoGit => (
                "exclamationmark.triangle",
                t("Git fehlt"),
                t("Ohne Git lässt sich der Remote nicht lesen."),
                None,
            ),
            Phase::NoRepository => (
                "checkmark.seal",
                t("Kein Git-Repository"),
                t("CI zeigt die Läufe des Remotes eines Repositorys."),
                None,
            ),
            Phase::NoCommit => (
                "checkmark.seal",
                t("Noch kein Commit"),
                t("Läufe gibt es erst für Commits."),
                None,
            ),
            Phase::NoRemote => (
                "checkmark.seal",
                t("Kein Remote"),
                t("Das Repository hat keinen Remote, dessen Läufe sich zeigen ließen."),
                None,
            ),
            Phase::Unknown(host) => {
                unknown = tf(
                    "Welcher Dienst auf {} läuft, ist nicht zu erkennen. Leg ihn in den Einstellungen unter „CI“ fest.",
                    &[host],
                );
                (
                    "questionmark.circle",
                    t("Unbekannter CI-Dienst"),
                    unknown.as_str(),
                    Some((t("CI-Einstellungen öffnen …"), sel!(ideCiOpenSettings:))),
                )
            }
            Phase::SignIn { forge, refused } => {
                return self.show_sign_in(panel, forge, *refused);
            }
            Phase::Failed(message) => {
                failed = message.clone();
                (
                    "exclamationmark.triangle",
                    t("CI meldet einen Fehler"),
                    failed.as_str(),
                    Some((t("Erneut versuchen"), sel!(ideCiRefresh:))),
                )
            }
        };
        let state = empty_state(mtm, panel, symbol_name, title, detail, button);
        self.place_empty(&state);
    }

    fn show_sign_in(&self, panel: &CiPanel, forge: &ide_ci::Forge, refused: bool) {
        let mtm = panel.mtm();
        let waiting = panel.read().login.as_ref().map(|login| login.code.clone());
        if let Some(code) = waiting {
            let detail = code.map_or_else(
                || t("Melde dich im Browser an; die App wartet, bis er zurückkehrt.").to_string(),
                |code| {
                    tf(
                        "Gib im Browser den Code {} ein; die App holt den Token danach von selbst.",
                        &[&code],
                    )
                },
            );
            let state = empty_state(
                mtm,
                panel,
                "globe",
                t("Warte auf den Browser"),
                &detail,
                Some((t("Abbrechen"), sel!(ideCiCancelLogin:))),
            );
            self.add_problem(mtm, &state, panel.read().problem.as_deref());
            return self.place_empty(&state);
        }
        let detail = if refused {
            tf("{} hat den Token abgelehnt. Melde dich neu an.", &[&forge.host])
        } else {
            tf(
                "Für die Läufe von {} braucht die App eine Anmeldung bei diesem Host.",
                &[&forge.to_string()],
            )
        };
        let available = super::login::availability(forge);
        let (first, second) = if available.is_ok() {
            (
                (t("Im Browser anmelden"), sel!(ideCiBrowserLogin:)),
                (t("Token eingeben …"), sel!(ideCiSignIn:)),
            )
        } else {
            (
                (t("Token eingeben …"), sel!(ideCiSignIn:)),
                (t("Im Browser anmelden"), sel!(ideCiBrowserLogin:)),
            )
        };
        let state = empty_state(
            mtm,
            panel,
            "person.badge.key",
            t("Anmeldung nötig"),
            &detail,
            Some(first),
        );
        if ide_ci::signs_in_by_browser(forge) {
            let other = borderless_button(mtm, second.0, Some(panel), second.1);
            ui_size::set_system_font(&other, BODY);
            other.setContentTintColor(Some(&NSColor::controlAccentColor()));
            other.setEnabled(available.is_ok() || second.1 != sel!(ideCiBrowserLogin:));
            state.addArrangedSubview(&other);
            if let Err(note) = available {
                state.addArrangedSubview(&small_note(mtm, note));
            }
        }
        self.browser.set(Some(available.is_ok()));
        self.add_problem(mtm, &state, panel.read().problem.as_deref());
        self.place_empty(&state);
    }

    /// Puts `problem` below an empty state, where the problem row of the list is hidden.
    fn add_problem(&self, mtm: MainThreadMarker, state: &NSStackView, problem: Option<&str>) {
        let Some(problem) = problem else { return };
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setAlignment(NSLayoutAttribute::Top);
        ui_size::follow_spacing(&row, space::XS);
        let icon = NSImageView::new(mtm);
        ui_size::follow_symbol_image(&icon, "exclamationmark.triangle.fill", t("Fehler"));
        icon.setContentTintColor(Some(&NSColor::systemOrangeColor()));
        let text = NSTextField::wrappingLabelWithString(&ns(problem), mtm);
        ui_size::set_font(&text, &small_system());
        text.setSelectable(true);
        text.setPreferredMaxLayoutWidth(EXPLANATION_WIDTH);
        row.addArrangedSubview(&icon);
        row.addArrangedSubview(&text);
        state.addArrangedSubview(&row);
    }

    fn place_empty(&self, state: &NSStackView) {
        self.empty.addSubview(state);
        state.setTranslatesAutoresizingMaskIntoConstraints(false);
        let lift = state
            .centerYAnchor()
            .constraintEqualToAnchor(&self.empty.centerYAnchor());
        ui_size::follow_length(&lift, -EMPTY_LIFT);
        activate([
            state
                .centerXAnchor()
                .constraintEqualToAnchor(&self.empty.centerXAnchor()),
            lift,
            state
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&self.empty.leadingAnchor(), 16.0),
            state
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&self.empty.trailingAnchor(), -16.0),
        ]);
    }

    /// Which buttons apply, once the service answered.
    pub(crate) fn show_ready(&self, panel: &CiPanel) {
        self.show_tab(panel);
    }

    /// The menu of the account button: the repository and the account, and signing in or out.
    pub(crate) fn account_menu(&self, panel: &CiPanel) -> Retained<NSMenu> {
        let mtm = panel.mtm();
        let state = panel.read();
        let keychain = state.source == Some(ide_ci::Source::Keychain);
        let account = match (&state.login, &state.account, &state.source) {
            (Some(_), _, _) => t("Warte auf die Anmeldung im Browser …").to_string(),
            (None, Some(name), Some(source)) => tf("Angemeldet als {} ({})", &[name, &model::source(source)]),
            (None, None, Some(source)) => tf("Mit Token aus {}", &[&model::source(source)]),
            _ => t("Ohne Anmeldung, nur öffentliche Daten").to_string(),
        };
        let browser = state
            .forge
            .as_ref()
            .is_some_and(|forge| super::login::availability(forge).is_ok());
        let action = match (&state.login, keychain) {
            (Some(_), _) => Some((t("Abbrechen"), sel!(ideCiCancelLogin:))),
            (None, true) => Some((t("Abmelden"), sel!(ideCiSignOut:))),
            (None, false) if state.source.is_some() => None,
            (None, false) if browser => Some((t("Anmelden …"), sel!(ideCiSignIn:))),
            (None, false) => Some((t("Token eingeben …"), sel!(ideCiSignIn:))),
        };
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let mut info = vec![account];
        if let Some(forge) = &state.forge {
            info.insert(0, forge.to_string());
        }
        for line in info {
            let entry = item(mtm, &line, None, "");
            entry.setEnabled(false);
            menu.addItem(&entry);
        }
        if let Some((title, action)) = action {
            menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, panel);
            menu.addItem(&entry);
        }
        menu
    }

    /// The tab's titles and the buttons that act on what it lists.
    fn show_tab(&self, panel: &CiPanel) {
        let state = panel.read();
        let pulls = panel.runs_workflows();
        let changes = if pulls { t("Pull Requests") } else { t("Merge Requests") };
        self.tabs.setLabel_forSegment(&ns(changes), 1);
        let index = Tab::ALL.iter().position(|t| *t == state.tab).unwrap_or(0);
        self.tabs.setSelectedSegment(isize::try_from(index).unwrap_or(0));
        let runs = state.tab == Tab::Runs;
        let ready = !state.busy && state.client.is_some();
        let failed = state.runs.iter().any(|r| r.run.state == ide_ci::State::Failed);
        let active = state.runs.iter().any(|r| r.run.state.is_active());
        let startable = state.head.branch.is_some() && (!pulls || !state.workflows.is_empty());
        let Buttons {
            start,
            rerun,
            cancel,
            add,
        } = &self.buttons;
        for button in [start, rerun, cancel] {
            button.setHidden(!runs);
        }
        add.setHidden(runs);
        rerun.setEnabled(failed && ready);
        cancel.setEnabled(active && ready);
        start.setEnabled(startable && ready);
        start.setToolTip(Some(&ns(match (pulls, startable) {
            (true, false) if state.head.branch.is_some() => {
                t("Kein Workflow dieses Stands lässt sich von Hand starten (workflow_dispatch).")
            }
            (_, false) => t("Ohne Branch lässt sich kein Lauf starten."),
            _ => t("Lauf starten …"),
        })));
        let (add_tip, add_ok) = match state.tab {
            Tab::Changes if pulls => (t("Neuer Pull Request im Browser"), state.head.branch.is_some()),
            Tab::Changes => (t("Neuer Merge Request im Browser"), state.head.branch.is_some()),
            _ => (t("Neues Issue im Browser"), true),
        };
        add.setToolTip(Some(&ns(add_tip)));
        add.setAccessibilityLabel(Some(&ns(add_tip)));
        add.setEnabled(add_ok && state.client.is_some());
    }

    /// Says why the list is empty, or hides the note when it is not.
    pub(crate) fn show_empty_list(&self, panel: &CiPanel) {
        let state = panel.read();
        let pulls = panel.runs_workflows();
        let note = match state.tab {
            Tab::Runs if state.runs.is_empty() => Some(t("Für diesen Commit gibt es keine Läufe.").to_string()),
            Tab::Runs => None,
            _ if state.items_problem.is_some() => state.items_problem.clone(),
            _ if !state.items.is_empty() => None,
            Tab::Changes if pulls => Some(t("Keine offenen Pull Requests.").to_string()),
            Tab::Changes => Some(t("Keine offenen Merge Requests.").to_string()),
            Tab::Issues => Some(t("Keine offenen Issues.").to_string()),
        };
        self.no_runs.setStringValue(&ns(note.as_deref().unwrap_or("")));
        self.no_runs.setHidden(note.is_none());
    }

    pub(crate) fn show_problem(&self, problem: Option<&str>) {
        let Some(problem) = problem else {
            self.problem_row.setHidden(true);
            return;
        };
        self.problem_label.setPreferredMaxLayoutWidth(problem_width(&self.page));
        self.problem_label.setStringValue(&ns(problem));
        self.problem_row.setHidden(false);
    }
}

/// A small centred note in tertiary colour.
fn small_note(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let note = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    ui_size::set_font(&note, &small_system());
    note.setTextColor(Some(&NSColor::tertiaryLabelColor()));
    note.setAlignment(NSTextAlignment::Center);
    note.setPreferredMaxLayoutWidth(EXPLANATION_WIDTH);
    note
}

fn header(mtm: MainThreadMarker, panel: &CiPanel) -> (Retained<NSStackView>, Buttons) {
    let button = |name: &str, description: &str, action: Sel| {
        ide_ui_common::panel::header_button(mtm, name, description, Some(panel), action)
    };
    let refresh = button("arrow.clockwise", t("Neu laden"), sel!(ideCiRefresh:));
    let start = button("play.circle", t("Lauf starten …"), sel!(ideCiStartRun:));
    let add = button("plus", t("Neues Issue im Browser"), sel!(ideCiNewItem:));
    let rerun = button(
        "arrow.counterclockwise.circle",
        t("Fehlgeschlagene Jobs neu starten"),
        sel!(ideCiRerun:),
    );
    let cancel = button("stop.circle", t("Lauf abbrechen …"), sel!(ideCiCancel:));
    let web = button("safari", t("Im Browser öffnen"), sel!(ideCiOpenWeb:));
    let account = button("person.crop.circle", t("Anmeldung"), sel!(ideCiAccount:));
    let row = ide_ui_common::panel::header_row(mtm);
    for view in [&*refresh as &NSView, &start, &rerun, &cancel, &add, &web, &account] {
        row.addArrangedSubview(view);
    }
    let buttons = Buttons {
        start,
        rerun,
        cancel,
        add,
    };
    (row, buttons)
}

/// Runs, merge requests or pull requests, and issues.
fn tabs(mtm: MainThreadMarker, panel: &CiPanel) -> Retained<NSSegmentedControl> {
    let control = NSSegmentedControl::new(mtm);
    control.setSegmentCount(3);
    for (index, title) in [t("Läufe"), t("Merge Requests"), t("Issues")].into_iter().enumerate() {
        control.setLabel_forSegment(&ns(title), isize::try_from(index).unwrap_or(0));
    }
    control.setSegmentStyle(NSSegmentStyle::Automatic);
    control.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
    control.setSegmentDistribution(objc2_app_kit::NSSegmentDistribution::FillEqually);
    ui_size::follow_control_size(&control, NSControlSize::Small);
    ui_size::set_font(&control, &small_system());
    control.setSelectedSegment(0);
    // Equal segments make the control three times its longest label wide, which would hold the sidebar wider.
    control.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    ide_ui_common::util::set_label(&control, Some(t("Was die Liste zeigt")));
    set_action(&control, panel, sel!(ideCiTab:));
    control
}

fn problem_row(mtm: MainThreadMarker, panel: &CiPanel) -> (Retained<NSStackView>, Retained<NSTextField>) {
    let icon = NSImageView::new(mtm);
    ui_size::follow_symbol_image(&icon, "exclamationmark.triangle.fill", t("Fehler"));
    icon.setContentTintColor(Some(&NSColor::systemOrangeColor()));
    let text = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    ui_size::set_font(&text, &small_system());
    text.setSelectable(true);
    text.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let dismiss = ui_size::symbol_button(
        mtm,
        "xmark",
        t("Meldung schließen"),
        10.0,
        Some(panel),
        sel!(ideCiDismissProblem:),
    );
    dismiss.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(NSLayoutAttribute::Top);
    ui_size::follow_spacing(&row, space::S);
    row.addView_inGravity(&icon, NSStackViewGravity::Leading);
    row.addView_inGravity(&text, NSStackViewGravity::Leading);
    row.addView_inGravity(&dismiss, NSStackViewGravity::Trailing);
    (row, text)
}

fn outline(mtm: MainThreadMarker, panel: &CiPanel) -> (Retained<NSScrollView>, Retained<objc2_app_kit::NSOutlineView>) {
    let view = super::rows::CiOutlineView::new(mtm, ide_ui_common::panel::LIST_FRAME);
    let scroll = ide_ui_common::panel::source_list_outline(mtm, &view, "ci", t("CI-Läufe"));
    // In place of the source list's own row height: the delegate gives each row its height.
    ui_size::follow_row_heights(&view);
    ide_ui_common::source::OutlineSource::attach(&view, panel, super::panel::ci_rows());
    set_double_action(&view, panel, sel!(ideCiDoubleClicked:));
    context_menu(mtm, &view, panel);
    (scroll, view.into_super())
}

/// `symbol_name`, `title`, `detail` and maybe a push button that sends its action to the panel, centred.
fn empty_state(
    mtm: MainThreadMarker,
    panel: &CiPanel,
    symbol_name: &str,
    title: &str,
    detail: &str,
    button: Option<(&str, Sel)>,
) -> Retained<NSStackView> {
    ide_ui_common::panel::empty_state(
        mtm,
        ide_ui_common::panel::EmptyState {
            symbol: symbol_name,
            title,
            detail,
            width: EXPLANATION_WIDTH,
            semibold: false,
            button: button.map(|(title, action)| ide_ui_common::panel::EmptyButton::Push {
                title,
                target: panel,
                action,
            }),
        },
    )
}

/// The width a problem's text wraps at in the list's problem row, inside the margins and beside its symbol and button.
fn problem_width(page: &NSView) -> f64 {
    (page.frame().size.width - 2.0 * MARGIN - ui_size::scaled(PROBLEM_ROOM)).max(120.0)
}

/// Keeps the width `label` wraps at, once it was given one, fitting `page` at the interface size.
fn follow_problem_width(label: &NSTextField, page: &NSView) {
    let page = Weak::from(page);
    ui_size::keep(label, Aspect::Layout, move |label| {
        if let Some(page) = page.load()
            && label.preferredMaxLayoutWidth() > 0.0
        {
            label.setPreferredMaxLayoutWidth(problem_width(&page));
        }
    });
}
