//! The sheet that sets up a model the server asks by itself, or changes one.

use std::cell::{Cell, OnceCell, RefCell};

use ide_agent::ProviderKind;
use ide_connectors::wire::ServerModel;
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{guarded, ns, set_label};
use ide_ui_common::{build, scale};
use ide_ui_settings::form;
use ide_ui_settings::form::sheet::{self as frame, FIELD, INSET, WIDTH};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSControlTextEditingDelegate, NSFont, NSGridView, NSPopUpButton, NSProgressIndicator,
    NSSecureTextField, NSStackView, NSTextField, NSTextFieldDelegate, NSWindow,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSUUID};
use splat_i18n::t;

use super::ConnectorsPage;
use super::sheet::fields::field;
use crate::host::{Answer, host};
use crate::models::{Draft, Field, kind_name};

/// The row of the key, which a local model has not.
const KEY_ROW: isize = 4;

pub(super) struct Ivars {
    page: Weak<ConnectorsPage>,
    server: Option<String>,
    id: String,
    /// The model as the server has it; none for a new one.
    kept: Option<ServerModel>,
    draft: RefCell<Draft>,
    fields: OnceCell<Fields>,
    asks: Cell<bool>,
}

struct Fields {
    window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    note: Retained<NSTextField>,
    grid: Retained<NSGridView>,
    kind: Retained<NSPopUpButton>,
    name: Retained<NSTextField>,
    address: Retained<NSTextField>,
    model: Retained<NSTextField>,
    key: Retained<NSSecureTextField>,
    problem: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    save: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ModelSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerModelSheet"]
    #[ivars = Ivars]
    pub(super) struct ModelSheet;

    unsafe impl NSObjectProtocol for ModelSheet {}

    unsafe impl NSControlTextEditingDelegate for ModelSheet {
        #[unsafe(method(controlTextDidChange:))]
        fn address_changed(&self, _notification: &NSNotification) {
            guarded((), || {
                self.take_in();
                self.show(None);
            });
        }
    }

    unsafe impl NSTextFieldDelegate for ModelSheet {}

    impl ModelSheet {
        #[unsafe(method(ideModelSheetKind:))]
        fn kind_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let kind = form::chosen(sender).and_then(|place| ProviderKind::ALL.get(place));
                if let Some(kind) = kind {
                    self.take_in();
                    self.ivars().draft.borrow_mut().turn_to(*kind);
                    self.fill();
                    self.show(None);
                }
            });
        }

        #[unsafe(method(ideModelSheetSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // Ending the sheet lets go of it.
                let me = self.retain();
                me.save();
            });
        }

        #[unsafe(method(ideModelSheetCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let me = self.retain();
                me.end(None);
            });
        }
    }
);

impl ModelSheet {
    pub(super) fn new(
        page: &ConnectorsPage,
        server: Option<String>,
        kept: Option<ServerModel>,
    ) -> Retained<ModelSheet> {
        let draft = kept
            .as_ref()
            .map_or_else(|| Draft::new(ProviderKind::Anthropic), Draft::of);
        let id = kept
            .as_ref()
            .map_or_else(|| NSUUID::UUID().UUIDString().to_string(), |model| model.id.clone());
        let this = Self::alloc(page.mtm()).set_ivars(Ivars {
            page: Weak::from(page),
            server,
            id,
            kept,
            draft: RefCell::new(draft),
            fields: OnceCell::new(),
            asks: Cell::new(false),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<ModelSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().fields.set(Fields::new(&sheet));
        sheet.fill();
        sheet.show(None);
        sheet
    }

    pub(super) fn begin(&self, parent: &NSWindow) {
        if let Some(fields) = self.ivars().fields.get() {
            parent.beginSheet_completionHandler(&fields.window, None);
        }
    }

    fn end(&self, kept: Option<Vec<ServerModel>>) {
        if let Some(fields) = self.ivars().fields.get() {
            frame::end(&fields.window);
        }
        if let Some(page) = self.ivars().page.load() {
            page.model_sheet_ended(kept.map(|models| (self.ivars().id.clone(), models)));
        }
    }

    fn fill(&self) {
        let draft = self.ivars().draft.borrow();
        if let Some(fields) = self.ivars().fields.get() {
            fields.name.setStringValue(&ns(&draft.name));
            fields.address.setStringValue(&ns(&draft.address));
            fields.model.setStringValue(&ns(&draft.model));
        }
    }

    fn take_in(&self) {
        let mut draft = self.ivars().draft.borrow_mut();
        if let Some(fields) = self.ivars().fields.get() {
            draft.name = fields.name.stringValue().to_string();
            draft.address = fields.address.stringValue().to_string();
            draft.model = fields.model.stringValue().to_string();
            draft.key = fields.key.stringValue().to_string();
        }
    }

    /// Shows the sheet as it is now, with what is wrong.
    fn show(&self, problem: Option<&str>) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let draft = ivars.draft.borrow();
        let asks = ivars.asks.get();
        fields.note.setStringValue(&ns(&draft.recipient()));
        fields.grid.rowAtIndex(KEY_ROW).setHidden(!draft.kind.takes_key());
        let hint = if draft.keeps_key(ivars.kept.as_ref()) {
            t("Leer lassen, um ihn zu behalten")
        } else {
            t("Bleibt auf dem Server")
        };
        fields.key.setPlaceholderString(Some(&ns(hint)));
        fields.kind.setEnabled(!asks);
        let typed: [&NSTextField; 4] = [&fields.name, &fields.address, &fields.model, &fields.key];
        for field in typed {
            field.setEnabled(!asks);
        }
        fields.save.setEnabled(!asks);
        build::spin(&fields.spinner, asks);
        fields.problem.setStringValue(&ns(problem.unwrap_or_default()));
        fields.problem.setHidden(problem.is_none());
        frame::fit(&fields.window, &fields.content);
        if let Some(why) = problem {
            ide_ui_common::panel::announce(self.mtm(), why);
        }
    }

    fn save(&self) {
        let ivars = self.ivars();
        if ivars.asks.get() {
            return;
        }
        self.take_in();
        let call = ivars.draft.borrow().call(&ivars.id, ivars.kept.as_ref());
        let call = match call {
            Ok(call) => call,
            Err((field, why)) => {
                self.show(Some(why));
                return self.focus(field);
            }
        };
        ivars.asks.set(true);
        self.show(None);
        let me = Weak::from(self);
        let then = move |answer| {
            // Without the sheet the user gave up; what was kept all the same shows in the list.
            let Some(me) = me.load() else { return };
            me.ivars().asks.set(false);
            match answer {
                Ok(Answer::Models(models)) => me.end(Some(models.models)),
                Ok(_) => me.show(Some(t("Der Server hat etwas anderes geantwortet als erwartet."))),
                Err(ide_core::explain::Explained(why)) => me.show(Some(&why)),
            }
        };
        host().ask(ivars.server.as_deref(), call, Box::new(then));
    }

    fn focus(&self, field: Field) {
        let Some(fields) = self.ivars().fields.get() else {
            return;
        };
        let field: &NSTextField = match field {
            Field::Address => &fields.address,
            Field::Model => &fields.model,
            Field::Key => &fields.key,
        };
        fields.window.makeFirstResponder(Some(field));
    }
}

impl Fields {
    fn new(sheet: &ModelSheet) -> Fields {
        let mtm = sheet.mtm();
        let words = if sheet.ivars().kept.is_some() {
            t("Modell bearbeiten")
        } else {
            t("Modell hinzufügen")
        };
        let heading = build::wrapping(mtm, words);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        let note = form::note_field(mtm, "", WIDTH);
        let chosen = sheet.ivars().draft.borrow().kind;
        let kinds = ProviderKind::ALL;
        let kind = form::popup(
            mtm,
            (sheet, sel!(ideModelSheetKind:)),
            kinds.map(kind_name),
            kinds.iter().position(|kind| *kind == chosen).unwrap_or(0),
        );
        set_label(&kind, Some(t("Art")));
        let name = field(mtm, "", t("Name in der Liste"), t("Name"));
        let address = field(mtm, "", "https://", t("Adresse"));
        // SAFETY: The sheet keeps the field, and the field its delegate as a zeroing weak reference.
        unsafe { address.setDelegate(Some(ProtocolObject::from_ref(sheet))) };
        let model = field(mtm, "", t("Wie der Dienst es nennt"), t("Modell"));
        let key = NSSecureTextField::new(mtm);
        set_label(&key, Some(t("Schlüssel")));
        build::fixed_width(&key, FIELD);
        let grid = frame::grid(mtm);
        frame::add_line(&grid, t("Art"), &kind);
        frame::add_line(&grid, t("Name"), &name);
        frame::add_line(&grid, t("Adresse"), &address);
        frame::add_line(&grid, t("Modell"), &model);
        frame::add_line(&grid, t("Schlüssel"), &key);
        let place = form::note_field(
            mtm,
            t("Die Adresse gilt vom Server aus: localhost ist der Server selbst."),
            WIDTH,
        );
        let problem = form::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let spinner = build::spinner(mtm, NSControlSize::Small);
        let cancel = build::button(mtm, t("Abbrechen"), sheet, sel!(ideModelSheetCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let save = build::button(mtm, t("Sichern"), sheet, sel!(ideModelSheetSave:));
        save.setKeyEquivalent(&ns("\r"));
        let buttons = build::row(mtm, space::M, &[&build::spacer(mtm), &spinner, &cancel, &save]);
        build::fixed_width(&buttons, WIDTH);
        let content = build::column(
            mtm,
            space::SECTION,
            &[&heading, &note, &grid, &place, &problem, &buttons],
        );
        scale::set_room_after(&content, space::S, &heading);
        content.setEdgeInsets(build::even_insets(INSET));
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = frame::window(mtm);
        window.setTitle(&ns(words));
        window.setContentView(Some(&content));
        scale::follow(&content);
        Fields {
            window,
            content,
            note,
            grid,
            kind,
            name,
            address,
            model,
            key,
            problem,
            spinner,
            save,
        }
    }
}
