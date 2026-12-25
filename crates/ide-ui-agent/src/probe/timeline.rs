//! What the self-test reads from a timeline: the rows built, their heights, the cards' texts and buttons.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAccessibility, NSView};
use objc2_foundation::NSRange;

use crate::timeline::{Timeline, around_card};

/// The self-test's hold on the timeline of an agent tab: what it reads from it and does with it.
pub struct TimelineProbe<'a>(&'a Timeline);

impl<'a> TimelineProbe<'a> {
    pub(super) fn of(timeline: &'a Timeline) -> Self {
        Self(timeline)
    }
}

impl TimelineProbe<'_> {
    /// How many cards were built so far.
    pub fn built(&self) -> usize {
        self.0.built()
    }

    /// Checks the geometry of visible rows against the heights published to AppKit.
    pub fn height_discrepancy(&self) -> f64 {
        let range = self.0.table.rowsInRect(self.0.table.visibleRect());
        (range.location..range.location + range.length)
            .filter(|row| *row < self.0.count())
            .map(|row| {
                (self.0.table.rectOfRow(isize::try_from(row).unwrap_or(0)).size.height - self.0.row_height(row)).abs()
            })
            .fold(0.0, f64::max)
    }

    /// Includes deferred height correction and drawing in the streaming timing budget.
    pub fn settle(&self) {
        if let Some(window) = self.0.view().window() {
            window.layoutIfNeeded();
        }
        self.0.width_changed();
        for _ in 0..32 {
            self.0.flush_corrections();
            if let Some(window) = self.0.view().window() {
                window.displayIfNeeded();
            }
            if self.0.is_settled() {
                break;
            }
        }
    }

    /// The last answer's text view, for checking reuse and selection during streaming and after it.
    pub fn streaming_text(&self) -> Option<Retained<objc2_app_kit::NSTextView>> {
        let row = isize::try_from(self.0.count().checked_sub(1)?).ok()?;
        let cell = self.0.table.viewAtColumn_row_makeIfNecessary(0, row, false)?;
        let text = card_texts(&cell).into_iter().next()?;
        Some(text.into_super())
    }

    /// The rows in view whose height differs from what their card needs, as `row: table height / card height`.
    pub fn misfits(&self) -> Vec<String> {
        let range = self.0.table.rowsInRect(self.0.table.visibleRect());
        (range.location..range.location + range.length)
            .filter_map(|row| {
                let rect = self.0.table.rectOfRow(isize::try_from(row).ok()?);
                let view = self
                    .0
                    .table
                    .viewAtColumn_row_makeIfNecessary(0, isize::try_from(row).ok()?, false)?;
                let card = view.subviews().firstObject()?.fittingSize().height + around_card();
                ((rect.size.height - card).abs() > 1.5).then(|| format!("{row}: {} / {card}", rect.size.height))
            })
            .collect()
    }

    /// What the permission editors hold.
    pub fn editor_texts(&self) -> Vec<String> {
        let inputs = self.0.inputs.borrow();
        inputs.editors.keys().filter_map(|id| inputs.editor_text(*id)).collect()
    }

    /// The titles of the buttons on the card of the last row and on the pinned requests.
    pub fn last_card_buttons(&self) -> Vec<String> {
        fn collect(view: &NSView, out: &mut Vec<String>) {
            if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>() {
                out.push(button.title().to_string());
            }
            for child in view.subviews().iter() {
                collect(&child, out);
            }
        }
        let last = self.0.table.numberOfRows() - 1;
        let Some(view) = (last >= 0)
            .then(|| self.0.table.viewAtColumn_row_makeIfNecessary(0, last, true))
            .flatten()
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        collect(&view, &mut out);
        collect(self.0.pinned_view(), &mut out);
        out
    }

    /// Clicks the `nth` button whose title starts with `title` on the pinned requests or the card of the last row, as the user would;
    /// whether there was one.
    pub fn press_last(&self, title: &str, nth: usize) -> bool {
        fn collect(view: &NSView, title: &str, out: &mut Vec<Retained<objc2_app_kit::NSButton>>) {
            if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>()
                && button.title().to_string().starts_with(title)
            {
                out.push(objc2::Message::retain(button));
            }
            for child in view.subviews().iter() {
                collect(&child, title, out);
            }
        }
        let last = self.0.table.numberOfRows() - 1;
        let mut found = Vec::new();
        collect(self.0.pinned_view(), title, &mut found);
        if let Some(view) = (last >= 0)
            .then(|| self.0.table.viewAtColumn_row_makeIfNecessary(0, last, true))
            .flatten()
        {
            collect(&view, title, &mut found);
        }
        let Some(button) = found.get(nth) else {
            return false;
        };
        // SAFETY: A click without a sender, on the main thread, sends the button's action as a real click does.
        unsafe { button.performClick(None) };
        true
    }

    /// How many requests are pinned above the composer, and how high they stand; none while they are hidden.
    pub fn pinned(&self) -> (usize, f64) {
        let view = self.0.pinned_view();
        if view.isHidden() {
            return (0, 0.0);
        }
        (self.0.pinned_count(), view.frame().size.height)
    }

    /// Clicks the button of the card of entry `id` whose title starts with `label` or whose tooltip is `label`, as
    /// the user would; whether there was one.
    pub fn press_on(&self, id: u64, label: &str) -> bool {
        fn find(view: &NSView, label: &str) -> Option<Retained<objc2_app_kit::NSButton>> {
            if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>()
                && (button.title().to_string().starts_with(label)
                    || button.toolTip().is_some_and(|tip| tip.to_string() == label))
            {
                return Some(objc2::Message::retain(button));
            }
            view.subviews().iter().find_map(|child| find(&child, label))
        }
        let row = self.0.row_of(id);
        let Some(row) = row.and_then(|r| isize::try_from(r).ok()) else {
            return false;
        };
        self.0.table.scrollRowToVisible(row);
        let button = self
            .0
            .table
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .and_then(|view| find(&view, label));
        if let Some(button) = &button {
            // SAFETY: A click without a sender, on the main thread, sends the button's action as a real click does.
            unsafe { button.performClick(None) };
        }
        button.is_some()
    }

    /// Selects the row of entry `id` and sends the table the key `key`, as typing it with the timeline focused does;
    /// whether the entry has a row.
    pub fn key_on(&self, id: u64, key: &str) -> bool {
        let row = self.0.row_of(id);
        let Some(row) = row else { return false };
        self.0.table.scrollRowToVisible(isize::try_from(row).unwrap_or(0));
        self.0
            .table
            .selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
        let window = self.0.table.window().map_or(0, |w| w.windowNumber());
        let event = objc2_app_kit::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            objc2_app_kit::NSEventType::KeyDown,
            objc2_foundation::NSPoint::new(0.0, 0.0),
            objc2_app_kit::NSEventModifierFlags::empty(),
            0.0,
            window,
            None,
            &ide_ui_common::util::ns(key),
            &ide_ui_common::util::ns(key),
            false,
            49,
        );
        if let Some(event) = event {
            self.0.table.keyDown(&event);
        }
        true
    }

    pub fn is_open(&self, id: u64, part: crate::cards::Part) -> bool {
        self.0.expanded.borrow().contains(&(id, part))
    }

    /// Replaces what the input editor of permission request `id` holds, as typing would; whether it has one.
    pub fn edit_input(&self, id: u64, text: &str) -> bool {
        let inputs = self.0.inputs.borrow();
        let view = inputs
            .editors
            .get(&id)
            .and_then(|scroll| scroll.documentView())
            .and_then(|view| view.downcast::<objc2_app_kit::NSTextView>().ok());
        if let Some(view) = &view {
            view.setString(&ide_ui_common::util::ns(text));
        }
        view.is_some()
    }

    /// Types `text` into the free-text field `what` of request `id`; whether it has one.
    pub fn type_field(&self, id: u64, what: u8, text: &str) -> bool {
        let inputs = self.0.inputs.borrow();
        let field = inputs.fields.get(&(id, what));
        if let Some(field) = field {
            field.setStringValue(&ide_ui_common::util::ns(text));
        }
        field.is_some()
    }

    /// Ticks the options titled `titles` of question `question` of request `id`, as clicks on them would.
    pub fn tick_options(&self, id: u64, question: u8, titles: &[&str]) -> usize {
        let inputs = self.0.inputs.borrow();
        let boxes = inputs.checks.get(&(id, question)).cloned().unwrap_or_default();
        drop(inputs);
        let mut ticked = 0;
        for button in boxes
            .iter()
            .filter(|b| titles.contains(&b.title().to_string().as_str()))
        {
            // SAFETY: A click without a sender, on the main thread, toggles the checkbox as a real click does.
            unsafe { button.performClick(None) };
            ticked += 1;
        }
        ticked
    }

    /// The cards in view, as their VoiceOver summaries.
    pub fn visible_summaries(&self) -> Vec<String> {
        let range = self.0.table.rowsInRect(self.0.table.visibleRect());
        (range.location..range.location + range.length)
            .filter_map(|row| {
                let view = self
                    .0
                    .table
                    .viewAtColumn_row_makeIfNecessary(0, isize::try_from(row).ok()?, false)?;
                let card = view.subviews().firstObject()?;
                card.accessibilityLabel().map(|l| l.to_string())
            })
            .collect()
    }

    /// Clicks the first link in view whose text is `shown`, as the mouse does; the address it holds.
    pub fn click_link(&self, shown: &str) -> Option<String> {
        let range = self.0.table.rowsInRect(self.0.table.visibleRect());
        for row in range.location..range.location + range.length {
            let Some(view) = self
                .0
                .table
                .viewAtColumn_row_makeIfNecessary(0, isize::try_from(row).ok()?, false)
            else {
                continue;
            };
            for text in card_texts(&view) {
                if let Some((link, at)) = link_in(&text, shown) {
                    let address = match link.downcast_ref::<objc2_foundation::NSURL>() {
                        Some(url) => url.absoluteString().map(|address| address.to_string()),
                        None => Some(format!("{link:?}")),
                    }?;
                    // SAFETY: NSTextView's own method, given the value of a link attribute and an index inside it.
                    let _: () = unsafe { msg_send![&*text, clickedOnLink: &*link, atIndex: at] };
                    return Some(address);
                }
            }
        }
        None
    }
}

impl TimelineProbe<'_> {
    /// How many rows the timeline has.
    pub fn count(&self) -> usize {
        self.0.count()
    }

    /// How many rows the table shows, none while the timeline let go of its cards.
    pub fn rows_in_table(&self) -> usize {
        self.0.rows_in_table()
    }

    /// Whether the view shows the end of the timeline.
    pub fn is_at_bottom(&self) -> bool {
        self.0.is_at_bottom()
    }

    /// Whether the timeline follows its end as entries arrive.
    pub fn follows(&self) -> bool {
        self.0.follows()
    }

    /// Whether the timeline stands still: no height correction or glide pending, and at its end while it follows it.
    pub fn at_rest(&self) -> bool {
        self.0.at_rest()
    }

    /// Scrolls to the end, as the timeline does while it follows.
    pub fn scroll_to_end(&self) {
        self.0.scroll_to_end();
    }

    /// Lets go of the cards as if the timeline had stayed out of view long enough.
    pub fn park_now(&self) {
        self.0.park_now();
    }

    /// Builds the cards again where no window shows, as behind a locked screen, when the timeline is in front; whether
    /// it had to.
    pub fn show_unseen(&self) -> bool {
        self.0.show_unseen()
    }

    /// How many cards hold a version of their entry the thread replaced since, which counts twice (E327).
    pub fn stale_cards(&self) -> usize {
        self.0.stale_cards()
    }

    /// The height of the table of cards.
    pub fn content_height(&self) -> f64 {
        self.0.table.frame().size.height
    }

    /// The height of the part of the table in view.
    pub fn visible_height(&self) -> f64 {
        self.0.view().contentView().bounds().size.height
    }

    /// Where the part in view begins, from the top of the table.
    pub fn scroll_offset(&self) -> f64 {
        self.0.view().contentView().bounds().origin.y
    }

    /// Scrolls the part in view to begin `y` from the top of the table, as the user would.
    pub fn scroll_to(&self, y: f64) {
        self.0
            .view()
            .contentView()
            .scrollToPoint(objc2_foundation::NSPoint::new(0.0, y));
    }

    /// Scrolls row `row` into view.
    pub fn show_row(&self, row: isize) {
        self.0.table.scrollRowToVisible(row);
    }

    /// Draws what is due at once.
    pub fn draw_now(&self) {
        self.0.table.displayIfNeeded();
    }

    /// Gives the table the keyboard focus in its window; whether it took it.
    pub fn focus(&self) -> bool {
        (self.0.table.window()).is_some_and(|window| window.makeFirstResponder(Some(&self.0.table)))
    }

    /// Whether the table has the keyboard focus in its window.
    pub fn has_focus(&self) -> bool {
        is_focused(&self.0.table)
    }

    /// The row selected in the table, -1 for none.
    pub fn selected_row(&self) -> isize {
        self.0.table.selectedRow()
    }

    /// Whether the row selected in the table shows a plan's card.
    pub fn selected_row_has_plan(&self) -> bool {
        self.0.plan_text_of_row(self.0.table.selectedRow()).is_some()
    }

    /// Whether the text of the plan in the selected row has the keyboard focus in its window.
    pub fn selected_plan_has_focus(&self) -> bool {
        (self.0.plan_text_of_row(self.0.table.selectedRow())).is_some_and(|text| is_focused(&text))
    }

    /// How many characters are selected in the text of the plan in the selected row.
    pub fn selected_plan_selection(&self) -> usize {
        (self.0.plan_text_of_row(self.0.table.selectedRow())).map_or(0, |text| text.selectedRange().length)
    }

    /// The pictures other than symbols the cards show, each as the width it shows at and the width of the picture.
    pub fn pictures(&self) -> Vec<(f64, f64)> {
        (0..self.0.count())
            .filter_map(|row| self.0.cell(row))
            .flat_map(|cell| {
                cell.layoutSubtreeIfNeeded();
                pictures_in(&cell)
            })
            .collect()
    }

    /// The scroll view of the timeline, for scrolling it as a trackpad would while frames are timed.
    pub fn scroll_view(&self) -> Retained<objc2_app_kit::NSScrollView> {
        objc2::Message::retain(self.0.view())
    }

    /// Gives the text of plan `id`'s card the keyboard focus in its window; whether it has a text that took it.
    pub fn focus_plan_text(&self, id: u64) -> bool {
        let text = self.0.inputs.borrow().plan_text.get(&id).cloned();
        text.is_some_and(|text| {
            text.window()
                .is_some_and(|window| window.makeFirstResponder(Some(&text)))
        })
    }

    /// Sends the focused text of plan `id`'s card Tab, then focused again ⇧Tab; whether both moved the focus away.
    pub fn plan_text_tabs_out(&self, id: u64) -> bool {
        let text = self.0.inputs.borrow().plan_text.get(&id).cloned();
        let Some((text, window)) = text.and_then(|text| text.window().map(|window| (text, window))) else {
            return false;
        };
        let focused = || {
            window
                .firstResponder()
                .is_some_and(|r| std::ptr::eq(&*r as *const _ as *const (), &*text as *const _ as *const ()))
        };
        // SAFETY: Tab is a standard text command a text view takes with any sender.
        let () = unsafe { msg_send![&*text, insertTab: None::<&AnyObject>] };
        let forward = !focused();
        window.makeFirstResponder(Some(&text));
        // SAFETY: ⇧Tab is a standard text command a text view takes with any sender.
        let () = unsafe { msg_send![&*text, insertBacktab: None::<&AnyObject>] };
        forward && !focused()
    }
}

/// Whether `view` is its window's first responder.
fn is_focused(view: &NSView) -> bool {
    (view.window().and_then(|window| window.firstResponder()))
        .is_some_and(|focus| std::ptr::eq(&*focus as *const _ as *const (), view as *const _ as *const ()))
}

/// The pictures in `view` and below it, each as the width it shows at and the width of the picture.
fn pictures_in(view: &NSView) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = view
        .downcast_ref::<objc2_app_kit::NSImageView>()
        .and_then(|v| v.image().map(|image| (v.frame().size.width, image)))
        .filter(|(_, image)| !image.isTemplate())
        .map(|(shown, image)| (shown, image.size().width))
        .into_iter()
        .collect();
    for child in view.subviews().iter() {
        out.extend(pictures_in(&child));
    }
    out
}

fn card_texts(view: &NSView) -> Vec<Retained<crate::text::CardText>> {
    let mut found = Vec::new();
    for child in view.subviews() {
        match child.downcast::<crate::text::CardText>() {
            Ok(text) => found.push(text),
            Err(child) => found.extend(card_texts(&child)),
        }
    }
    found
}

/// The value and the first index of the link whose text is `shown`.
fn link_in(text: &crate::text::CardText, shown: &str) -> Option<(Retained<AnyObject>, usize)> {
    // SAFETY: A text view made with its storage keeps it.
    let storage = unsafe { text.textStorage() }?;
    let string = storage.string();
    let key = ide_ui_common::constant!(objc2_app_kit::NSLinkAttributeName);
    let mut at = 0;
    while at < storage.length() {
        let mut range = NSRange::new(at, 1);
        // SAFETY: An index inside the storage, AppKit's link key and a range the call writes.
        let link = unsafe { storage.attribute_atIndex_effectiveRange(key, at, &raw mut range) };
        if let Some(link) = link
            && string.substringWithRange(range).to_string() == shown
        {
            return Some((link, at));
        }
        at = (range.location + range.length).max(at + 1);
    }
    None
}
