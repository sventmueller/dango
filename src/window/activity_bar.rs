//! The column of symbols at the left edge that picks the panel beside it; its context menu shows and hides each
//! symbol, for every window and the next start. The Problems symbol sits apart above the settings and shows only while
//! there are errors or warnings, or its panel shows.

use ide_core::settings::Settings;
use ide_ui_settings::keys;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSButton, NSFont, NSLayoutAttribute, NSMenu, NSStackView, NSTextField, NSView,
    NSWindowOrderingMode,
};
use splat_i18n::{t, tf};
use std::cell::Cell;

use super::{Panel, WindowController};
use crate::util::{activate, auto_layout, fixed_size, ns, set_target, tagged};
use ide_ui_common::build::{self, Follow};
use ide_ui_common::paint;
use ide_ui_common::ui_size;
#[cfg(feature = "selftest")]
mod selftest_probe;

const BUTTON_SIZE: f64 = 32.0;
/// How far the settings symbol keeps from the bar's bottom: its middle as high as in Tapa, whose 28 pt button keeps 6 pt.
const SETTINGS_INSET: f64 = 4.0;
/// How wide the line under the workspaces' symbol is, which sets it apart from the panels of one folder.
const RULE_WIDTH: f64 = 20.0;
/// The size of the number beside a symbol, the smallest that stays legible.
const COUNT_FONT_SIZE: f64 = 8.0;
/// Where the number starts, from the middle of the Git symbol, in the corner its merge leaves empty; three digits end
/// about 3.5 pt short of the workspaces list's selection beside the bar.
const COUNT_LEFT: f64 = -0.5;
/// Where the number ends, below the middle of the Git symbol: half its 18 pt height and a little more.
const COUNT_BOTTOM: f64 = 10.5;
/// The most changes the number spells out; more show in thousands, as `1k+`.
const COUNT_MOST: usize = 999;
/// The most thousands the number shows, so it stays as wide as three digits.
const THOUSANDS_MOST: usize = 9;
/// The panels whose symbol has a number beside it.
const COUNTING: [Panel; 2] = [Panel::Central, Panel::Git];

pub(crate) struct ActivityBar {
    view: Retained<NSView>,
    buttons: Vec<(Panel, Retained<NSButton>)>,
    /// The line under the workspaces' symbol, which goes with it.
    rule: Retained<NSBox>,
    /// The numbers beside symbols: what waits for the user, and the changes.
    counts: Vec<(Panel, Retained<NSTextField>)>,
    /// The errors and warnings of the window's folder, which the Problems symbol shows.
    problems: Cell<Levels>,
    selected: Cell<Option<Panel>>,
}

/// How many errors and warnings there are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Levels {
    pub(crate) errors: usize,
    pub(crate) warnings: usize,
}

impl ActivityBar {
    pub(crate) fn new(mtm: MainThreadMarker, target: &WindowController) -> ActivityBar {
        let stack = build::column(mtm, Follow(ide_ui_common::style::space::XS), &[]);
        stack.setAlignment(NSLayoutAttribute::CenterX);
        ui_size::follow_insets(&stack, build::insets(6.0, 0.0, 0.0, 0.0));
        let mut buttons = vec![];
        let mut problems = None;
        for panel in Panel::ALL {
            let button = ui_size::symbol_button(
                mtm,
                panel.symbol(),
                panel.title(),
                ide_ui_common::style::symbol::LARGE,
                Some(target),
                sel!(ideShowPanel:),
            );
            button.setTag(panel.tag());
            sized(&button);
            if panel == Panel::Problems {
                problems = Some(button.clone());
            } else {
                stack.addArrangedSubview(&button);
            }
            buttons.push((panel, button));
        }
        let rule = rule(mtm);
        if let Some(index) = Panel::ALL.iter().position(|panel| *panel == Panel::Workspaces) {
            stack.insertArrangedSubview_atIndex(&rule, (index + 1).try_into().unwrap_or(1));
        }
        let settings = ui_size::symbol_button(
            mtm,
            "gearshape",
            t("Einstellungen"),
            ide_ui_common::style::symbol::LARGE,
            None,
            sel!(ideShowSettings:),
        );
        sized(&settings);
        settings.setContentTintColor(Some(&paint::text_muted()));
        let menu = symbols_menu(mtm, target);
        for button in buttons.iter().map(|(_, button)| button).chain([&settings]) {
            // SAFETY: The button keeps the menu, whose items hold the window controller weakly.
            unsafe { button.setMenu(Some(&menu)) };
        }

        let view = NSView::new(mtm);
        view.setAccessibilityLabel(Some(&crate::util::ns(t("Seitenleisten-Auswahl"))));
        // SAFETY: The view keeps the menu, whose items hold the window controller weakly.
        unsafe { view.setMenu(Some(&menu)) };
        view.addSubview(&stack);
        view.addSubview(&settings);
        if let Some(problems) = &problems {
            place_above(&view, problems, &settings);
        }
        let counts = buttons.iter().filter(|(panel, _)| COUNTING.contains(panel));
        let counts = counts
            .map(|(panel, button)| (*panel, count_label(mtm, &view, &stack, button)))
            .collect();
        auto_layout(&[&stack, &settings]);
        activate([
            stack.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            stack.centerXAnchor().constraintEqualToAnchor(&view.centerXAnchor()),
            settings.centerXAnchor().constraintEqualToAnchor(&view.centerXAnchor()),
        ]);
        let above_bottom = settings
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), -SETTINGS_INSET);
        above_bottom.setActive(true);
        ui_size::keep(&*above_bottom, ui_size::Aspect::Length, |constraint| {
            constraint.setConstant(-ui_size::scaled(SETTINGS_INSET));
        });
        let bar = ActivityBar {
            view,
            buttons,
            rule,
            counts,
            problems: Cell::default(),
            selected: Cell::new(None),
        };
        bar.leave_out(&hidden());
        bar
    }

    /// Hides the symbols of `hidden` and shows the others.
    pub(crate) fn leave_out(&self, hidden: &[Panel]) {
        for (panel, button) in &self.buttons {
            button.setHidden(hidden.contains(panel));
        }
        self.rule.setHidden(hidden.contains(&Panel::Workspaces));
        self.show_counts();
        self.show_problems();
    }

    pub(crate) fn has_symbol(&self, panel: Panel) -> bool {
        (self.buttons.iter()).any(|(other, button)| *other == panel && !button.isHidden())
    }

    /// Shows `levels` on the Problems symbol, which leaves the bar without any unless its panel shows.
    pub(crate) fn set_problems(&self, levels: Levels) {
        if self.problems.replace(levels) == levels {
            return;
        }
        let mut words = Vec::new();
        match levels.errors {
            0 => {}
            1 => words.push(t("1 Fehler").to_string()),
            n => words.push(tf("{} Fehler", &[&n.to_string()])),
        }
        match levels.warnings {
            0 => {}
            1 => words.push(t("1 Warnung").to_string()),
            n => words.push(tf("{} Warnungen", &[&n.to_string()])),
        }
        let words = (!words.is_empty()).then(|| words.join(", "));
        self.set_status(Panel::Problems, words.as_deref());
        self.select(self.selected.get());
    }

    fn show_problems(&self) {
        let Some((_, button)) = self.buttons.iter().find(|(panel, _)| *panel == Panel::Problems) else {
            return;
        };
        let levels = self.problems.get();
        let any = levels.errors + levels.warnings > 0;
        button.setHidden(!any && self.selected.get() != Some(Panel::Problems));
    }

    fn show_counts(&self) {
        for (panel, count) in &self.counts {
            let symbol = self.buttons.iter().find(|(owner, _)| owner == panel);
            let is_hidden = symbol.is_none_or(|(_, button)| button.isHidden());
            count.setHidden(is_hidden || count.stringValue().length() == 0);
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.view
    }

    /// Marks `panel` as the one showing; `None` when the panel is closed.
    pub(crate) fn select(&self, panel: Option<Panel>) {
        self.selected.set(panel);
        let levels = self.problems.get();
        for (candidate, button) in &self.buttons {
            let selected = Some(*candidate) == panel;
            let color = if selected {
                paint::accent()
            } else if *candidate == Panel::Problems && levels.errors > 0 {
                paint::red()
            } else if *candidate == Panel::Problems && levels.warnings > 0 {
                paint::orange()
            } else {
                paint::text_muted()
            };
            if let Some((_, count)) = self.counts.iter().find(|(owner, _)| owner == candidate) {
                count.setTextColor(Some(&color));
            }
            button.setContentTintColor(Some(&color));
            button.setAccessibilitySelected(selected);
        }
        self.show_problems();
    }

    /// Names `words`, such as a failed CI run, with the label and tooltip of `panel`'s symbol; `None` names only the
    /// panel.
    pub(crate) fn set_status(&self, panel: Panel, words: Option<&str>) {
        let description = match words {
            Some(words) => tf("{}: {}", &[panel.title(), words]),
            None => panel.title().to_string(),
        };
        self.describe(panel, &description);
    }

    /// Shows `count` beside `panel`'s symbol where that has a number, and names it with the symbol's label and tooltip:
    /// what waits in the central workspace, else changes.
    pub(crate) fn set_count(&self, panel: Panel, count: usize) {
        let description = match count {
            0 => panel.title().to_string(),
            n if panel == Panel::Central => {
                format!("{}, {}", panel.title(), tf("{} warten auf dich", &[&n.to_string()]))
            }
            1 => tf("{}, 1 Änderung", &[panel.title()]),
            n => tf("{}, {} Änderungen", &[panel.title(), &n.to_string()]),
        };
        self.describe(panel, &description);
        if let Some((_, label)) = self.counts.iter().find(|(owner, _)| *owner == panel) {
            label.setStringValue(&ns(&count_text(count)));
            self.show_counts();
        }
    }

    /// Greys the symbols of the panels `offered` says no to, which then name `reason`, and gives the others back.
    pub(crate) fn offer_only(&self, offered: &dyn Fn(Panel) -> bool, reason: &str) {
        for (panel, button) in &self.buttons {
            let on = offered(*panel);
            if on == button.isEnabled() {
                continue;
            }
            button.setEnabled(on);
            let description = if on {
                panel.title().to_string()
            } else {
                tf("{}: {}", &[panel.title(), reason])
            };
            self.describe(*panel, &description);
        }
    }

    fn describe(&self, panel: Panel, description: &str) {
        if let Some((_, button)) = self.buttons.iter().find(|(p, _)| *p == panel) {
            crate::util::set_label(button, Some(description));
            button.setToolTip(Some(&ns(description)));
        }
    }
}

/// The panels whose symbol the user can hide and show, in the order of the bar; the Problems symbol comes and goes
/// by itself, and that of the central workspace with its switch in the settings.
pub(crate) fn choosable() -> impl Iterator<Item = Panel> {
    let is_chosen = |panel: &Panel| !matches!(panel, Panel::Problems | Panel::Central);
    Panel::ALL.into_iter().filter(is_chosen)
}

/// Whether the symbol of `panel` can go while those of `hidden` are gone: one panel's symbol stays. The workspaces'
/// symbol switches workspaces on and off and does not count among the panels'.
pub(crate) fn may_hide(panel: Panel, hidden: &[Panel]) -> bool {
    let panels = |panel: &Panel| *panel != Panel::Workspaces;
    panel == Panel::Workspaces || hidden.iter().copied().filter(panels).count() + 1 < choosable().filter(panels).count()
}

/// The panels whose symbol the user hid, in the order of the bar.
pub(crate) fn hidden() -> Vec<Panel> {
    let ids = Settings::load_user().get(&keys::HIDDEN_PANELS);
    choosable()
        .filter(|panel| ids.iter().any(|id| id == panel.id()))
        .collect()
}

pub(crate) fn store_hidden(hidden: &[Panel]) {
    let ids: Vec<String> = hidden.iter().map(|panel| panel.id().to_string()).collect();
    ide_ui_common::unsaved::kept(
        "saving the hidden sidebar symbols",
        Settings::load_user().set(&keys::HIDDEN_PANELS, &ids),
    );
}

/// One item per panel, ticked while its symbol shows; the window controller validates and answers them.
fn symbols_menu(mtm: MainThreadMarker, target: &WindowController) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    for panel in choosable() {
        let item = tagged(mtm, panel.title(), sel!(ideToggleActivitySymbol:), "", panel.tag());
        set_target(&item, target);
        menu.addItem(&item);
    }
    menu
}

fn rule(mtm: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(mtm);
    line.setBoxType(objc2_app_kit::NSBoxType::Separator);
    line.setTranslatesAutoresizingMaskIntoConstraints(false);
    let width = line.widthAnchor().constraintEqualToConstant(RULE_WIDTH);
    width.setActive(true);
    ui_size::follow_length(&width, RULE_WIDTH);
    line
}

/// The number as a symbol shows it: nothing without any, past [`COUNT_MOST`] the whole thousands
/// reached, at most [`THOUSANDS_MOST`], and a plus.
fn count_text(count: usize) -> String {
    match count {
        0 => String::new(),
        n if n > COUNT_MOST => format!("{}k+", (n / 1000).min(THOUSANDS_MOST)),
        n => n.to_string(),
    }
}

/// The number beside `button`, in `view` beneath `stack`, so a click on it outside the symbol's square selects nothing.
fn count_label(mtm: MainThreadMarker, view: &NSView, stack: &NSStackView, button: &NSButton) -> Retained<NSTextField> {
    let label = crate::util::label(mtm, "");
    label.setHidden(true);
    label.setAccessibilityElement(false);
    label.setTextColor(Some(&paint::text_muted()));
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(
        COUNT_FONT_SIZE,
        crate::util::constant!(objc2_app_kit::NSFontWeightSemibold),
    );
    ui_size::set_font(&label, &font);
    view.addSubview_positioned_relativeTo(&label, NSWindowOrderingMode::Below, Some(stack));
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    let left = label
        .leadingAnchor()
        .constraintEqualToAnchor_constant(&button.centerXAnchor(), COUNT_LEFT);
    let bottom = label
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&button.centerYAnchor(), COUNT_BOTTOM);
    for (constraint, base) in [(&left, COUNT_LEFT), (&bottom, COUNT_BOTTOM)] {
        constraint.setActive(true);
        ui_size::follow_length(constraint, base);
    }
    label
}

/// Puts `button` in `view` just above `settings`, apart from the column of the other symbols.
fn place_above(view: &NSView, button: &NSButton, settings: &NSButton) {
    view.addSubview(button);
    let space = ide_ui_common::style::space::XS;
    let above = settings
        .topAnchor()
        .constraintEqualToAnchor_constant(&button.bottomAnchor(), space);
    activate([
        button.centerXAnchor().constraintEqualToAnchor(&view.centerXAnchor()),
        above.clone(),
    ]);
    ui_size::follow_length(&above, space);
}

fn sized(button: &NSButton) {
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    for constraint in fixed_size(button, BUTTON_SIZE, BUTTON_SIZE) {
        ui_size::follow_length(&constraint, BUTTON_SIZE);
    }
}

#[cfg(test)]
mod tests {
    use super::{Panel, choosable, count_text, may_hide};

    #[test]
    fn the_number_beside_the_git_symbol_counts_thousands_past_999() {
        assert_eq!(count_text(0), "");
        assert_eq!(count_text(7), "7");
        assert_eq!(count_text(999), "999");
        assert_eq!(count_text(1000), "1k+");
        assert_eq!(count_text(2999), "2k+");
        assert_eq!(count_text(9_999), "9k+");
        assert_eq!(count_text(123_456), "9k+");
    }

    #[test]
    fn one_panels_symbol_stays_whether_or_not_the_workspaces_show() {
        let mut hidden: Vec<Panel> = choosable().filter(|panel| *panel != Panel::Workspaces).collect();
        let last = hidden.pop().unwrap();
        assert!(!may_hide(last, &hidden));
        assert!(may_hide(Panel::Workspaces, &hidden));
        hidden.push(Panel::Workspaces);
        assert!(!may_hide(last, &hidden));
        hidden.remove(0);
        assert!(may_hide(last, &hidden));
    }
}
