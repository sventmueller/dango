//! The `settings-general` scenario: a damaged settings file is named on the General tab and left alone; each switch,
//! the font size's stepper and the search engine's menu on that tab store what they show at once, as do the switches
//! of the Terminal tab; the open window follows the interface size its stepper stores; the Agents tab lists the agents
//! again when they change while it is open, in a page as tall as the list; a change of the CI settings from elsewhere
//! reaches the open window; the own agent keeps and forgets its rules, endpoints and keys and starts on the service
//! that has a key; a new iPhone is asked about and, refused, listed on the Server page, where it can be let in.

use ide_core::settings::{Key, SearchEngine, Settings, keys};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{NSApplication, NSButton, NSControl, NSPopUpButton, NSStepper, NSSwitch, NSTextField, NSView};

use super::helpers::wait_until;
use super::{check, give_up};

mod iphones;

const NAME: &str = "settings-general";

const DAMAGED: &str = "{ \"reopenProjects\": tru";

fn settings_file() -> std::path::PathBuf {
    ide_core::paths::data_dir().join("settings.json")
}

pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let file = settings_file();
    let before = std::fs::read(&file).ok();
    let _ = std::fs::create_dir_all(ide_core::paths::data_dir());
    let _ = std::fs::write(&file, DAMAGED);
    // What the data folder's watcher reports a moment later, so the window opens on the damaged file.
    ide_core::settings::changed_outside(&[file.as_path()]);
    ide_ui_settings::show(crate::context::app().settings(), mtm);
    damaged(before);
    wait_until(|| general_view().is_some(), |_| general());
}

/// The General tab of a damaged settings file says so, and its switches leave the file as it is.
fn damaged(before: Option<Vec<u8>>) {
    let file = settings_file();
    let mut labels = Vec::new();
    if let Some(view) = general_view() {
        collect_labels(&view, &mut labels);
    }
    let warning = splat_i18n::tf(
        "{}: {}",
        &[
            &file.display().to_string(),
            splat_i18n::t("Die Datei ist beschädigt und bleibt unverändert, bis du sie reparierst."),
        ],
    );
    if let Some(button) = general_view().and_then(|view| control_for(&view, sel!(ideToggleReopen:))) {
        set_on(&button, !is_on(&button));
        act(&button);
    }
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    check(
        "a damaged settings file is named on the General tab, and a switch leaves it as it is",
        labels.contains(&warning) && kept == DAMAGED,
        format!("{labels:?}, file {kept:?}"),
    );
    match before {
        Some(bytes) => {
            let _ = std::fs::write(&file, bytes);
        }
        None => {
            let _ = std::fs::remove_file(&file);
        }
    }
    ide_core::settings::changed_outside(&[file.as_path()]);
}

fn general_view() -> Option<Retained<NSView>> {
    tab_view(0)
}

fn tab_view(index: isize) -> Option<Retained<NSView>> {
    let window = ide_ui_settings::selftest::window()?;
    let tabs = ide_ui_settings::selftest::tabs()?;
    let mtm = window.mtm();
    tabs.tabViewItems()
        .iter()
        .nth(usize::try_from(index).ok()?)?
        .viewController(mtm)
        .map(|page| page.view())
}

fn controls(view: &NSView, found: &mut Vec<Retained<NSControl>>) {
    if let Some(control) = view.downcast_ref::<NSControl>() {
        found.push(control.retain());
    }
    for child in view.subviews().iter() {
        controls(&child, found);
    }
}

fn control_for(view: &NSView, action: Sel) -> Option<Retained<NSControl>> {
    let mut found = Vec::new();
    controls(view, &mut found);
    found.into_iter().find(|control| control.action() == Some(action))
}

/// Whether `control`, a switch or a checkbox, is on.
fn is_on(control: &NSControl) -> bool {
    match control.downcast_ref::<NSSwitch>() {
        Some(switch) => switch.state() != 0,
        None => control
            .downcast_ref::<NSButton>()
            .is_some_and(|button| button.state() != 0),
    }
}

/// Turns `control`, a switch or a checkbox, on or off as a click would.
fn set_on(control: &NSControl, on: bool) {
    if let Some(switch) = control.downcast_ref::<NSSwitch>() {
        switch.setState(isize::from(on));
    } else if let Some(button) = control.downcast_ref::<NSButton>() {
        button.setState(isize::from(on));
    }
}

/// Sends `control`'s action as a click on it does.
fn act(control: &NSControl) {
    let app = NSApplication::sharedApplication(control.mtm());
    let target = control.target();
    if let Some(action) = control.action() {
        // SAFETY: The control's own action and target, with the control as the sender.
        unsafe { app.sendAction_to_from(action, target.as_deref(), Some(control)) };
    }
}

/// The switch of workspaces shows them on and hides their symbol when off, which is what it stores (E202).
fn workspaces_switch(view: &NSView) {
    let hidden = || {
        ide_core::settings::Settings::load_user()
            .get(&keys::HIDDEN_PANELS)
            .iter()
            .any(|id| id == crate::window::Panel::Workspaces.id())
    };
    let Some(control) = control_for(view, sel!(ideToggleWorkspaces:)) else {
        return check("the General tab has the switch of workspaces", false, "");
    };
    let shown_on = is_on(&control);
    let mut steps = Vec::new();
    for on in [false, true] {
        set_on(&control, on);
        act(&control);
        steps.push(hidden() != on);
    }
    check(
        "the switch of workspaces shows them on, and stores off and on as their symbol hidden and shown",
        shown_on && steps.iter().all(|ok| *ok),
        format!("{steps:?}"),
    );
}

fn general() {
    let Some(view) = general_view() else {
        return give_up(NAME, "the settings window has its General tab");
    };
    let switches: [(Sel, Key<bool>, &str); 6] = [
        (sel!(ideToggleReopen:), keys::REOPEN_PROJECTS, "reopen"),
        (sel!(ideTogglePreviewTabs:), keys::PREVIEW_TABS, "preview tabs"),
        (
            sel!(ideToggleMarkdownPreview:),
            keys::MARKDOWN_PREVIEW,
            "Markdown preview",
        ),
        (
            sel!(ideToggleShowIgnoredFiles:),
            keys::SHOW_IGNORED_FILES,
            "ignored files",
        ),
        (sel!(ideToggleFormatOnSave:), keys::FORMAT_ON_SAVE, "format on save"),
        (sel!(ideToggleVerboseLog:), keys::VERBOSE_LOG, "verbose log"),
    ];
    let wrong = stored_as_shown(&view, switches);
    check(
        "each switch of the General tab stores what it shows, on and off",
        wrong.is_empty(),
        wrong.join("; "),
    );
    workspaces_switch(&view);
    let wrong = tab_view(ide_ui_settings::selftest::TERMINAL_TAB).map_or_else(
        || vec!["no Terminal tab".to_string()],
        |terminal| stored_as_shown(&terminal, ide_ui_settings::selftest::terminal_switches()),
    );
    check(
        "each switch of the Terminal tab, ⌥ as Meta among them, stores what it shows, on and off",
        wrong.is_empty(),
        wrong.join("; "),
    );
    font_and_engine(&view);
    larger_text(|| {
        wait_until(
            || ide_ui_settings::selftest::window().is_some_and(|w| w.isVisible()),
            |_| agents(),
        )
    });
}

/// The interface size the stepper stores in [`font_and_engine`].
const INTERFACE: f64 = 16.0;

/// What the step measures of the settings window: the largest text of the General page, the height of the sidebar's
/// rows and the width of the page.
fn measured() -> Option<(f64, f64, f64)> {
    let view = general_view()?;
    let mut fields = Vec::new();
    controls(&view, &mut fields);
    let text = fields
        .iter()
        .filter(|control| control.downcast_ref::<NSTextField>().is_some())
        .filter_map(|control| control.font())
        .map(|font| font.pointSize())
        .fold(0.0, f64::max);
    let row = ide_ui_settings::selftest::sidebar()?.rowHeight();
    let page = view
        .downcast::<objc2_app_kit::NSScrollView>()
        .ok()?
        .documentView()?
        .subviews()
        .firstObject()?;
    Some((text, row, page.frame().size.width))
}

/// The open settings window follows the interface size the stepper stored: its text, its sidebar's rows and its
/// pages' width grow in proportion, and the pages still fit the window.
fn larger_text(then: impl FnOnce() + 'static) {
    let factor = INTERFACE / ide_ui_common::ui_size::DEFAULT;
    let text = ide_ui_common::ui_size::DEFAULT * factor;
    wait_until(
        move || measured().is_some_and(|(shown, ..)| (shown - text).abs() < 0.5),
        move |_| {
            let seen = measured();
            let (fits, detail) = fits();
            check(
                "the settings window follows the interface size: its text, its sidebar's rows and its pages' width, \
                 and the page still fits",
                seen.is_some_and(|(shown, row, width)| {
                    (shown - text).abs() < 0.5 && (row - 28.0 * factor).abs() < 0.5 && width >= 560.0 * factor - 1.0
                }) && fits,
                format!("{seen:?}, {detail}"),
            );
            match ide_ui_settings::selftest::window() {
                Some(window) => super::helpers::wait_drawn(&window.clone(), move || {
                    super::snapshot(&window, "settings-large-text");
                    then();
                }),
                None => then(),
            }
        },
    );
}

/// Flips each of `switches` in `view` on and off; what one stored other than it shows.
fn stored_as_shown<'a>(view: &NSView, switches: impl IntoIterator<Item = (Sel, Key<bool>, &'a str)>) -> Vec<String> {
    let mut wrong = Vec::new();
    for (action, key, name) in switches {
        let Some(button) = control_for(view, action) else {
            wrong.push(format!("{name}: no switch"));
            continue;
        };
        for _ in 0..2 {
            set_on(&button, !is_on(&button));
            act(&button);
            let shown = is_on(&button);
            let stored = Settings::load_user().get(&key);
            if stored != shown {
                wrong.push(format!("{name}: shows {shown}, stored {stored}"));
            }
        }
    }
    wrong
}

fn font_and_engine(view: &NSView) {
    let stepper = control_for(view, sel!(ideFontSizeChanged:)).and_then(|c| c.downcast::<NSStepper>().ok());
    let size = stepper.as_ref().map_or(0.0, |stepper| {
        stepper.setDoubleValue(17.4);
        act(stepper);
        Settings::load_user().get(&keys::FONT_SIZE)
    });
    let mut labels = Vec::new();
    collect_labels(view, &mut labels);
    check(
        "the font size's stepper stores a whole size and its label shows it",
        (size - 17.0).abs() < f64::EPSILON && labels.iter().any(|l| *l == splat_i18n::tf("{} pt", &["17"])),
        format!("{size}, {labels:?}"),
    );
    let interface = control_for(view, sel!(ideInterfaceFontSizeChanged:)).and_then(|c| c.downcast::<NSStepper>().ok());
    let stored = interface.as_ref().map_or(0.0, |stepper| {
        stepper.setDoubleValue(15.6);
        act(stepper);
        Settings::load_user().get(&keys::INTERFACE_FONT_SIZE)
    });
    check(
        "the stepper of the interface size stores a whole size",
        (stored - 16.0).abs() < f64::EPSILON,
        format!("{stored}"),
    );
    let popup = control_for(view, sel!(ideSearchEngineChanged:)).and_then(|c| c.downcast::<NSPopUpButton>().ok());
    let chosen = popup.as_ref().map(|popup| {
        popup.selectItemAtIndex(1);
        act(popup);
        Settings::load_user().get(&keys::SEARCH_ENGINE)
    });
    check(
        "the search engine's menu stores the engine picked",
        chosen == Some(SearchEngine::ALL[1]),
        format!("{chosen:?}"),
    );
}

fn collect_labels(view: &NSView, out: &mut Vec<String>) {
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        out.push(field.stringValue().to_string());
    }
    for child in view.subviews().iter() {
        collect_labels(&child, out);
    }
}

/// Whether the page in front scrolls through all of its content: its scroll view's document is as tall as the page
/// asks and no wider than the scroll view.
fn fits() -> (bool, String) {
    let Some(window) = ide_ui_settings::selftest::window() else {
        return (false, "no window".into());
    };
    let scroll = ide_ui_settings::selftest::tabs()
        .and_then(|tabs| {
            let index = usize::try_from(tabs.selectedTabViewItemIndex()).ok()?;
            tabs.tabViewItems().iter().nth(index)?.viewController(window.mtm())
        })
        .and_then(|page| page.view().downcast::<objc2_app_kit::NSScrollView>().ok());
    let Some(scroll) = scroll else {
        return (false, "no page".into());
    };
    let Some(document) = scroll.documentView() else {
        return (false, "no document".into());
    };
    let want = document.subviews().firstObject().map(|page| page.fittingSize());
    let (have, room) = (document.frame().size, scroll.contentView().frame().size);
    let same = want.is_some_and(|want| (want.height - have.height).abs() < 1.0 && want.width <= room.width + 0.5);
    (same, format!("page {want:?}, document {have:?}, room {room:?}"))
}

fn agents() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::selftest::show_agents(mtm);
    ide_ui_settings::agents_changed(crate::context::app().settings());
    let listed = || fits().0 && !ide_ui_settings::selftest::agents_lines().is_empty();
    wait_until(listed, |_| {
        let (same, detail) = fits();
        check(
            "the agents changing while their tab is open list them again, on a page as tall as the list",
            same && !ide_ui_settings::selftest::agents_lines().is_empty(),
            detail,
        );
        let entry = "git.settings-general.example=gitlab";
        let mut settings = Settings::load_user();
        let mut hosts = settings.get(&crate::ci_panel::CI_HOSTS);
        hosts.push(entry.to_string());
        let stored = settings.set(&crate::ci_panel::CI_HOSTS, &hosts).is_ok();
        ide_ui_settings::ci_changed(crate::context::app().settings());
        let rows = ide_ui_settings::selftest::ci_tab()
            .map(|owner| ide_ui_settings::selftest::ci_selftest::rows(&owner, ide_ui_settings::selftest::CiList::Hosts))
            .unwrap_or_default();
        check(
            "a change of the CI settings from elsewhere shows in the open window's CI tab",
            stored
                && rows.0.iter().any(|row| row[0] == "git.settings-general.example")
                && usize::try_from(rows.1).is_ok_and(|shown| shown == rows.0.len()),
            format!("{rows:?}"),
        );
        own_agent();
        iphones::asks();
    });
}

/// The own agent's rules and endpoints as its settings tab and its threads keep and forget them.
fn own_agent() {
    use ide_agent::{Endpoint, ProviderKind, Rule};
    use ide_ui_agent::own_agent;

    let root = ide_core::paths::home().join("rules-of-settings");
    let fetch = Rule::Fetch { host: "docs.rs".into() };
    own_agent::add_rule(&root, Rule::Edits);
    own_agent::add_rule(&root, fetch.clone());
    own_agent::add_rule(&root, Rule::Edits);
    let kept = own_agent::rules(&root);
    let project = root.display().to_string();
    own_agent::remove_rule(&project, 0);
    let left = own_agent::rules(&root);
    own_agent::remove_rule(&project, 0);
    let stored = Settings::load_user().get(&own_agent::RULES);
    check(
        "the own agent keeps a project's rule once and forgets the project with its last rule",
        kept == [Rule::Edits, fetch.clone()] && left == [fetch] && !stored.contains_key(&project),
        format!("{kept:?} → {left:?} → {stored:?}"),
    );
    let id = own_agent::new_endpoint_id();
    let endpoint = Endpoint::new(&id, ProviderKind::OpenAiCompatible, "Local", "http://127.0.0.1:9");
    own_agent::save_endpoint(endpoint.clone());
    let keyed = own_agent::set_key(&endpoint, "sk-settings-general").is_ok() && own_agent::key(&endpoint).is_some();
    own_agent::remove_endpoint(&id);
    let account = ide_agent::keys::account(&endpoint);
    let key_left = own_agent::secrets().get(&account).ok().flatten();
    check(
        "removing an added endpoint forgets it and its key",
        keyed && own_agent::endpoint(&id).is_none() && key_left.is_none(),
        format!("keyed {keyed}, key left {}", key_left.is_some()),
    );
    let Some(service) = own_agent::endpoint(ProviderKind::Anthropic.id()) else {
        return check("the own agent offers Anthropic's service", false, "");
    };
    let before = own_agent::default_choice();
    let _ = own_agent::set_key(&service, "sk-ant-settings-general");
    let keyed = own_agent::default_choice();
    let _ = own_agent::set_key(&service, "   ");
    let blank = own_agent::default_choice();
    let wanted = ProviderKind::Anthropic
        .default_model()
        .map(|model| own_agent::ModelChoice {
            endpoint: service.id.clone(),
            model: model.to_string(),
        });
    check(
        "without a chosen model a thread starts on the default model of the service with a key; a blank key forgets it",
        before.is_none()
            && keyed == wanted
            && wanted.is_some()
            && blank.is_none()
            && own_agent::key(&service).is_none(),
        format!("{before:?} → {keyed:?} → {blank:?}"),
    );
}
