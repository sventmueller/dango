//! The views of the debug panel and the inspector as the panel keeps them, what their controls show, and the cells of
//! their lists.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSButton, NSColor, NSControl, NSLayoutConstraintOrientation, NSOutlineView, NSPopUpButton, NSStackView,
    NSTextField, NSView,
};
use splat_i18n::t;

use super::model::Command;
use ide_ui_common::style::{BODY, small_system};
use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, label, ns};

/// The views of the panel.
pub(crate) struct Ui {
    pub(crate) page: Retained<NSView>,
    /// The controls for the panel's title row.
    pub(crate) header: Retained<NSStackView>,
    /// The controls in the order of `Command::CONTROLS`.
    pub(crate) controls: Vec<Retained<NSButton>>,
    pub(crate) configurations: Retained<NSPopUpButton>,
    pub(crate) start: Retained<NSButton>,
    pub(crate) outline: Retained<NSOutlineView>,
    /// Why nothing starts in a folder the user does not trust, with the way to trust it.
    pub(crate) untrusted: Retained<NSStackView>,
    pub(crate) inspector: InspectorUi,
}

/// The views of the inspector.
pub(crate) struct InspectorUi {
    pub(crate) page: Retained<NSView>,
    pub(crate) outline: Retained<NSOutlineView>,
    /// The field for a new watch expression, which the self-test types into.
    #[cfg(feature = "selftest")]
    pub(crate) watch: Retained<NSTextField>,
}

/// The symbol and the name of a control.
pub(crate) fn control_look(command: Command) -> (&'static str, &'static str) {
    match command {
        Command::Continue => ("play.fill", t("Fortsetzen")),
        Command::StepOver => ("arrow.uturn.right", t("Überspringen")),
        Command::StepInto => ("arrow.down.to.line", t("Hineinspringen")),
        Command::StepOut => ("arrow.up.to.line", t("Heraus")),
        Command::Restart => ("arrow.clockwise", t("Neu starten")),
        Command::Stop => ("stop.fill", t("Stopp")),
        Command::ToggleBreakpoints => ("arrowshape.right", t("Haltepunkte ausschalten")),
        Command::ClearBreakpoints => ("trash", t("Alle Haltepunkte entfernen")),
    }
}

/// The keymap's command of a control, whose shortcut its tooltip names.
pub(crate) fn shortcut_of(command: Command) -> Option<&'static str> {
    match command {
        Command::Continue => Some("debug.continue"),
        Command::StepOver => Some("debug.stepOver"),
        Command::StepInto => Some("debug.stepInto"),
        Command::StepOut => Some("debug.stepOut"),
        Command::Stop => Some("debug.stop"),
        Command::Restart | Command::ToggleBreakpoints | Command::ClearBreakpoints => None,
    }
}

/// A shortcut of the keymap, such as `ctrl+cmd+y`, as macOS writes it: ⌃⌘Y.
pub(crate) fn key_symbols(keys: &str) -> String {
    let Some((modifiers, key)) = ide_keymap::split(keys) else {
        return keys.to_string();
    };
    let mut text: String = ["ctrl", "alt", "shift", "cmd"]
        .into_iter()
        .filter(|m| modifiers.contains(m))
        .map(|m| match m {
            "ctrl" => "⌃",
            "alt" => "⌥",
            "shift" => "⇧",
            _ => "⌘",
        })
        .collect();
    text.push_str(&key.to_uppercase());
    text
}

/// The tooltip `tip` with its name `name` and the shortcut it named in parentheses at its end.
fn renamed_tip(tip: &str, name: &str) -> String {
    let keys = tip.rfind(" (").map_or("", |at| &tip[at..]);
    format!("{name}{keys}")
}

/// The command of a control that sent an action.
pub(crate) fn command_of(sender: Option<&AnyObject>) -> Option<Command> {
    let tag = sender?.downcast_ref::<NSControl>()?.tag();
    Command::CONTROLS.get(usize::try_from(tag).ok()?).copied()
}

impl Ui {
    /// Greys out the controls that cannot run now (E101) and names Stop "Trennen" for a program the session only
    /// attached to.
    pub(crate) fn enable_controls(&self, can: &dyn Fn(Command) -> bool, detaches: bool) {
        for (command, button) in Command::CONTROLS.into_iter().zip(&self.controls) {
            button.setEnabled(can(command));
            if command == Command::Stop {
                let (_, stop) = control_look(Command::Stop);
                let name = if detaches { t("Trennen") } else { stop };
                let tip = button.toolTip().map(|t| t.to_string()).unwrap_or_default();
                button.setToolTip(Some(&ns(&renamed_tip(&tip, name))));
                ide_ui_common::util::set_label(button, Some(name));
            }
        }
    }
}

/// A row of two texts after a symbol: a name and, dimmer, what it is or where.
pub(crate) fn row(
    mtm: MainThreadMarker,
    symbol: Option<(&str, &NSColor)>,
    title: &str,
    detail: &str,
) -> Retained<NSView> {
    // The parts sit directly in a table cell view, which hands the selection's background style on to them, so the
    // texts turn light on a selected row.
    let cell = objc2_app_kit::NSTableCellView::new(mtm);
    let mut leading = cell.leadingAnchor();
    let mut gap = 0.0;
    if let Some((name, tint)) = symbol {
        let icon = objc2_app_kit::NSImageView::new(mtm);
        icon.setImage(ide_ui_common::util::symbol(name, "").as_deref());
        icon.setContentTintColor(Some(tint));
        ui_size::follow_image_symbol(&icon, 11.0);
        ide_ui_common::util::hide_from_voiceover(&icon);
        cell.addSubview(&icon);
        icon.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            icon.leadingAnchor().constraintEqualToAnchor(&leading),
            icon.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
            icon.widthAnchor().constraintEqualToConstant(ui_size::scaled(16.0)),
        ]);
        // SAFETY: The cell holds its image view weakly; the view is its subview and lives as long.
        unsafe { cell.setImageView(Some(&icon)) };
        leading = icon.trailingAnchor();
        gap = ui_size::scaled(4.0);
    }
    let name = label(mtm, title);
    ui_size::set_system_font(&name, BODY);
    name.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    name.setContentCompressionResistancePriority_forOrientation(300.0, NSLayoutConstraintOrientation::Horizontal);
    name.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    cell.addSubview(&name);
    name.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        name.leadingAnchor().constraintEqualToAnchor_constant(&leading, gap),
        name.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        name.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
    ]);
    // SAFETY: The cell holds its text field weakly; the field is its subview and lives as long.
    unsafe { cell.setTextField(Some(&name)) };
    if !detail.is_empty() {
        let more = label(mtm, detail);
        ui_size::set_system_font(&more, BODY);
        more.setTextColor(Some(&NSColor::secondaryLabelColor()));
        more.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
        more.setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
        more.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
        cell.addSubview(&more);
        more.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            more.leadingAnchor()
                .constraintEqualToAnchor_constant(&name.trailingAnchor(), ui_size::scaled(5.0)),
            more.firstBaselineAnchor()
                .constraintEqualToAnchor(&name.firstBaselineAnchor()),
            more.trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
        ]);
    }
    cell.into_super()
}

/// The height of a session's row, its name above how it stands.
pub(crate) const SESSION_HEIGHT: f64 = 36.0;

/// A row with `title` above `detail`, after a symbol, for a session whose state may be a long sentence.
pub(crate) fn two_lines(
    mtm: MainThreadMarker,
    symbol: (&str, &NSColor),
    title: &str,
    detail: &str,
) -> Retained<NSView> {
    let cell = objc2_app_kit::NSTableCellView::new(mtm);
    let icon = objc2_app_kit::NSImageView::new(mtm);
    ui_size::follow_symbol_image(&icon, symbol.0, "");
    icon.setContentTintColor(Some(symbol.1));
    ide_ui_common::util::hide_from_voiceover(&icon);
    let name = label(mtm, title);
    ui_size::set_system_font(&name, BODY);
    name.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    let more = label(mtm, detail);
    more.setTextColor(Some(&NSColor::secondaryLabelColor()));
    ui_size::set_font(&more, &small_system());
    more.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    for view in [&*icon as &NSView, &name, &more] {
        cell.addSubview(view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    for field in [&name, &more] {
        field.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    }
    activate([
        icon.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        icon.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        icon.widthAnchor().constraintEqualToConstant(ui_size::scaled(16.0)),
        name.leadingAnchor()
            .constraintEqualToAnchor_constant(&icon.trailingAnchor(), ui_size::scaled(4.0)),
        name.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
        name.bottomAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        more.leadingAnchor().constraintEqualToAnchor(&name.leadingAnchor()),
        more.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
        more.topAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    // SAFETY: The cell holds its text field and image view weakly; both are its subviews and live as long.
    unsafe {
        cell.setTextField(Some(&name));
        cell.setImageView(Some(&icon));
    }
    cell.into_super()
}

/// The height of a row that says why a list is empty, in two lines.
pub(crate) const NOTE_HEIGHT: f64 = 40.0;

/// A row that says why a list is empty, wrapping onto a second line.
pub(crate) fn note(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let cell = objc2_app_kit::NSTableCellView::new(mtm);
    let field = NSTextField::wrappingLabelWithString(&ns(text), mtm);
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    ui_size::set_font(&field, &small_system());
    field.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    cell.addSubview(&field);
    field.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        field.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        field
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
        field.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    // SAFETY: The cell holds its text field weakly; the field is its subview and lives as long.
    unsafe { cell.setTextField(Some(&field)) };
    cell.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_reads_as_macos_writes_it() {
        assert_eq!(key_symbols("ctrl+cmd+y"), "⌃⌘Y");
        assert_eq!(key_symbols("shift+alt+f11"), "⌥⇧F11");
        assert_eq!(key_symbols("cmd++"), "⌘+");
        assert_eq!(key_symbols(""), "");
    }

    #[test]
    fn a_shortcut_puts_its_modifiers_in_the_order_macos_does_whatever_the_keymap_says() {
        assert_eq!(key_symbols("cmd+shift+ctrl+alt+k"), "⌃⌥⇧⌘K");
        assert_eq!(key_symbols("f5"), "F5");
        assert_eq!(key_symbols("shift+f5"), "⇧F5");
    }

    #[test]
    fn a_shortcut_the_keymap_cannot_read_stays_as_written() {
        assert_eq!(key_symbols("hyper+y"), "hyper+y");
        assert_eq!(key_symbols("cmd+"), "cmd+");
    }

    #[test]
    fn a_renamed_control_keeps_the_shortcut_its_tooltip_named() {
        assert_eq!(renamed_tip("Stopp (⇧F5)", "Trennen"), "Trennen (⇧F5)");
        assert_eq!(renamed_tip("Trennen (⇧F5)", "Stopp"), "Stopp (⇧F5)");
        assert_eq!(renamed_tip("Stopp", "Trennen"), "Trennen");
        assert_eq!(renamed_tip("", "Stopp"), "Stopp");
        assert_eq!(renamed_tip("A (b) (⌘.)", "C"), "C (⌘.)");
    }

    #[test]
    fn every_command_has_a_symbol_and_a_name_of_its_own_and_the_steps_a_shortcut() {
        let all = [
            Command::Continue,
            Command::StepOver,
            Command::StepInto,
            Command::StepOut,
            Command::Restart,
            Command::Stop,
            Command::ToggleBreakpoints,
            Command::ClearBreakpoints,
        ];
        let looks: Vec<(&str, &str)> = all.iter().map(|c| control_look(*c)).collect();
        for (n, look) in looks.iter().enumerate() {
            assert!(
                looks[n + 1..]
                    .iter()
                    .all(|other| other.0 != look.0 && other.1 != look.1),
                "{look:?}"
            );
        }
        let with_shortcut: Vec<Command> = all.into_iter().filter(|c| shortcut_of(*c).is_some()).collect();
        assert_eq!(
            with_shortcut,
            [
                Command::Continue,
                Command::StepOver,
                Command::StepInto,
                Command::StepOut,
                Command::Stop
            ]
        );
    }
}
