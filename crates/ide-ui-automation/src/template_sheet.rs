//! The sheet that begins an automation with a template: what each does, what it needs and how much a run asks for.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use ide_automations::templates::{ALL, Template};
use ide_core::explain::Explained;
use ide_ui_common::style::{self, space, symbol};
use ide_ui_common::util::{guarded, hide_from_voiceover, label, ns, set_label, symbol_at};
use ide_ui_common::{build, paint, scale};
use ide_ui_settings::form::sheet::{self as frame, INSET, WIDTH};
use ide_ui_settings::form::{self as page};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSFont, NSImageView, NSProgressIndicator, NSStackView, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSObjectNSDelayedPerforming, NSObjectProtocol};
use splat_i18n::t;

use crate::host::{Place, host, read_services};
use crate::needs::{Need, needs};
use crate::services::Services;

/// How often the sheet looks whether the user connected something in the settings.
const AGAIN: Duration = Duration::from_secs(3);

type Then = Box<dyn FnOnce(Option<&'static Template>)>;

pub(crate) struct Ivars {
    place: Place,
    project: Option<PathBuf>,
    template: Cell<&'static Template>,
    services: RefCell<Option<Services>>,
    /// What the list of needs was drawn from, so the same again leaves its buttons as they are.
    drawn: RefCell<Option<Vec<Need>>>,
    then: Cell<Option<Then>>,
    fields: OnceCell<Fields>,
}

struct Fields {
    window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    about: Retained<NSTextField>,
    needs: Retained<NSStackView>,
    sends: Retained<NSTextField>,
    extent: Retained<NSTextField>,
    problem: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `TemplateSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAutomationTemplateSheet"]
    #[ivars = Ivars]
    pub(crate) struct TemplateSheet;

    unsafe impl NSObjectProtocol for TemplateSheet {}

    impl TemplateSheet {
        #[unsafe(method(ideTemplateChoose:))]
        fn choose_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(template) = page::chosen(sender).and_then(|place| ALL.get(place)) {
                    self.turn_to(template);
                }
            });
        }

        #[unsafe(method(ideTemplateConnect:))]
        fn connect_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_services(self.ivars().place.server.as_deref()));
        }

        #[unsafe(method(ideTemplateCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.end(None));
        }

        #[unsafe(method(ideTemplateGo:))]
        fn go_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.end(Some(self.ivars().template.get())));
        }

        #[unsafe(method(ideTemplateAgain))]
        fn again_action(&self) {
            guarded((), || self.read());
        }
    }
);

impl TemplateSheet {
    /// Shows the sheet on `window`; `then` hears the template the user goes on with, or none.
    pub(crate) fn begin(
        window: &NSWindow,
        place: Place,
        then: impl FnOnce(Option<&'static Template>) + 'static,
    ) -> Retained<TemplateSheet> {
        let mtm = window.mtm();
        let ivars = Ivars {
            project: host().project(&place),
            place,
            template: Cell::new(&ALL[0]),
            services: RefCell::default(),
            drawn: RefCell::default(),
            then: Cell::new(Some(Box::new(then))),
            fields: OnceCell::new(),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<TemplateSheet> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(ivars)), init] };
        let fields = Fields::new(&sheet);
        build::spin(&fields.spinner, true);
        let shown = fields.window.clone();
        let _ = sheet.ivars().fields.set(fields);
        sheet.draw();
        window.beginSheet_completionHandler(&shown, None);
        sheet.read();
        sheet
    }

    pub(crate) fn turn_to(&self, template: &'static Template) {
        self.ivars().template.set(template);
        self.draw();
    }

    fn read(&self) {
        self.stop();
        let object: &NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideTemplateAgain), None, AGAIN.as_secs_f64()) };
        let me = Weak::from(self);
        let came = move |answer: Result<Services, Explained>| {
            if let Some(me) = me.load() {
                me.came(answer);
            }
        };
        read_services(self.ivars().place.clone(), Vec::new(), Box::new(came));
    }

    /// Looks no more for what the user connected.
    fn stop(&self) {
        let object: &NSObject = self;
        // SAFETY: Cancels only this sheet's own wait, whose selector takes no argument.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(object, sel!(ideTemplateAgain), None);
        }
    }

    fn came(&self, answer: Result<Services, Explained>) {
        let Some(fields) = self.ivars().fields.get() else {
            return;
        };
        build::spin(&fields.spinner, false);
        match answer {
            Ok(services) => {
                *self.ivars().services.borrow_mut() = Some(services);
                fields.problem.setHidden(true);
            }
            Err(why) => {
                fields.problem.setStringValue(&ns(&why.0));
                fields.problem.setHidden(false);
            }
        }
        self.draw();
    }

    /// Shows what the chosen template does and needs.
    fn draw(&self) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let template = ivars.template.get();
        fields.about.setStringValue(&ns(template.about()));
        fields.extent.setStringValue(&ns(template.extent()));
        fields.sends.setHidden(!template.sends);
        let needs =
            (ivars.services.borrow().as_ref()).map(|services| needs(template, services, ivars.project.as_deref()));
        if fields.needs.arrangedSubviews().is_empty() || *ivars.drawn.borrow() != needs {
            for old in fields.needs.arrangedSubviews().iter() {
                old.removeFromSuperview();
            }
            match &needs {
                Some(needs) => {
                    for need in needs {
                        fields.needs.addArrangedSubview(&self.row(need));
                    }
                }
                None => fields
                    .needs
                    .addArrangedSubview(&page::note_field(self.mtm(), t("Lädt …"), WIDTH)),
            }
            *ivars.drawn.borrow_mut() = needs;
        }
        frame::fit(&fields.window, &fields.content);
        fields.window.recalculateKeyViewLoop();
    }

    fn row(&self, need: &Need) -> Retained<NSStackView> {
        let mtm = self.mtm();
        let (name, colour) = if need.is_there {
            ("checkmark.circle.fill", paint::green())
        } else {
            ("circle.dashed", paint::icon_muted())
        };
        let sign = NSImageView::new(mtm);
        sign.setImage(symbol_at(name, "", symbol::LARGE).as_deref());
        sign.setContentTintColor(Some(&colour));
        hide_from_voiceover(&sign);
        let button = (!need.is_there).then(|| {
            let title = if need.is_model {
                t("Einrichten …")
            } else {
                t("Verbinden …")
            };
            let button = build::push_button(mtm, title, self, sel!(ideTemplateConnect:));
            set_label(&button, Some(&format!("{title}, {}", need.what)));
            build::hug(&button);
            button
        });
        let taken = button
            .as_ref()
            .map_or(0.0, |button| button.fittingSize().width + space::M);
        let room = WIDTH - 32.0 - taken;
        let title = build::wrapping(mtm, need.what);
        title.setPreferredMaxLayoutWidth(room);
        let detail = page::note_field(mtm, &need.detail, room);
        let texts = build::column(mtm, space::XXS, &[&title, &detail]);
        let row = build::row(mtm, space::M, &[&sign, &texts, &build::spacer(mtm)]);
        if let Some(button) = &button {
            row.addArrangedSubview(button);
        }
        build::fixed_width(&row, WIDTH);
        row
    }

    fn end(&self, template: Option<&'static Template>) {
        // Who hears it lets go of the sheet.
        let _kept = self.retain();
        self.stop();
        if let Some(fields) = self.ivars().fields.get() {
            frame::end(&fields.window);
        }
        if let Some(then) = self.ivars().then.take() {
            then(template);
        }
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().fields.get().map(|fields| fields.window.clone())
    }

    /// Whether the sheet knows what the server has.
    #[cfg(feature = "selftest")]
    pub(crate) fn is_read(&self) -> bool {
        self.ivars().services.borrow().is_some()
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn go_on(&self) {
        self.end(Some(self.ivars().template.get()));
    }
}

fn buttons(sheet: &TemplateSheet, spinner: &NSProgressIndicator) -> Retained<NSStackView> {
    let mtm = sheet.mtm();
    let cancel: Retained<NSButton> = build::button(mtm, t("Abbrechen"), sheet, sel!(ideTemplateCancel:));
    cancel.setKeyEquivalent(&ns("\u{1b}"));
    let go = build::button(mtm, t("Weiter"), sheet, sel!(ideTemplateGo:));
    go.setKeyEquivalent(&ns("\r"));
    let buttons = build::row(mtm, space::M, &[&build::spacer(mtm), spinner, &cancel, &go]);
    build::fixed_width(&buttons, WIDTH);
    buttons
}

impl Fields {
    fn new(sheet: &TemplateSheet) -> Fields {
        let mtm = sheet.mtm();
        let words = t("Neue Automation aus Vorlage");
        let heading = build::wrapping(mtm, words);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        let names = ALL.iter().map(Template::name);
        let choice = page::popup(mtm, (sheet, sel!(ideTemplateChoose:)), names, 0);
        set_label(&choice, Some(t("Vorlage")));
        build::fixed_width(&choice, WIDTH);
        let about = build::wrapping(mtm, "");
        about.setPreferredMaxLayoutWidth(WIDTH);
        let needs = build::column(mtm, space::L, &[]);
        let sends = page::note_field(
            mtm,
            t("Auf Wunsch schickt ein Schritt den Bericht danach an einen deiner Dienste."),
            WIDTH,
        );
        let extent = page::note_field(mtm, "", WIDTH);
        let off = page::note_field(
            mtm,
            t("Danach wählst du Quellen und Modell. Die Automation bleibt aus, bis du sie einschaltest."),
            WIDTH,
        );
        let problem = page::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let spinner = build::spinner(mtm, NSControlSize::Small);
        let buttons = buttons(sheet, &spinner);
        let (needed, much) = (part(mtm, t("Was sie braucht")), part(mtm, t("Umfang eines Laufs")));
        let content = build::column(
            mtm,
            space::SECTION,
            &[
                &heading, &choice, &about, &needed, &needs, &sends, &much, &extent, &off, &problem, &buttons,
            ],
        );
        for title in [&needed, &much] {
            scale::set_room_after(&content, space::S, title);
        }
        content.setEdgeInsets(build::even_insets(INSET));
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = frame::window(mtm);
        window.setTitle(&ns(words));
        window.setContentView(Some(&content));
        scale::follow(&content);
        Fields {
            window,
            content,
            about,
            needs,
            sends,
            extent,
            problem,
            spinner,
        }
    }
}

/// The title of a part of the sheet.
fn part(mtm: MainThreadMarker, title: &str) -> Retained<NSView> {
    page::heading_of(&label(mtm, title))
}
