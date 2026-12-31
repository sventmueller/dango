//! The self-test's one way into the conversation, the overview, the page of the settings and the sheets.

use ide_central::wire::CentralSettings;
use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSButton, NSControl, NSLineBreakMode, NSTextField, NSTextView, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::memory::MemorySheet;
use crate::{AutomationsView, CentralPage, DraftView, HubView, OverviewView};

/// The list `view` is, or that of the automations.
fn overview(view: &NSView) -> Option<&OverviewView> {
    match view.downcast_ref::<AutomationsView>() {
        Some(automations) => Some(automations.list()),
        None => view.downcast_ref::<OverviewView>(),
    }
}

/// Picks the filter at `filter` over the automations `view`.
pub fn filter(view: &NSView, filter: usize) {
    if let Some(automations) = view.downcast_ref::<AutomationsView>() {
        automations.pick_filter(filter);
    }
}

/// What the overview says row by row, a group's heading marked with "#"; what stands in its place without entries.
pub fn texts(view: &NSView) -> Vec<String> {
    overview(view).map(OverviewView::texts).unwrap_or_default()
}

/// Selects the entry titled `title`; whether there is one.
pub fn pick(view: &NSView, title: &str) -> bool {
    overview(view).is_some_and(|overview| overview.pick(title))
}

/// The title of the selected entry.
pub fn picked(view: &NSView) -> Option<String> {
    overview(view)?.picked()
}

/// Clicks the first entry titled `title`; whether there is one.
pub fn click(view: &NSView, title: &str) -> bool {
    overview(view).is_some_and(|overview| overview.click_on(title))
}

/// Opens the conversation from the overview `view`, as Return on its first row does.
pub fn open_talk(view: &NSView) -> bool {
    overview(view).is_some_and(OverviewView::open_talk)
}

/// Whether the overview `view` marks the conversation as what shows.
pub fn is_talk_picked(view: &NSView) -> bool {
    overview(view).is_some_and(OverviewView::is_talk_picked)
}

/// Where the content of each row of the overview `view` begins, from the leading edge of its list.
pub fn leading_edges(view: &NSView) -> Vec<f64> {
    overview(view).map(OverviewView::leading_edges).unwrap_or_default()
}

/// Presses Return on the selected entry; whether something was selected.
pub fn press_return(view: &NSView) -> bool {
    overview(view).is_some_and(OverviewView::press_return)
}

/// Whether the row of the entry titled `title` is as high as its texts need.
pub fn shows_whole(view: &NSView, title: &str) -> bool {
    overview(view).is_some_and(|overview| overview.shows_whole(title))
}

/// Puts the keyboard's focus into the list.
pub fn focus(view: &NSView) {
    if let Some(overview) = overview(view) {
        overview.focus();
    }
}

/// The page of the settings in `view`, found by the first control that sends its actions to it.
fn page(view: &NSView) -> Option<Retained<CentralPage>> {
    let target = view.downcast_ref::<NSControl>().and_then(|control| control.target());
    if let Some(page) = target.and_then(|target| target.downcast::<CentralPage>().ok()) {
        return Some(page);
    }
    view.subviews().iter().find_map(|part| page(&part))
}

/// The settings the page in `view` shows; none before the server answered.
pub fn settings(view: &NSView) -> Option<CentralSettings> {
    page(view)?.shown()
}

/// Whether the page in `view` names an agent that answers.
pub fn names_operator(view: &NSView) -> bool {
    page(view).is_some_and(|page| page.names_operator())
}

/// Switches the central workspace on or off on the page in `view`; whether it shows the switch.
pub fn turn(view: &NSView, on: bool) -> bool {
    page(view).inspect(|page| page.turn(on)).is_some()
}

/// Switches the quiet hours on or off on the page in `view`; whether it shows the switch.
pub fn turn_quiet(view: &NSView, on: bool) -> bool {
    page(view).inspect(|page| page.turn_quiet(on)).is_some()
}

/// Scrolls to the quiet hours on the page in `view`.
pub fn show_quiet(view: &NSView) {
    if let Some(page) = page(view) {
        page.show_quiet();
    }
}

/// Lets the central workspace see the project named `name` on the page in `view`, or no longer; whether it lists one.
pub fn let_see(view: &NSView, name: &str, on: bool) -> bool {
    page(view).is_some_and(|page| page.let_see(name, on))
}

/// Everything `view` says, its label for VoiceOver first.
pub fn words(view: &NSView) -> String {
    let label = view.accessibilityLabel().map(|label| label.to_string());
    let own = if let Some(field) = view.downcast_ref::<NSTextField>() {
        Some(field.stringValue().to_string())
    } else if let Some(text) = view.downcast_ref::<NSTextView>() {
        Some(text.string().to_string())
    } else {
        view.downcast_ref::<NSButton>().map(|button| button.title().to_string())
    };
    let parts = view.subviews();
    let below = parts.iter().filter(|part| !part.isHidden()).map(|part| words(&part));
    let said = label
        .into_iter()
        .chain(own)
        .chain(below)
        .filter(|said| !said.is_empty());
    said.collect::<Vec<_>>().join(" | ")
}

/// Presses the button in `view` that VoiceOver reads as `label`, or that is titled so; whether it could be pressed.
pub fn press_button(view: &NSView, label: &str) -> bool {
    button(view, label).is_some_and(|button| {
        let can = button.isEnabled();
        if can {
            // SAFETY: The method takes the sender, here none.
            unsafe { button.performClick(None) };
        }
        can
    })
}

/// The button in `view` that VoiceOver reads as `label`, or that is titled so, unless it is hidden.
pub fn button(view: &NSView, label: &str) -> Option<Retained<NSButton>> {
    if view.isHidden() {
        return None;
    }
    if let Some(button) = view.downcast_ref::<NSButton>() {
        let said = button.accessibilityLabel().map(|said| said.to_string());
        if said.as_deref() == Some(label) || button.title().to_string() == label {
            return Some(button.retain());
        }
    }
    view.subviews().iter().find_map(|part| self::button(&part, label))
}

fn draft(view: &NSView) -> Option<&DraftView> {
    view.downcast_ref::<DraftView>()
}

/// Writes `text` into the draft in `view`, as typing does.
pub fn write_draft(view: &NSView, text: &str) {
    if let Some(draft) = draft(view) {
        draft.write(text);
    }
}

/// Throws the draft in `view` away, as agreeing to the question does.
pub fn discard_draft(view: &NSView) {
    if let Some(draft) = draft(view) {
        draft.throw_away();
    }
}

fn hub(view: &NSView) -> Option<&HubView> {
    view.downcast_ref::<HubView>()
}

/// What the conversation in `view` shows, entry by entry, or what stands in its place.
pub fn said(view: &NSView) -> Vec<String> {
    hub(view).map(HubView::texts).unwrap_or_default()
}

/// What stands around the message field in `view`.
pub fn notes(view: &NSView) -> String {
    hub(view).map(HubView::notes).unwrap_or_default()
}

/// Sends `text` from the message field in `view` as Return does.
pub fn send(view: &NSView, text: &str) {
    if let Some(hub) = hub(view) {
        hub.send(text);
    }
}

/// Attaches the file at `path` in the message field in `view`; whether the button for that can be used.
pub fn attach(view: &NSView, path: std::path::PathBuf) -> bool {
    hub(view).is_some_and(|hub| hub.attach(path))
}

/// How many attachments wait in the message field in `view`.
pub fn attached(view: &NSView) -> usize {
    hub(view).map_or(0, HubView::attached)
}

/// Empties the message field in `view`; whether it shows its placeholder then.
pub fn clear_message(view: &NSView) -> bool {
    hub(view).is_some_and(HubView::clear)
}

/// Whether the button that VoiceOver reads as `label` stands at the trailing edge of its card in `view`, and every text
/// of that card is as wide as it wants to be.
pub fn card_is_whole(view: &NSView, label: &str) -> Result<(), String> {
    view.layoutSubtreeIfNeeded();
    let button = button(view, label).ok_or("no such button")?;
    // SAFETY: The view is on the main thread and in a hierarchy that stays as it is meanwhile.
    let row = unsafe { button.superview() }.ok_or("no row")?;
    // SAFETY: As above.
    let card = unsafe { row.superview() }.ok_or("no card")?;
    let right = |part: &NSView| {
        let frame = part.convertRect_toView(part.bounds(), Some(&card));
        frame.origin.x + frame.size.width
    };
    let gap = card.bounds().size.width - right(&button);
    if !(0.0..=24.0).contains(&gap) {
        return Err(format!("the button ends {gap} before the edge"));
    }
    match cut_text(&row) {
        Some(text) => Err(format!("cut: {text}")),
        None => Ok(()),
    }
}

/// Whether a label in `view` that is not hidden reads `words`.
pub fn shows_label(view: &NSView, words: &str) -> bool {
    let is_it = view
        .downcast_ref::<NSTextField>()
        .is_some_and(|field| field.stringValue().to_string() == words);
    !view.isHidden() && (is_it || view.subviews().iter().any(|part| shows_label(&part, words)))
}

/// The first text in `view` that is narrower than its words.
fn cut_text(view: &NSView) -> Option<String> {
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        let needs = field.cell().map_or(0.0, |cell| cell.cellSize().width);
        return (needs > field.bounds().size.width + 1.0).then(|| field.stringValue().to_string());
    }
    view.subviews().iter().find_map(|part| cut_text(&part))
}

/// The first text in `view` that shows neither all of its words nor an ellipsis.
pub fn cut_silently(view: &NSView) -> Option<String> {
    if view.isHidden() {
        return None;
    }
    if let Some(field) = view.downcast_ref::<NSTextField>().filter(|field| !field.isEditable()) {
        let (cell, bounds) = (field.cell()?, field.bounds());
        let is_cut = if cell.wraps() {
            let room = NSRect::new(NSPoint::ZERO, NSSize::new(bounds.size.width, 10_000.0));
            cell.cellSizeForBounds(room).height > bounds.size.height + 1.0
        } else {
            let clips = field.lineBreakMode() == NSLineBreakMode::ByClipping;
            clips && cell.cellSize().width > bounds.size.width + 1.0
        };
        return is_cut.then(|| field.stringValue().to_string());
    }
    view.subviews().iter().find_map(|part| cut_silently(&part))
}

/// Whether the empty message field in `view` says what it is for.
pub fn invites_message(view: &NSView) -> bool {
    shows_label(view, splat_i18n::t("Nachricht an die Zentrale"))
}

/// How far below the window's bars the first row of the list `view` begins; negative where they cover it.
pub fn room_above(view: &NSView) -> Option<f64> {
    let window = view.window()?;
    let first = overview(view)?.first_row()?;
    let free = window.contentLayoutRect();
    Some(free.origin.y + free.size.height - (first.origin.y + first.size.height))
}

/// Presses the button beside the message field in `view`.
pub fn press(view: &NSView) {
    if let Some(hub) = hub(view) {
        hub.press();
    }
}

/// What VoiceOver reads for the last card in `view`, and whether its agreeing button works.
pub fn card(view: &NSView) -> Option<(String, bool)> {
    Some(hub(view)?.last_card()?.told())
}

/// Writes `text` into the last card in `view`.
pub fn write_card(view: &NSView, text: &str) {
    if let Some(card) = hub(view).and_then(HubView::last_card) {
        card.write(text);
    }
}

/// Presses the agreeing button of the last card in `view`, or the other one.
pub fn settle_card(view: &NSView, agrees: bool) {
    if let Some(card) = hub(view).and_then(HubView::last_card) {
        if agrees { card.agree() } else { card.discard() }
    }
}

/// Picks the project at `place` in the menu of the last card in `view`.
pub fn choose_project(view: &NSView, place: usize) {
    if let Some(card) = hub(view).and_then(HubView::last_card) {
        card.choose(Some(place));
    }
}

/// Opens the sheet of the first set-up on `window`.
pub fn set_up(window: &NSWindow) {
    crate::settings::set_up(window);
}

/// The agents and models the page or the sheet in `view` offers.
pub fn offers(view: &NSView) -> Vec<String> {
    page(view).map(|page| page.offers()).unwrap_or_default()
}

/// Ends the set-up in `view` with "Fertig", or with "Abbrechen"; whether that could be pressed.
pub fn end_set_up(view: &NSView, done: bool) -> bool {
    page(view).is_some_and(|page| {
        if done {
            return page.finish_set_up();
        }
        page.give_up();
        true
    })
}

/// Opens the sheet of the memory on `window`.
pub fn show_memory(window: &NSWindow) {
    crate::memory::show(window);
}

fn memory(view: &NSView) -> Option<Retained<MemorySheet>> {
    let target = view.downcast_ref::<NSControl>().and_then(|control| control.target());
    if let Some(sheet) = target.and_then(|target| target.downcast::<MemorySheet>().ok()) {
        return Some(sheet);
    }
    view.subviews().iter().find_map(|part| memory(&part))
}

/// Everything the sheet in `view` says.
pub fn sheet_words(view: &NSView) -> String {
    words(view)
}

/// Writes a note in the memory in `view`.
pub fn note_down(view: &NSView, text: &str) {
    if let Some(sheet) = memory(view) {
        sheet.note_down(text);
    }
}

/// Deletes the note that reads `text` in the memory in `view`; whether there is one.
pub fn forget(view: &NSView, text: &str) -> bool {
    memory(view).is_some_and(|sheet| sheet.forget(text))
}

/// Searches everything that was said for `text`, in the memory in `view`.
pub fn search_history(view: &NSView, text: &str) {
    if let Some(sheet) = memory(view) {
        sheet.search_history(text);
    }
}

/// Closes the memory in `view`.
pub fn close_memory(view: &NSView) {
    if let Some(sheet) = memory(view) {
        sheet.done();
    }
}
