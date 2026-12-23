//! What lies over a session's screen for its command blocks: the gutter that marks each command, red for a failed one
//! (F82), bookmarks (F87), the line of a collapsed block's hidden output (F78), the header of the command whose
//! prompt scrolled away (F84) and, over the block under the pointer, its status with buttons to copy, save and
//! collapse its output (F79, F81). Clicks pass through to the terminal except on these. The overlay itself draws
//! nothing, so it has no backing store of the terminal's size; what it paints lies in `gutter`.

use std::cell::{Cell, RefCell};

use ide_terminal::Rgb;
use ide_terminal::session::{BlocksView, ShownBlock};
use ide_ui_terminal_render::render::{INSET_X, INSET_Y};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSButton, NSColor, NSEvent, NSFont, NSLayoutConstraint, NSLineBreakMode, NSStackView,
    NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSUserInterfaceLayoutOrientation, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSEdgeInsets, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::gutter::{self, Fill, FillView, GutterView};
use super::model::{self, Gutter};
use ide_ui_common::util::{guarded, label, ns, set_action, symbol_button};

/// Room kept free at the right edge for the scrollbar.
const RIGHT: f64 = 18.0;
/// The narrowest status the bar shows, cut short; with less room it shows only its buttons.
const MIN_STATUS: f64 = 60.0;
/// The status's width while nothing limits it.
const UNLIMITED: f64 = 10_000.0;

/// How the header is set: in the terminal's face and size, its foreground on its background.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    pub(crate) family: String,
    pub(crate) size: f64,
    pub(crate) foreground: Rgb,
    pub(crate) background: Rgb,
}

/// What the overlay of one terminal view keeps.
pub(crate) struct Ivars {
    view: u64,
    shown: RefCell<BlocksView>,
    cell_width: Cell<f64>,
    cell_height: Cell<f64>,
    /// The overlay's size when its parts were last placed.
    size: Cell<NSSize>,
    gutter: Retained<GutterView>,
    tints: RefCell<Vec<Retained<FillView>>>,
    rule: Retained<FillView>,
    header: Retained<NSTextField>,
    /// What the header shows and how it is set, as last applied.
    heading: RefCell<String>,
    look: RefCell<Option<Look>>,
    /// The header's font by family and size.
    font: RefCell<Option<(String, u64, Retained<NSFont>)>>,
    bar: Retained<NSStackView>,
    status: Retained<NSTextField>,
    /// The widest the status may be, so that the bar leaves the command's text free.
    status_room: Retained<NSLayoutConstraint>,
    copy: Retained<NSButton>,
    save: Retained<NSButton>,
    fold: Retained<NSButton>,
    /// Whether the fold button offers to show the output again, as last applied.
    folded: Cell<Option<bool>>,
    chips: RefCell<Vec<Retained<NSTextField>>>,
    /// The block under the pointer, whose bar shows.
    hover: Cell<Option<u64>>,
    /// The button that types the command offered at a failed block (E348), and that offer as last shown.
    offer: Retained<NSButton>,
    offered: RefCell<Option<super::finished::Offer>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `BlockOverlay` does not implement Drop.
    /// The command blocks over a terminal view's screen.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermBlockOverlay"]
    #[ivars = Ivars]
    pub(crate) struct BlockOverlay;

    unsafe impl NSObjectProtocol for BlockOverlay {}

    impl BlockOverlay {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            guarded(None, || self.hit(point))
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            guarded((), || self.clicked(event));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            guarded((), || self.pointer_at(Some(event)));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            guarded((), || self.pointer_at(None));
        }

        #[unsafe(method(termBlockCopy:))]
        fn copy_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let copied = self.with_hovered(|view, id| view.copy_block_output(Some(id))).unwrap_or(false);
                if copied && let Some(button) = sender.and_then(|sender| sender.downcast_ref::<NSButton>()) {
                    ide_ui_common::util::acknowledge(button, "checkmark", t("Kopiert"));
                }
            });
        }

        #[unsafe(method(termBlockSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.with_hovered(|view, id| view.save_block_output(Some(id)));
            });
        }

        #[unsafe(method(termBlockFold:))]
        fn fold_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.with_hovered(|view, id| view.toggle_block(Some(id)));
            });
        }

        #[unsafe(method(termBlockOffer:))]
        fn offer_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.accept_offer());
        }
    }
);

fn contains(rect: NSRect, point: NSPoint) -> bool {
    point.x >= rect.origin.x
        && point.y >= rect.origin.y
        && point.x < rect.origin.x + rect.size.width
        && point.y < rect.origin.y + rect.size.height
}

fn small_label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = label(mtm, "");
    label.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
        ide_ui_common::style::SMALL,
        ide_ui_terminal_render::constant!(objc2_app_kit::NSFontWeightRegular),
    )));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

/// Puts a system material with rounded corners behind `bar`, as macOS's floating bars have.
fn material_behind(mtm: MainThreadMarker, bar: &NSStackView) {
    let material = objc2_app_kit::NSVisualEffectView::new(mtm);
    material.setMaterial(objc2_app_kit::NSVisualEffectMaterial::Popover);
    material.setBlendingMode(objc2_app_kit::NSVisualEffectBlendingMode::WithinWindow);
    material.setState(objc2_app_kit::NSVisualEffectState::Active);
    material.setWantsLayer(true);
    if let Some(layer) = material.layer() {
        layer.setCornerRadius(6.0);
        layer.setMasksToBounds(true);
        layer.setBorderWidth(0.5);
        layer.setBorderColor(Some(&NSColor::separatorColor().CGColor()));
    }
    bar.addSubview_positioned_relativeTo(&material, objc2_app_kit::NSWindowOrderingMode::Below, None);
    ide_ui_common::util::pin_edges(&material, bar);
}

fn rounded(view: &NSView, background: &NSColor) {
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setBackgroundColor(Some(&background.CGColor()));
        layer.setCornerRadius(5.0);
    }
}

impl BlockOverlay {
    /// The overlay for terminal view `view`, as big as `frame`.
    pub(crate) fn new(mtm: MainThreadMarker, view: u64, frame: NSRect) -> Retained<BlockOverlay> {
        let header = label(mtm, "");
        header.setDrawsBackground(true);
        header.setHidden(true);
        header.setToolTip(Some(&ns(t("Zum Befehl springen"))));
        let status = small_label(mtm);
        status.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        let status_room = status.widthAnchor().constraintLessThanOrEqualToConstant(UNLIMITED);
        status_room.setActive(true);
        let placeholder = sel!(termBlockCopy:);
        let copy = symbol_button(mtm, "doc.on.doc", t("Ausgabe kopieren"), 12.0, None, placeholder);
        let save = symbol_button(
            mtm,
            "square.and.arrow.down",
            t("Ausgabe sichern …"),
            12.0,
            None,
            placeholder,
        );
        let fold = symbol_button(mtm, "chevron.up", t("Ausgabe einklappen"), 12.0, None, placeholder);
        let bar = NSStackView::new(mtm);
        bar.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        bar.setSpacing(ide_ui_common::style::space::S);
        bar.setEdgeInsets(NSEdgeInsets {
            top: 2.0,
            left: 8.0,
            bottom: 2.0,
            right: 6.0,
        });
        for item in [&*status as &NSView, &copy, &save, &fold] {
            bar.addArrangedSubview(item);
        }
        for button in [&copy, &save, &fold] {
            ide_ui_common::util::activate([
                button.widthAnchor().constraintGreaterThanOrEqualToConstant(22.0),
                button.heightAnchor().constraintGreaterThanOrEqualToConstant(22.0),
            ]);
        }
        material_behind(mtm, &bar);
        bar.setHidden(true);
        let ivars = Ivars {
            view,
            shown: RefCell::new(BlocksView::default()),
            cell_width: Cell::new(8.0),
            cell_height: Cell::new(16.0),
            size: Cell::new(NSSize::new(0.0, 0.0)),
            gutter: GutterView::new(mtm, frame.size.height),
            tints: RefCell::new(Vec::new()),
            rule: FillView::new(mtm, Fill::Rule),
            header,
            heading: RefCell::new(String::new()),
            look: RefCell::new(None),
            font: RefCell::new(None),
            bar,
            status,
            status_room,
            copy,
            save,
            fold,
            folded: Cell::new(None),
            chips: RefCell::new(Vec::new()),
            hover: Cell::new(None),
            offer: offer::button(mtm),
            offered: RefCell::new(None),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let ivars = this.ivars();
        set_action(&ivars.copy, &this, sel!(termBlockCopy:));
        set_action(&ivars.save, &this, sel!(termBlockSave:));
        set_action(&ivars.fold, &this, sel!(termBlockFold:));
        this.addSubview(&ivars.gutter);
        this.addSubview(&ivars.rule);
        this.addSubview(&ivars.header);
        this.addSubview(&ivars.bar);
        set_action(&ivars.offer, &this, sel!(termBlockOffer:));
        this.addSubview(&ivars.offer);
        this.track_pointer();
        this
    }

    fn track_pointer(&self) {
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: A tracking area holds its owner weakly, and the overlay owns the area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(self),
                None,
            )
        };
        self.addTrackingArea(&area);
    }

    /// Shows `view` in cells of size `cell`, the header set as `look` says; changes only what differs from what
    /// shows, and with the same blocks at the same size only the header's text, whose running time goes on.
    pub(crate) fn show(&self, view: BlocksView, cell: NSSize, look: &Look) {
        let ivars = self.ivars();
        let size = self.bounds().size;
        let same = ivars.cell_height.get().to_bits() == cell.height.to_bits()
            && ivars.cell_width.get().to_bits() == cell.width.to_bits()
            && ivars.size.get() == size
            && *ivars.shown.borrow() == view;
        if !same {
            ivars.cell_width.set(cell.width);
            ivars.cell_height.set(cell.height);
            ivars.size.set(size);
            *ivars.shown.borrow_mut() = view;
        }
        self.place_header(look);
        if same {
            return;
        }
        self.place_tints();
        self.place_marks();
        self.place_chips();
        self.place_bar();
    }

    fn line_top(&self, line: usize) -> f64 {
        gutter::line_top(line, self.ivars().cell_height.get())
    }

    /// The header's font for `look`, looked up only when its family or size changed.
    fn font(&self, look: &Look) -> Retained<NSFont> {
        let mut cached = self.ivars().font.borrow_mut();
        if let Some((family, size, font)) = cached.as_ref()
            && *family == look.family
            && *size == look.size.to_bits()
        {
            return font.clone();
        }
        let font = NSFont::fontWithName_size(&ns(&look.family), look.size)
            .unwrap_or_else(|| NSFont::monospacedSystemFontOfSize_weight(look.size, 0.0));
        *cached = Some((look.family.clone(), look.size.to_bits(), font.clone()));
        font
    }

    fn place_marks(&self) {
        let ivars = self.ivars();
        let marks = gutter::marks(&ivars.shown.borrow(), ivars.cell_height.get(), ivars.hover.get());
        ivars.gutter.show(marks);
    }

    /// A tint behind each failed block, under the gutter and the header.
    fn place_tints(&self) {
        let ivars = self.ivars();
        let rects = gutter::tints(&ivars.shown.borrow(), ivars.cell_height.get(), self.bounds().size.width);
        let mut tints = ivars.tints.borrow_mut();
        while tints.len() < rects.len() {
            let tint = FillView::new(self.mtm(), Fill::Failed);
            self.addSubview_positioned_relativeTo(&tint, NSWindowOrderingMode::Below, Some(&ivars.gutter));
            tints.push(tint);
        }
        for (at, tint) in tints.iter().enumerate() {
            tint.place(rects.get(at).copied());
        }
    }

    fn line_at(&self, y: f64) -> Option<usize> {
        line_at(y, self.ivars().cell_height.get())
    }

    fn place_header(&self, look: &Look) {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let header = &ivars.header;
        let Some(sticky) = shown.sticky.as_ref() else {
            if !header.isHidden() {
                header.setHidden(true);
            }
            ivars.rule.place(None);
            return;
        };
        let parts = model::status_parts(&sticky.block, std::time::SystemTime::now(), &ide_core::home());
        let text = heading_text(&sticky.heading, &parts);
        if *ivars.heading.borrow() != text {
            header.setStringValue(&ns(&text));
            *ivars.heading.borrow_mut() = text;
        }
        if ivars.look.borrow().as_ref() != Some(look) {
            header.setFont(Some(&self.font(look)));
            header.setTextColor(Some(&super::colour(look.foreground)));
            header.setBackgroundColor(Some(&super::colour(look.background).colorWithAlphaComponent(0.96)));
            *ivars.look.borrow_mut() = Some(look.clone());
        }
        let (frame, rule) = header_frames(self.bounds().size.width, ivars.cell_height.get());
        if header.frame() != frame {
            header.setFrame(frame);
        }
        if header.isHidden() {
            header.setHidden(false);
        }
        ivars.rule.place(Some(rule));
    }

    /// The line `n Zeilen ausgeblendet` at the end of each collapsed block's prompt.
    fn place_chips(&self) {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let mut chips = ivars.chips.borrow_mut();
        let folded: Vec<&ShownBlock> = shown.blocks.iter().filter(|block| block.folded).collect();
        while chips.len() < folded.len() {
            let chip = small_label(self.mtm());
            rounded(&chip, &NSColor::quaternaryLabelColor());
            self.addSubview(&chip);
            chips.push(chip);
        }
        let width = self.bounds().size.width;
        for (at, chip) in chips.iter().enumerate() {
            let Some(block) = folded.get(at) else {
                if !chip.isHidden() {
                    chip.setHidden(true);
                }
                continue;
            };
            let text = chip_text(block.output_lines);
            if chip.stringValue().to_string() != text {
                chip.setStringValue(&ns(&text));
                chip.sizeToFit();
            }
            let line = block.prompt_line.unwrap_or(block.lines.0);
            let origin = chip_origin(width, chip.frame().size, self.line_top(line), ivars.cell_height.get());
            if chip.frame().origin != origin {
                chip.setFrameOrigin(origin);
            }
            if chip.isHidden() {
                chip.setHidden(false);
            }
        }
    }

    fn place_bar(&self) {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let block = ivars
            .hover
            .get()
            .and_then(|id| shown.blocks.iter().find(|block| block.block.id == id))
            .filter(|block| model::gutter(&block.block).is_some());
        let Some(block) = block else {
            if !ivars.bar.isHidden() {
                ivars.bar.setHidden(true);
            }
            return;
        };
        let parts = model::status_parts(&block.block, std::time::SystemTime::now(), &ide_core::home());
        let status = bar_status(parts, block.block.started.map(super::clock));
        if ivars.status.stringValue().to_string() != status {
            ivars.status.setStringValue(&ns(&status));
        }
        let has_output = block.output_lines > 0;
        ivars.copy.setEnabled(has_output);
        ivars.save.setEnabled(has_output);
        if ivars.folded.replace(Some(block.folded)) != Some(block.folded) {
            let (symbol, tip) = fold_look(block.folded);
            if let Some(image) = ide_ui_common::util::symbol(symbol, tip) {
                ivars.fold.setImage(Some(&image));
            }
            ivars.fold.setToolTip(Some(&ns(tip)));
        }
        ivars
            .fold
            .setEnabled(has_output && model::gutter(&block.block) != Some(Gutter::Running));
        let width = self.bounds().size.width;
        let size = self.fit_bar(block, width);
        let header = if shown.sticky.is_some() {
            INSET_Y + ivars.cell_height.get()
        } else {
            0.0
        };
        let line = block.prompt_line.unwrap_or(block.lines.0);
        let frame = bar_frame(width, size, self.line_top(line), header);
        if ivars.bar.frame() != frame {
            ivars.bar.setFrame(frame);
        }
        if ivars.bar.isHidden() {
            ivars.bar.setHidden(false);
        }
    }

    /// The bar's size once its status is cut short or left out where the whole bar would cover the text of the
    /// block's prompt line.
    fn fit_bar(&self, block: &ShownBlock, width: f64) -> NSSize {
        let ivars = self.ivars();
        ivars.status_room.setConstant(UNLIMITED);
        if ivars.status.isHidden() {
            ivars.status.setHidden(false);
        }
        let whole = ivars.bar.fittingSize();
        let room = status_room(block.prompt_line, &block.heading, ivars.cell_width.get(), width);
        match status_fit(room, whole.width, ivars.status.fittingSize().width) {
            StatusFit::Whole => return whole,
            StatusFit::Cut(status) => ivars.status_room.setConstant(status),
            StatusFit::Left => ivars.status.setHidden(true),
        }
        ivars.bar.fittingSize()
    }

    fn hit(&self, point: NSPoint) -> Option<Retained<NSView>> {
        if self.isHidden() {
            return None;
        }
        let ivars = self.ivars();
        // The point is in the terminal view's coordinates; both are flipped and the overlay lies at its origin.
        let origin = self.frame().origin;
        let local = NSPoint::new(point.x - origin.x, point.y - origin.y);
        let inside = |view: &NSView| !view.isHidden() && contains(view.frame(), local);
        if inside(&ivars.bar) {
            return ivars.bar.hitTest(local);
        }
        if inside(&ivars.offer) {
            return ivars.offer.hitTest(local);
        }
        if inside(&ivars.header)
            || (local.x < INSET_X && self.gutter_block(local.y).is_some())
            || self.chip_block(local).is_some()
        {
            return Some(self.retain().into_super());
        }
        None
    }

    /// The folded block whose line `n Zeilen ausgeblendet` is at `local`.
    fn chip_block(&self, local: NSPoint) -> Option<u64> {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let chips = ivars.chips.borrow();
        shown
            .blocks
            .iter()
            .filter(|block| block.folded)
            .zip(chips.iter())
            .find(|(_, chip)| !chip.isHidden() && contains(chip.frame(), local))
            .map(|(block, _)| block.block.id)
    }

    fn gutter_block(&self, y: f64) -> Option<u64> {
        let line = self.line_at(y)?;
        let shown = self.ivars().shown.borrow();
        model::block_at(&shown, line)
            .filter(|block| model::gutter(&block.block).is_some())
            .map(|block| block.block.id)
    }

    /// A click on the header jumps to its command, one in the gutter selects the block there, and one on the line of a
    /// folded block's hidden lines unfolds it.
    fn clicked(&self, event: &NSEvent) {
        let local = self.convertPoint_fromView(event.locationInWindow(), None);
        let ivars = self.ivars();
        if let Some(id) = self.chip_block(local) {
            if let Some(view) = crate::find(ivars.view) {
                view.toggle_block(Some(id));
            }
            return;
        }
        let id = if !ivars.header.isHidden() && contains(ivars.header.frame(), local) {
            ivars.shown.borrow().sticky.as_ref().map(|sticky| sticky.block.id)
        } else {
            self.gutter_block(local.y)
        };
        if let (Some(id), Some(view)) = (id, crate::find(ivars.view)) {
            view.select_block(Some(id));
        }
    }

    fn pointer_at(&self, event: Option<&NSEvent>) {
        let ivars = self.ivars();
        let id = event.and_then(|event| {
            let local = self.convertPoint_fromView(event.locationInWindow(), None);
            let line = self.line_at(local.y)?;
            let shown = ivars.shown.borrow();
            model::block_at(&shown, line).map(|block| block.block.id)
        });
        if ivars.hover.replace(id) != id {
            self.place_bar();
            self.place_marks();
        }
    }

    fn with_hovered<R>(&self, f: impl FnOnce(&crate::TerminalView, u64) -> R) -> Option<R> {
        let id = self.ivars().hover.get()?;
        let view = crate::find(self.ivars().view)?;
        Some(f(&view, id))
    }
}

/// The line at `y` in cells `cell_height` tall; none above the first.
fn line_at(y: f64, cell_height: f64) -> Option<usize> {
    let line = (y - INSET_Y) / cell_height;
    (line >= 0.0).then(|| ide_ui_terminal_render::render::clamp_to(line.floor(), usize::MAX))
}

/// What the header shows: the command's heading, then its status `parts`.
fn heading_text(heading: &str, parts: &[String]) -> String {
    if parts.is_empty() {
        return heading.to_string();
    }
    format!("{heading}   {}", parts.join(" · "))
}

/// The header's frame in an overlay `width` wide over cells `cell_height` tall, and the rule under it.
fn header_frames(width: f64, cell_height: f64) -> (NSRect, NSRect) {
    let height = INSET_Y + cell_height;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new((width - RIGHT).max(0.0), height));
    let rule = NSRect::new(NSPoint::new(0.0, height), NSSize::new(frame.size.width, 1.0));
    (frame, rule)
}

/// The line of a folded block's `lines` hidden lines.
fn chip_text(lines: u64) -> String {
    format!(" {} ", tf("⋯ {} Zeilen ausgeblendet", &[&lines.to_string()]))
}

/// Where a chip of `size` goes at the right of the line whose top is `top`, in an overlay `width` wide.
fn chip_origin(width: f64, size: NSSize, top: f64, cell_height: f64) -> NSPoint {
    NSPoint::new(
        (width - RIGHT - size.width - 4.0).max(0.0),
        top + (cell_height - size.height) / 2.0,
    )
}

/// The bar's status: its `parts` with the time the command `started` at third place.
fn bar_status(mut parts: Vec<String>, started: Option<String>) -> String {
    if let Some(started) = started {
        parts.insert(parts.len().min(2), started);
    }
    parts.join(" · ")
}

/// The fold button's symbol and tooltip for a block that is `folded` or not.
fn fold_look(folded: bool) -> (&'static str, &'static str) {
    if folded {
        ("chevron.down", t("Ausgabe ausklappen"))
    } else {
        ("chevron.up", t("Ausgabe einklappen"))
    }
}

/// The room the bar has at the right of a block's `prompt_line` in an overlay `width` wide, past the `heading` typed
/// there in cells `cell_width` wide; the whole width where the prompt line is out of sight.
fn status_room(prompt_line: Option<usize>, heading: &str, cell_width: f64, width: f64) -> f64 {
    if prompt_line.is_none() {
        return width;
    }
    let text = INSET_X + heading.chars().count() as f64 * cell_width;
    width - RIGHT - text - cell_width
}

/// The bar's frame for `size` at the right of the line whose top is `top`, below a header reaching to `header`.
fn bar_frame(width: f64, size: NSSize, top: f64, header: f64) -> NSRect {
    NSRect::new(
        NSPoint::new((width - RIGHT - size.width).max(0.0), top.max(header + 2.0)),
        size,
    )
}

/// How the bar's status fits beside the text of a prompt line.
#[derive(Debug, Clone, Copy, PartialEq)]
enum StatusFit {
    Whole,
    /// Cut short to this width.
    Cut(f64),
    /// Left out, the bar showing only its buttons.
    Left,
}

/// How the status, `status` wide in a bar `bar` wide, fits into `room`.
fn status_fit(room: f64, bar: f64, status: f64) -> StatusFit {
    if bar <= room {
        return StatusFit::Whole;
    }
    let left = room - (bar - status);
    if left >= MIN_STATUS {
        StatusFit::Cut(left)
    } else {
        StatusFit::Left
    }
}

mod offer;
#[cfg(test)]
mod tests;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
