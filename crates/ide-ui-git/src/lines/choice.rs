//! The user's choice between one and two columns (E568): one for every diff, kept, and a switch for it that every diff
//! shows.

use ide_core::settings::{Key, Settings, Sharing};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSControlSize, NSSegmentSwitchTracking, NSSegmentedControl, NSView};
use splat_i18n::{t, tf};

use super::model::{Columns, NARROWEST};
use ide_ui_common::ui_size;
use ide_ui_common::unsaved::kept;
use ide_ui_common::util::{ns, post, set_action, set_label};

/// The notification that tells open diffs that the user chose the other layout.
pub(super) const CHANGED: &str = "IDEDiffColumnsChanged";

/// Whether diffs show the old and the new state side by side.
pub(crate) const TWO_COLUMNS: Key<bool> = Key::user("diffTwoColumns", Sharing::Shared, || false);

/// The layouts in the order of the switch's segments.
const SEGMENTS: [Columns; 2] = [Columns::One, Columns::Two];

/// The layout the user chose.
pub(super) fn chosen() -> Columns {
    if Settings::load_user().get(&TWO_COLUMNS) {
        Columns::Two
    } else {
        Columns::One
    }
}

/// Keeps `columns` as the layout of every diff and has the open ones show it.
fn choose(columns: Columns) {
    if columns == chosen() {
        return;
    }
    let written = Settings::load_user().set(&TWO_COLUMNS, &(columns == Columns::Two));
    if kept("choosing the columns of a diff", written) {
        post(CHANGED);
    }
}

/// Has the open diffs follow the settings `names`, which came from another Mac or an editor.
pub fn settings_changed(names: &[String]) {
    if names.iter().any(|name| name == TWO_COLUMNS.declared().name) {
        post(CHANGED);
    }
}

/// The switch between the layouts, which sends `ideDiffColumns:` to `target`.
pub(super) fn switch(mtm: MainThreadMarker, target: &NSView) -> Retained<NSSegmentedControl> {
    let control = NSSegmentedControl::new(mtm);
    control.setSegmentCount(2);
    control.setLabel_forSegment(&ns(t("Einspaltig")), 0);
    control.setLabel_forSegment(&ns(t("Zweispaltig")), 1);
    let narrow = tf(
        "Alter und neuer Stand nebeneinander; unter {} Punkt Breite einspaltig",
        &[&format!("{NARROWEST:.0}")],
    );
    control.setToolTip_forSegment(Some(&ns(&narrow)), 1);
    control.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
    ui_size::follow_control_size(&control, NSControlSize::Small);
    ui_size::set_font(&control, &ide_ui_common::style::small_system());
    set_label(&control, Some(t("Darstellung der Unterschiede")));
    set_action(&control, target, sel!(ideDiffColumns:));
    show(&control, chosen());
    control
}

/// Has `switch` show `columns` as the choice.
pub(super) fn show(switch: &NSSegmentedControl, columns: Columns) {
    let segment = SEGMENTS.iter().position(|c| *c == columns).unwrap_or(0);
    switch.setSelectedSegment(segment.cast_signed());
}

/// Takes the choice from `sender`, the switch the user clicked.
pub(crate) fn switched(sender: Option<&AnyObject>) {
    let segment = sender
        .and_then(|s| s.downcast_ref::<NSSegmentedControl>())
        .and_then(|switch| usize::try_from(switch.selectedSegment()).ok());
    if let Some(columns) = segment.and_then(|segment| SEGMENTS.get(segment)) {
        choose(*columns);
    }
}
