//! The sheet over a reply the central workspace wrote: the user reads and changes it and opens it in its app, or throws
//! it away. Nothing here sends it.

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

use std::cell::OnceCell;

use block2::RcBlock;
use ide_mac_sources::draft::{LONGEST, MessageDraft};
use ide_mac_sources::settings::Call;
use ide_mac_sources::words::app_name;
use ide_ui_common::style::{self, space, symbol};
use ide_ui_common::util::{fixed_size, guarded, hide_from_voiceover, ns, symbol_at};
use ide_ui_common::{build, paint, scale};
use ide_ui_settings::form;
use ide_ui_settings::form::sheet::{self as frame, INSET, WIDTH};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBorderType, NSFont, NSImageView, NSModalResponse, NSScrollView,
    NSStackView, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::host::host;

const TEXT_HEIGHT: f64 = 130.0;

/// Shows `draft` in a sheet of `parent`.
pub fn show_draft(parent: &NSWindow, draft: MessageDraft) {
    let sheet = DraftSheet::new(parent.mtm(), draft);
    let Some(fields) = sheet.ivars().fields.get() else {
        return;
    };
    let kept = sheet.clone();
    // AppKit drops the block once the sheet has ended, and the sheet with it.
    let ended = RcBlock::new(move |_: NSModalResponse| {
        guarded((), || {
            let _ = &kept;
        });
    });
    parent.beginSheet_completionHandler(&fields.window, Some(&ended));
    fields.window.makeFirstResponder(Some(&fields.text));
}

pub(crate) struct Ivars {
    draft: MessageDraft,
    fields: OnceCell<Fields>,
}

struct Fields {
    window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    text: Retained<NSTextView>,
    problem: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `DraftSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEMessageDraftSheet"]
    #[ivars = Ivars]
    pub(crate) struct DraftSheet;

    unsafe impl NSObjectProtocol for DraftSheet {}

    impl DraftSheet {
        #[unsafe(method(ideDraftOpen:))]
        fn open_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open());
        }

        #[unsafe(method(ideDraftDrop:))]
        fn drop_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.done());
        }

        #[unsafe(method(ideDraftCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.end());
        }
    }
);

impl DraftSheet {
    fn new(mtm: MainThreadMarker, draft: MessageDraft) -> Retained<DraftSheet> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            draft,
            fields: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<DraftSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().fields.set(Fields::new(&sheet));
        sheet
    }

    fn open(&self) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let text = fields.text.string().to_string();
        let why = if text.trim().is_empty() {
            Some(t("Der Entwurf ist leer.").to_owned())
        } else if text.chars().count() > LONGEST {
            Some(tf("Der Entwurf hat mehr als {} Zeichen.", &[&LONGEST.to_string()]))
        } else {
            host().open_draft(&ivars.draft, &text).err().map(|why| why.0)
        };
        let Some(why) = why else { return self.done() };
        fields.problem.setStringValue(&ns(&why));
        fields.problem.setHidden(false);
        frame::fit(&fields.window, &fields.content);
        ide_ui_common::panel::announce(self.mtm(), &why);
    }

    /// Takes the draft off the server's list and ends the sheet.
    fn done(&self) {
        let draft = self.ivars().draft.id.clone();
        host().ask(Call::DropDraft { draft }, Box::new(|_| crate::changed()));
        self.end();
    }

    fn end(&self) {
        // Ending the sheet lets go of it.
        let me = self.retain();
        if let Some(fields) = me.ivars().fields.get() {
            frame::end(&fields.window);
        }
    }
}

impl Fields {
    fn new(sheet: &DraftSheet) -> Fields {
        let mtm = sheet.mtm();
        let draft = &sheet.ivars().draft;
        let words = tf("Antwort an {}", &[&draft.to]);
        let heading = build::wrapping(mtm, &words);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        heading.setPreferredMaxLayoutWidth(WIDTH);
        let (scroll, text) = text_view(mtm, &draft.text, &words);
        let app = app_name(draft.app);
        let mut hint = tf(
            "Der Text öffnet sich in „{}“. Gesendet wird er erst, wenn du ihn dort abschickst.",
            &[app],
        );
        if draft.address.is_none() {
            hint = format!("{hint} {}", t("Wähle dort die Gruppe aus, an die er geht."));
        }
        let note = form::note_field(mtm, &hint, WIDTH);
        let problem = form::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let discard = build::button(mtm, t("Verwerfen"), sheet, sel!(ideDraftDrop:));
        let cancel = build::button(mtm, t("Abbrechen"), sheet, sel!(ideDraftCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let open = build::button(mtm, &tf("In {} öffnen", &[app]), sheet, sel!(ideDraftOpen:));
        open.setKeyEquivalent(&ns("\r"));
        let buttons = build::row(mtm, space::M, &[&discard, &build::spacer(mtm), &cancel, &open]);
        build::fixed_width(&buttons, WIDTH);
        let written = written_by(mtm);
        let content = build::column(
            mtm,
            space::SECTION,
            &[&heading, &written, &scroll, &note, &problem, &buttons],
        );
        scale::set_room_after(&content, space::S, &heading);
        scale::set_room_after(&content, space::S, &scroll);
        content.setEdgeInsets(build::even_insets(INSET));
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = frame::window(mtm);
        window.setTitle(&ns(&words));
        window.setContentView(Some(&content));
        scale::follow(&content);
        frame::fit(&window, &content);
        Fields {
            window,
            content,
            text,
            problem,
        }
    }
}

/// The mark that a model wrote the text, as symbol and words.
fn written_by(mtm: MainThreadMarker) -> Retained<NSView> {
    let words = t("Von KI geschrieben");
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at("sparkles", words, symbol::SMALL).as_deref());
    image.setContentTintColor(Some(&paint::icon_muted()));
    hide_from_voiceover(&image);
    let label = ide_ui_common::util::label(mtm, words);
    label.setTextColor(Some(&paint::text_muted()));
    build::row(mtm, space::S, &[&image, &label]).into_super()
}

fn text_view(mtm: MainThreadMarker, text: &str, label: &str) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, TEXT_HEIGHT));
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setMinSize(NSSize::new(0.0, TEXT_HEIGHT));
    view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    view.setVerticallyResizable(true);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setRichText(false);
    view.setAllowsUndo(true);
    view.setTextContainerInset(NSSize::new(4.0, 6.0));
    view.setFont(Some(&NSFont::systemFontOfSize(style::BODY)));
    view.setString(&ns(text));
    view.setAccessibilityLabel(Some(&ns(label)));
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(&view));
    fixed_size(&scroll, WIDTH, TEXT_HEIGHT);
    (scroll, view)
}
