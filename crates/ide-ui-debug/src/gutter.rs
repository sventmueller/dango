//! Breakpoints in the editor's gutter: a click on a line number sets or clears one, the context menu changes it, and
//! each draws as a tag over its number, filled when it stops, outlined when it is switched off, as a diamond when it
//! logs (E101: never by colour alone). The paused line gets an arrow over its number.

use std::path::{Path, PathBuf};

use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::paint;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSAccessibility, NSBezierPath, NSColor, NSMenu, NSMenuItem, NSTextField};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use splat_i18n::{t, tf};

use super::model::breakpoints::{Edit, Look};
use super::panel::DebugPanel;
use ide_ui_common::util::{item, ns, separator, set_target};
use ide_ui_common::workspace_host::Workspace;

/// What a menu item of a breakpoint changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    Switch,
    Condition,
    HitCondition,
    LogMessage,
    Remove,
    Set,
}

impl What {
    const ALL: [What; 6] = [
        What::Switch,
        What::Condition,
        What::HitCondition,
        What::LogMessage,
        What::Remove,
        What::Set,
    ];

    fn name(self) -> &'static str {
        match self {
            What::Switch => "switch",
            What::Condition => "condition",
            What::HitCondition => "hits",
            What::LogMessage => "log",
            What::Remove => "remove",
            What::Set => "set",
        }
    }
}

/// Separates the parts of a menu item's represented object.
const SEPARATOR: char = '\u{1f}';

/// The menu item `title` acting on the breakpoint at `line` of `path` with `what`.
fn entry(panel: &DebugPanel, title: &str, what: What, path: &Path, line: usize, enabled: bool) -> Retained<NSMenuItem> {
    let action = if what == What::Remove {
        sel!(ideDebugRemoveBreakpoint:)
    } else {
        sel!(ideDebugEditBreakpoint:)
    };
    let entry = item(panel.mtm(), title, Some(action), "");
    let target: Retained<AnyObject> = ns(&target_text(what, path, line)).into();
    // SAFETY: The represented object is a string, which the item keeps.
    unsafe { entry.setRepresentedObject(Some(&target)) };
    set_target(&entry, panel);
    entry.setEnabled(enabled);
    entry
}

/// What a breakpoint's menu item acts on.
pub(crate) fn menu_target(sender: Option<&AnyObject>) -> Option<(What, PathBuf, usize)> {
    let item = sender?.downcast_ref::<NSMenuItem>()?;
    let text = item.representedObject()?.downcast::<NSString>().ok()?.to_string();
    parse_target(&text)
}

/// What a menu item carries of what it does to the breakpoint at `line` of `path`.
fn target_text(what: What, path: &Path, line: usize) -> String {
    format!("{}{SEPARATOR}{line}{SEPARATOR}{}", what.name(), path.display())
}

/// What `text`, made by `target_text`, says a menu item acts on.
fn parse_target(text: &str) -> Option<(What, PathBuf, usize)> {
    let mut parts = text.splitn(3, SEPARATOR);
    let what = parts.next()?;
    let what = What::ALL.into_iter().find(|w| w.name() == what)?;
    let line = parts.next()?.parse().ok()?;
    Some((what, PathBuf::from(parts.next()?), line))
}

/// Whether the breakpoint menu offers conditions, hit counts and log messages: all of them without a running
/// session, else what its adapter takes.
fn offers(model: &super::model::Model) -> (bool, bool, bool) {
    let caps = model.current().filter(|s| !s.is_over()).map(|s| s.caps.clone());
    let can = |flag: fn(&super::model::session::Caps) -> bool| caps.as_ref().is_none_or(flag);
    (can(|c| c.conditions), can(|c| c.hit_conditions), can(|c| c.log_points))
}

/// The menu items for the breakpoint at `line` of `path`, or for setting one there; greyed out what the running
/// session's adapter cannot do.
pub(crate) fn breakpoint_items(panel: &DebugPanel, path: &Path, line: usize) -> Vec<Retained<NSMenuItem>> {
    let model = panel.read();
    let (conditions, hits, logs) = offers(&model);
    let Some(breakpoint) = model.breakpoints.at(path, line).cloned() else {
        drop(model);
        return vec![
            entry(panel, t("Haltepunkt setzen"), What::Set, path, line, true),
            entry(panel, t("Bedingung …"), What::Condition, path, line, conditions),
            entry(panel, t("Logmeldung …"), What::LogMessage, path, line, logs),
        ];
    };
    drop(model);
    let switch = if breakpoint.enabled {
        t("Haltepunkt ausschalten")
    } else {
        t("Haltepunkt einschalten")
    };
    vec![
        entry(panel, switch, What::Switch, path, line, true),
        separator(panel.mtm()),
        entry(panel, t("Bedingung …"), What::Condition, path, line, conditions),
        entry(panel, t("Trefferzahl …"), What::HitCondition, path, line, hits),
        entry(panel, t("Logmeldung …"), What::LogMessage, path, line, logs),
        separator(panel.mtm()),
        entry(panel, t("Haltepunkt entfernen"), What::Remove, path, line, true),
    ]
}

/// Carries out a breakpoint's menu item: switches it, sets it, or asks for its condition, hit count or log message.
pub(crate) fn edit(panel: &DebugPanel, what: What, path: &Path, line: usize) {
    let existing = panel.read().breakpoints.at(path, line).cloned();
    let (title, info, current) = match what {
        What::Switch => {
            let on = existing.is_none_or(|b| !b.enabled);
            panel.change_breakpoint(path, line, Edit::Enable(on));
            return;
        }
        What::Set | What::Remove => {
            if existing.is_none() || what == What::Remove {
                panel.toggle_breakpoint(path, line);
            }
            return;
        }
        What::Condition => (
            t("Bedingung"),
            t("Das Programm hält nur an, wenn der Ausdruck wahr ist. Leer hält es immer an."),
            existing.as_ref().and_then(|b| b.condition.clone()),
        ),
        What::HitCondition => (
            t("Trefferzahl"),
            t("Das Programm hält erst an, wenn der Haltepunkt so oft erreicht wurde, zum Beispiel 5 oder >= 5."),
            existing.as_ref().and_then(|b| b.hit_condition.clone()),
        ),
        What::LogMessage => (
            t("Logmeldung"),
            t(
                "Ein Logpunkt hält nicht an, sondern schreibt die Meldung in die Debug-Konsole; {Ausdruck} setzt einen Wert ein.",
            ),
            existing.as_ref().and_then(|b| b.log_message.clone()),
        ),
    };
    let Some(window) = panel.controller().and_then(|c| c.window()) else {
        return;
    };
    let (path, id) = (path.to_path_buf(), panel.id());
    ask(&window, title, info, current.as_deref().unwrap_or(""), move |text| {
        super::host::with_panel(id, |panel| {
            if panel.read().breakpoints.at(&path, line).is_none() {
                panel.toggle_breakpoint(&path, line);
            }
            let edit = match what {
                What::Condition => Edit::Condition(Some(text)),
                What::HitCondition => Edit::HitCondition(Some(text)),
                _ => Edit::LogMessage(Some(text)),
            };
            panel.change_breakpoint(&path, line, edit);
        });
    });
}

/// Asks in a sheet for a line of text, prefilled with `current`; `then` gets it, also empty, unless the user cancels.
pub(crate) fn ask(
    window: &objc2_app_kit::NSWindow,
    title: &str,
    info: &str,
    current: &str,
    then: impl FnOnce(String) + 'static,
) {
    let mtm = window.mtm();
    let field = NSTextField::textFieldWithString(&ns(current), mtm);
    ide_ui_common::scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(
            ide_ui_common::ui_size::scaled(300.0),
            ide_ui_common::ui_size::scaled(24.0),
        ),
    ));
    field.setAccessibilityLabel(Some(&ns(title)));
    Alert::new(mtm, title)
        .informative(info)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field)
        .sheet(window, move |response| {
            if first(response) {
                then(field.stringValue().to_string());
            }
        });
}

/// A click on the line numbers at `line` of `path` in `window`: sets or clears a breakpoint there; whether the window
/// has a debugger to keep it.
pub fn click(state: &super::State, window: Workspace, path: &Path, line: usize) -> bool {
    let Some(panel) = state.panels.of(window) else {
        return false;
    };
    panel.toggle_breakpoint(path, line);
    true
}

/// The context menu of the line numbers at `line` of `path` in `window`.
pub fn menu(state: &super::State, window: Workspace, path: &Path, line: usize) -> Option<Retained<NSMenu>> {
    let panel = state.panels.of(window)?;
    let menu = NSMenu::new(panel.mtm());
    menu.setAutoenablesItems(false);
    for entry in breakpoint_items(&panel, path, line) {
        menu.addItem(&entry);
    }
    Some(menu)
}

/// How the line `line` of `path` in `window` is marked in the gutter: its breakpoint, and whether the program is
/// paused there.
pub fn mark(state: &super::State, window: Workspace, path: &Path, line: usize) -> (Option<Look>, bool) {
    let Some(panel) = state.panels.of(window) else {
        return (None, false);
    };
    let model = panel.read();
    let paused = model
        .paused_at()
        .is_some_and(|frame| frame.line == line && frame.path.as_deref() == Some(path));
    (model.breakpoints.look(path, line), paused)
}

/// How the lines of `path` in `window` are marked in the gutter: their breakpoints by line, and the line the program
/// is paused at.
pub fn marks(
    state: &super::State,
    window: Workspace,
    path: &Path,
) -> (std::collections::HashMap<usize, Look>, Option<usize>) {
    let Some(panel) = state.panels.of(window) else {
        return Default::default();
    };
    let model = panel.read();
    let paused = model
        .paused_at()
        .filter(|frame| frame.path.as_deref() == Some(path))
        .map(|frame| frame.line);
    (model.breakpoints.looks(path), paused)
}

/// Draws a line's breakpoint as a tag across `rect`, the gutter up to the change strip; whether the number should be
/// drawn light on it.
pub fn draw(look: Option<Look>, rect: NSRect) -> bool {
    let Some(look) = look else { return false };
    let accent = paint::blue();
    let tag = NSRect::new(
        NSPoint::new(rect.origin.x, rect.origin.y + 1.0),
        NSSize::new(rect.size.width, (rect.size.height - 2.0).max(4.0)),
    );
    match look {
        Look::Log => {
            // A log point is a diamond at the column's leading edge, the number stays as it is.
            let side = tag.size.height.min(10.0);
            let middle = NSPoint::new(tag.origin.x + side / 2.0, tag.origin.y + tag.size.height / 2.0);
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(NSPoint::new(middle.x, middle.y - side / 2.0));
            path.lineToPoint(NSPoint::new(middle.x + side / 2.0, middle.y));
            path.lineToPoint(NSPoint::new(middle.x, middle.y + side / 2.0));
            path.lineToPoint(NSPoint::new(middle.x - side / 2.0, middle.y));
            path.closePath();
            accent.setFill();
            path.fill();
            false
        }
        Look::Disabled => {
            let path = tag_path(NSRect::new(
                NSPoint::new(tag.origin.x + 0.6, tag.origin.y + 0.6),
                NSSize::new(tag.size.width - 1.2, tag.size.height - 1.2),
            ));
            accent.setStroke();
            path.setLineWidth(1.2);
            path.stroke();
            false
        }
        Look::Unverified => {
            // Grey with a bar across, so it differs from a set breakpoint by shape as well (E101).
            paint::gray().setFill();
            tag_path(tag).fill();
            let bar = NSRect::new(
                NSPoint::new(tag.origin.x + 3.0, tag.origin.y + tag.size.height / 2.0 - 0.75),
                NSSize::new((tag.size.width - 9.0).max(3.0), 1.5),
            );
            NSColor::whiteColor().setFill();
            NSBezierPath::fillRect(bar);
            false
        }
        Look::Enabled | Look::Conditional => {
            accent.setFill();
            tag_path(tag).fill();
            if look == Look::Conditional {
                let dot = NSRect::new(
                    NSPoint::new(tag.origin.x + 3.0, tag.origin.y + tag.size.height / 2.0 - 1.5),
                    NSSize::new(3.0, 3.0),
                );
                NSColor::whiteColor().setFill();
                NSBezierPath::bezierPathWithOvalInRect(dot).fill();
            }
            true
        }
    }
}

/// Draws the paused line's green arrow across `rect`, over a breakpoint's tag; the number is then drawn light on it.
pub fn draw_paused_arrow(rect: NSRect) {
    let arrow = NSRect::new(
        NSPoint::new(rect.origin.x, rect.origin.y + 1.0),
        NSSize::new(rect.size.width, (rect.size.height - 2.0).max(4.0)),
    );
    paint::green().setFill();
    tag_path(arrow).fill();
}

/// A tag pointing right, as Xcode draws a breakpoint and the paused line.
fn tag_path(rect: NSRect) -> Retained<NSBezierPath> {
    let point = (rect.size.height / 2.0).min(6.0);
    let (left, top, bottom) = (rect.origin.x, rect.origin.y, rect.origin.y + rect.size.height);
    let right = rect.origin.x + rect.size.width;
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(NSPoint::new(left + 2.0, top));
    path.lineToPoint(NSPoint::new(right - point, top));
    path.lineToPoint(NSPoint::new(right, top + rect.size.height / 2.0));
    path.lineToPoint(NSPoint::new(right - point, bottom));
    path.lineToPoint(NSPoint::new(left + 2.0, bottom));
    path.curveToPoint_controlPoint1_controlPoint2(
        NSPoint::new(left, bottom - 2.0),
        NSPoint::new(left + 1.0, bottom),
        NSPoint::new(left, bottom - 1.0),
    );
    path.lineToPoint(NSPoint::new(left, top + 2.0));
    path.curveToPoint_controlPoint1_controlPoint2(
        NSPoint::new(left + 2.0, top),
        NSPoint::new(left, top + 1.0),
        NSPoint::new(left + 1.0, top),
    );
    path.closePath();
    path
}

/// How a breakpoint looks, said for VoiceOver.
fn look_words(look: Look) -> &'static str {
    match look {
        Look::Enabled => t("Haltepunkt"),
        Look::Disabled => t("Haltepunkt, ausgeschaltet"),
        Look::Log => t("Logpunkt"),
        Look::Conditional => t("Haltepunkt mit Bedingung"),
        Look::Unverified => t("Haltepunkt, nicht gesetzt"),
    }
}

/// What VoiceOver hears for the line `line`'s marks in the gutter, said with its number.
pub fn words(look: Option<Look>, paused: bool, line: usize) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(look) = look {
        parts.push(look_words(look));
    }
    if paused {
        parts.push(t("Programm hier angehalten"));
    }
    (!parts.is_empty()).then(|| tf("{}, Zeile {}", &[&parts.join(", "), &(line + 1).to_string()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_breakpoint_says_how_it_looks() {
        let looks = [
            Look::Enabled,
            Look::Disabled,
            Look::Log,
            Look::Conditional,
            Look::Unverified,
        ]
        .map(look_words);
        assert_eq!(
            looks,
            [
                "Haltepunkt",
                "Haltepunkt, ausgeschaltet",
                "Logpunkt",
                "Haltepunkt mit Bedingung",
                "Haltepunkt, nicht gesetzt"
            ]
        );
    }

    #[test]
    fn voiceover_hears_a_lines_marks_with_its_number() {
        assert_eq!(words(None, false, 4), None);
        assert_eq!(words(Some(Look::Log), false, 4).as_deref(), Some("Logpunkt, Zeile 5"));
        assert_eq!(
            words(Some(Look::Enabled), true, 0).as_deref(),
            Some("Haltepunkt, Programm hier angehalten, Zeile 1")
        );
        assert_eq!(
            words(None, true, 9).as_deref(),
            Some("Programm hier angehalten, Zeile 10")
        );
    }

    #[test]
    fn a_menu_item_reads_back_what_it_does_where() {
        for what in What::ALL {
            let text = target_text(what, Path::new("/p/src/main.rs"), 41);
            assert_eq!(parse_target(&text), Some((what, PathBuf::from("/p/src/main.rs"), 41)));
        }
    }

    #[test]
    fn a_path_with_the_separator_or_spaces_in_it_survives_the_menu_item() {
        let path = PathBuf::from(format!("/p/odd{SEPARATOR}name with space.rs"));
        let text = target_text(What::Condition, &path, 0);
        assert_eq!(parse_target(&text), Some((What::Condition, path, 0)));
    }

    #[test]
    fn a_menu_item_with_an_unknown_action_or_a_broken_line_acts_on_nothing() {
        let broken = [
            String::new(),
            format!("erase{SEPARATOR}3{SEPARATOR}/p/a.rs"),
            format!("switch{SEPARATOR}-1{SEPARATOR}/p/a.rs"),
            format!("switch{SEPARATOR}three{SEPARATOR}/p/a.rs"),
            format!("switch{SEPARATOR}3"),
            "switch".to_string(),
        ];
        for text in broken {
            assert_eq!(parse_target(&text), None, "{text:?}");
        }
    }

    #[test]
    fn without_a_running_session_the_menu_offers_everything() {
        let mut model = crate::model::Model::new(ide_dap::persisted::Debugging::default());
        assert_eq!(offers(&model), (true, true, true));
        let mut over = crate::model::session::Session::new(1, "app", crate::model::session::Origin::Launched);
        over.phase = crate::model::session::Phase::Ended {
            code: Some(0),
            problem: None,
        };
        model.sessions.push(over);
        assert_eq!(offers(&model), (true, true, true));
    }

    #[test]
    fn a_running_session_offers_only_what_its_adapter_takes() {
        let mut model = crate::model::Model::new(ide_dap::persisted::Debugging::default());
        let mut running = crate::model::session::Session::new(1, "app", crate::model::session::Origin::Launched);
        running.phase = crate::model::session::Phase::Running;
        running.caps.hit_conditions = true;
        model.sessions.push(running);
        assert_eq!(offers(&model), (false, true, false));
        model.sessions[0].caps.conditions = true;
        model.sessions[0].caps.log_points = true;
        assert_eq!(offers(&model), (true, true, true));
    }

    #[test]
    fn each_menu_action_has_a_name_of_its_own() {
        let names: Vec<&str> = What::ALL.iter().map(|w| w.name()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), What::ALL.len(), "{names:?}");
    }
}
