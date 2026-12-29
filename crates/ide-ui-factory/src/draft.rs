//! The tab of an order before it starts (E219): title and a large description with its files, the criteria as a list
//! that grows by "+", and beside them the course with the chain of agents that will run it (E220), the options in
//! everyday words, what keeps it back, "Starten" and "Verwerfen". Every change is kept, so the draft comes back after a
//! restart; once its order starts, the tab gives way to the order's tab.

use std::cell::{OnceCell, RefCell};

use ide_factory::options::Flow;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::scale;
use ide_ui_common::ui_size::{self, scaled};
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::workspace_host::{TabId, Tabs};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSControlTextEditingDelegate, NSLayoutConstraint, NSLayoutConstraintOrientation, NSPopUpButton,
    NSStackView, NSTextField, NSTextFieldDelegate, NSView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSSize};
use splat_i18n::{t, tf};

use crate::host::host;
use crate::model::draft::{Draft, DraftContext, Prefill};
use crate::target::Target;
use crate::ui;
use ide_ui_common::style::space;

mod field;
mod services;
mod services_sheet;
mod setup;
mod side;

/// How wide the side column with course and options is where the tab has room.
const SIDE: f64 = 380.0;

/// The narrowest the side column and the description's column get; below that the window grows.
const NARROWEST: f64 = 300.0;

/// The key of the tab of the draft `id`, which the window finds it by and the layout keeps.
pub(crate) fn tab_key(id: &str) -> String {
    format!("draft:{id}")
}

pub(crate) fn draft_of_key(key: &str) -> Option<&str> {
    key.strip_prefix("draft:")
}

pub(crate) struct DraftIvars {
    target: Target,
    id: String,
    tab: std::cell::Cell<Option<TabId>>,
    draft: RefCell<Draft>,
    cx: RefCell<DraftContext>,
    /// What kept the last start back, until the user changes something.
    refused: RefCell<Vec<String>>,
    /// Its start is on its way, so the draft going is its order starting, not a discard elsewhere.
    starting: std::cell::Cell<bool>,
    /// Whether the folder's list held the draft once. A folder that was still loading keeps nothing, so a draft missing
    /// there is only gone when it was there before.
    listed: std::cell::Cell<bool>,
    services: services::Known,
    ui: OnceCell<DraftUi>,
}

struct DraftUi {
    title: Retained<NSTextField>,
    description: field::Description,
    criteria: Retained<NSStackView>,
    criteria_title: Retained<NSTextField>,
    side: side::Side,
    setup: setup::SetupView,
    side_width: Retained<NSLayoutConstraint>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `DraftTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFactoryDraftTab"]
    #[ivars = DraftIvars]
    pub(crate) struct DraftTab;

    unsafe impl NSObjectProtocol for DraftTab {}

    unsafe impl NSControlTextEditingDelegate for DraftTab {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            guarded((), || self.changed());
        }
    }

    unsafe impl NSTextFieldDelegate for DraftTab {}

    impl DraftTab {
        #[unsafe(method(ideFactoryDraftChanged:))]
        fn changed_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.changed());
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || self.fit());
        }

        #[unsafe(method(ideFactoryDraftFlow:))]
        fn flow_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let flow = match build::tag_of(sender) {
                    1 => Flow::Direct,
                    2 => Flow::Single,
                    _ => Flow::Planned,
                };
                self.ivars().draft.borrow_mut().set_flow(flow);
                self.changed();
            });
        }

        #[unsafe(method(ideFactoryDraftAddCriterion:))]
        fn add_criterion_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let field = self.add_criterion("");
                if let Some(window) = self.window() {
                    window.makeFirstResponder(Some(&field));
                }
                self.changed();
            });
        }

        #[unsafe(method(ideFactoryDraftRemoveCriterion:))]
        fn remove_criterion_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                // SAFETY: Reading a view's superview has no requirements beyond the main thread the action runs on.
                let row = sender
                    .and_then(|s| s.downcast_ref::<NSView>())
                    .and_then(|button| unsafe { button.superview() });
                if let Some(row) = row {
                    self.ui().criteria.removeArrangedSubview(&row);
                    row.removeFromSuperview();
                    self.changed();
                }
            });
        }

        #[unsafe(method(ideFactoryDraftAttach:))]
        fn attach_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ui().description.attach());
        }

        #[unsafe(method(ideFactoryDraftServices:))]
        fn services_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.choose_services());
        }

        #[unsafe(method(ideFactoryDraftSetupChanged:))]
        fn setup_changed_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.changed());
        }

        #[unsafe(method(ideFactoryDraftTrial:))]
        fn trial_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.changed();
                host().factory(self.root()).try_setup();
                self.show_state();
            });
        }

        #[unsafe(method(ideFactoryDraftConfirmSetup:))]
        fn confirm_setup_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.changed();
                host().factory(self.root()).confirm_setup();
            });
        }

        #[unsafe(method(ideFactoryDraftStart:))]
        fn start_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.start());
        }

        #[unsafe(method(ideFactoryDraftDiscard:))]
        fn discard_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.discard());
        }
    }
);

/// Opens a new draft in `target`'s window, filled in from an issue where `prefill` says, once the factory gave it an
/// id.
pub(crate) fn new(target: &Target, prefill: Option<Prefill>) {
    let then = crate::actions::under_way(target, move |target, id: Option<String>| {
        let Some(id) = id else {
            return crate::actions::tell(target, t("Der Server ist nicht erreichbar."));
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let draft = match &prefill {
            Some(prefill) => Draft::prefilled(&id, now, prefill),
            None => Draft::new(&id, now),
        };
        host().factory(target.root()).save_draft(draft.clone());
        target.show_draft(draft);
    });
    host().factory(target.root()).new_draft_id(then);
}

/// Opens the tab of the draft `id` in `target`'s window, or brings it to the front; whether it shows. A draft that is
/// gone, started or discarded meanwhile, or not read yet, opens nothing.
pub(crate) fn open(target: &Target, id: &str) -> bool {
    if target.window().select_tab(&tab_key(id)) {
        return true;
    }
    match (host().factory(target.root()).drafts().unwrap_or_default().into_iter()).find(|d| d.id() == id) {
        Some(draft) => target.show_draft(draft),
        None => false,
    }
}

impl DraftTab {
    pub(crate) fn opened_as(&self, id: TabId) {
        self.ivars().tab.set(Some(id));
    }

    pub(crate) fn focus_title(&self) {
        let title = &self.ui().title;
        title.window().map(|w| w.makeFirstResponder(Some(title)));
    }

    pub(crate) fn new(mtm: MainThreadMarker, target: Target, draft: Draft) -> Retained<DraftTab> {
        let cx = host().factory(target.root()).draft_context();
        let ivars = DraftIvars {
            target,
            id: draft.id().to_string(),
            tab: std::cell::Cell::new(None),
            draft: RefCell::new(draft),
            cx: RefCell::new(cx),
            refused: RefCell::new(Vec::new()),
            starting: std::cell::Cell::new(false),
            listed: std::cell::Cell::new(false),
            services: services::Known::default(),
            ui: OnceCell::new(),
        };
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let tab: Retained<DraftTab> = unsafe { msg_send![super(DraftTab::alloc(mtm).set_ivars(ivars)), init] };
        let _ = tab.ivars().ui.set(tab.build(mtm));
        tab.fill();
        tab.note_listed();
        tab.show_state();
        ui::fit_after_change(&tab, DraftTab::fit);
        tab
    }

    fn build(&self, mtm: MainThreadMarker) -> DraftUi {
        let me: &AnyObject = self.as_ref();
        let title = crate::actions::line_field(mtm, "", t("Titel"));
        ui_size::set_font(&title, &ide_ui_common::style::bold(ide_ui_common::style::HEADING));
        // SAFETY: The field holds its delegate weakly; the tab outlives its own views.
        unsafe { title.setDelegate(Some(ProtocolObject::from_ref(self))) };
        let description = field::Description::new(mtm, self);
        let attach = ui::button(
            mtm,
            t("Dateien oder Bilder anhängen"),
            me,
            sel!(ideFactoryDraftAttach:),
            0,
        );
        attach.setImage(ide_ui_common::util::symbol("paperclip", "").as_deref());
        attach.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
        let criteria = ui::column(mtm, space::XS);
        let add = ui::button(mtm, "+", me, sel!(ideFactoryDraftAddCriterion:), 0);
        ide_ui_common::util::set_label(&add, Some(t("Kriterium hinzufügen")));
        let heading = ui::row(mtm, space::S);
        let criteria_title = ui::subheading(mtm, t("Kriterien"));
        heading.addArrangedSubview(&criteria_title);
        heading.addArrangedSubview(&add);
        let setup = setup::SetupView::new(mtm, self);
        let main = ui::column(mtm, space::M);
        for view in [
            &*setup.column as &NSView,
            &title,
            description.view(),
            &attach,
            &heading,
            &criteria,
        ] {
            main.addArrangedSubview(view);
        }
        main.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
        scale::set_room_after(&main, space::S, description.view());
        scale::set_room_after(&main, space::GROUP, &attach);
        scale::set_room_after(&main, space::XS, &heading);
        description
            .view()
            .setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        main.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let side = side::Side::new(mtm, me, self.ivars().draft.borrow().issue());
        let columns = ui::row(mtm, space::GROUP);
        columns.setAlignment(objc2_app_kit::NSLayoutAttribute::Top);
        columns.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
        let insets = build::insets(space::M, space::GROUP, space::GROUP, space::GROUP);
        ui_size::follow_insets(&columns, insets);
        columns.addArrangedSubview(&main);
        columns.addArrangedSubview(&side.column);
        side.column
            .setHuggingPriority_forOrientation(999.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        self.addSubview(&columns);
        ide_ui_common::util::auto_layout(&[&columns]);
        ide_ui_common::util::pin_edges(&columns, self);
        let side_width = side.column.widthAnchor().constraintEqualToConstant(NARROWEST);
        ide_ui_common::util::activate([
            side_width.clone(),
            criteria.widthAnchor().constraintEqualToAnchor(&main.widthAnchor()),
            ui::sized(
                description
                    .view()
                    .heightAnchor()
                    .constraintGreaterThanOrEqualToConstant(200.0),
            ),
            ui::sized(
                main.heightAnchor()
                    .constraintEqualToAnchor_constant(&columns.heightAnchor(), -(space::M + space::GROUP)),
            ),
            description
                .view()
                .widthAnchor()
                .constraintEqualToAnchor(&main.widthAnchor()),
            title.widthAnchor().constraintEqualToAnchor(&main.widthAnchor()),
        ]);
        DraftUi {
            title,
            description,
            criteria,
            criteria_title,
            side,
            setup,
            side_width,
        }
    }

    /// Shares the tab's width between the description's column and the options, each between `NARROWEST` and its
    /// widest, so that neither holds the window wider than it is.
    fn fit(&self) {
        let Some(ui) = self.ivars().ui.get() else {
            return;
        };
        let room = self.frame().size.width - 3.0 * scaled(space::GROUP);
        if room < 1.0 {
            return;
        }
        let narrowest = scaled(NARROWEST).min(room / 2.0).max(NARROWEST);
        let side = (room - narrowest).clamp(narrowest, scaled(SIDE).max(narrowest));
        ui.side_width.setConstant(side);
        ui.side.fit(side);
        ui.setup.fit((room - side).max(narrowest));
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    fn ui(&self) -> &DraftUi {
        self.ivars().ui.get().expect("the tab builds its views in `new`")
    }

    pub(crate) fn id(&self) -> &str {
        &self.ivars().id
    }

    pub(crate) fn window_of(&self) -> ide_ui_common::workspace_host::Workspace {
        self.ivars().target.window()
    }

    /// The folder of its window.
    pub(crate) fn root(&self) -> &std::path::Path {
        self.ivars().target.root()
    }

    fn fill(&self) {
        let draft = self.ivars().draft.borrow().clone();
        let ui = self.ui();
        ui.title.setStringValue(&ns(draft.title()));
        ui.description.set(self.root(), draft.description(), draft.files());
        for criterion in draft.criteria() {
            self.add_criterion(criterion);
        }
        ui.side.fill(&draft);
    }

    /// Takes in a change to the draft made elsewhere, such as on the iPhone, and closes the tab once it was discarded
    /// there.
    pub(crate) fn take_outside_change(&self) {
        let Some(drafts) = host().factory(self.root()).drafts() else {
            return;
        };
        let kept = drafts.into_iter().find(|d| d.id() == self.id());
        let was_listed = self.ivars().listed.get() || kept.is_some();
        self.ivars().listed.set(was_listed);
        match kept {
            None if self.ivars().starting.get() => {}
            None if was_listed => self.close(),
            None => self.changed(),
            Some(kept) if kept != *self.ivars().draft.borrow() => {
                if let Some(tab) = self.ivars().tab.get() {
                    self.window_of().set_tab_title(tab, &kept.label());
                }
                *self.ivars().draft.borrow_mut() = kept;
                for line in self.ui().criteria.arrangedSubviews().iter() {
                    line.removeFromSuperview();
                }
                self.fill();
            }
            _ => {}
        }
    }

    /// A criterion's line with its field and a button that removes it; the field.
    fn add_criterion(&self, text: &str) -> Retained<NSTextField> {
        let mtm = self.mtm();
        let me: &AnyObject = self.as_ref();
        let field = crate::actions::line_field(mtm, text, t("Woran erkennst du, dass es fertig ist?"));
        // SAFETY: As for the title's field.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        let remove = ui::button(mtm, "−", me, sel!(ideFactoryDraftRemoveCriterion:), 0);
        ide_ui_common::util::set_label(&remove, Some(t("Kriterium entfernen")));
        field.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        let line = ui::row(mtm, space::S);
        line.addArrangedSubview(&field);
        line.addArrangedSubview(&remove);
        let criteria = &self.ui().criteria;
        criteria.addArrangedSubview(&line);
        line.widthAnchor()
            .constraintEqualToAnchor(&criteria.widthAnchor())
            .setActive(true);
        field
    }

    fn criteria_texts(&self) -> Vec<String> {
        self.ui()
            .criteria
            .arrangedSubviews()
            .iter()
            .filter_map(|line| {
                line.subviews()
                    .iter()
                    .find_map(|v| v.downcast_ref::<NSTextField>().map(|f| f.stringValue().to_string()))
            })
            .collect()
    }

    /// The app copied the attachment `key` into the draft's folder, or could not; the draft takes it in.
    pub(super) fn copied(&self, key: &str, path: Option<std::path::PathBuf>) {
        if self.ui().description.copied(key, path) {
            self.changed();
        }
    }

    /// Reads every view into the draft, keeps it and shows what keeps it back.
    pub(crate) fn changed(&self) {
        let ui = self.ui();
        {
            let mut draft = self.ivars().draft.borrow_mut();
            draft.set_texts(&ui.title.stringValue().to_string(), &ui.description.text());
            draft.set_criteria(self.criteria_texts());
            draft.set_files(ui.description.files(self));
            ui.side.read(&mut draft);
        }
        if !ui.setup.column.isHidden() {
            let (runs, copied, sandbox) = ui.setup.read();
            host().factory(self.root()).choose_setup(&runs, &copied, sandbox);
        }
        self.ivars().refused.borrow_mut().clear();
        let draft = self.ivars().draft.borrow().clone();
        if let Some(tab) = self.ivars().tab.get() {
            self.window_of().set_tab_title(tab, &draft.label());
        }
        host().factory(self.root()).save_draft(draft);
        self.note_listed();
        self.show_state();
    }

    fn note_listed(&self) {
        let drafts = host().factory(self.root()).drafts().unwrap_or_default();
        if drafts.iter().any(|draft| draft.id() == self.id()) {
            self.ivars().listed.set(true);
        }
    }

    /// Shows course, chain and what keeps the draft back, as the folder's agents and rules read now.
    pub(crate) fn show_state(&self) {
        *self.ivars().cx.borrow_mut() = host().factory(self.root()).draft_context();
        let draft = self.ivars().draft.borrow();
        let cx = self.ivars().cx.borrow();
        let mut lines = draft.messages(&cx);
        if self.ui().description.copying() {
            lines.push(t("Dateien werden in den Entwurf kopiert …").to_string());
        }
        let missing = self.ui().description.missing();
        lines.extend(missing.iter().map(|name| {
            tf(
                "„{}“ ließ sich nicht in den Entwurf kopieren. Entferne die Datei oder füge sie danach neu hinzu.",
                &[name],
            )
        }));
        let services = self.services_problem(&draft, &cx);
        lines.extend(services.iter().cloned());
        lines.extend(self.ivars().refused.borrow().iter().cloned());
        let refused = !self.ivars().refused.borrow().is_empty();
        let ok = draft.can_start(&cx) && !refused && missing.is_empty() && services.is_none();
        // What a new draft still lacks is no error yet, so it shows in grey until the user wrote or tried to start.
        let error = !ok && (refused || !untouched(&draft));
        self.ui()
            .side
            .show(&draft, &cx, &lines, ok && !self.ui().description.arriving(), error);
        self.show_services(&draft, &cx);
        let flow = draft.flow(&cx);
        let criteria = if flow == Flow::Single {
            t("Kriterien (freiwillig)")
        } else {
            t("Kriterien")
        };
        self.ui().criteria_title.setStringValue(&ns(criteria));
        let chain = draft.chain(&cx);
        self.ui()
            .setup
            .show(self, host().factory(self.root()).setup().as_ref(), chain.as_deref());
        self.fit();
    }

    fn start(&self) {
        self.changed();
        let draft = self.ivars().draft.borrow().clone();
        // A start before the dropped files are read would leave them out, and with them their check for secrets.
        let description = &self.ui().description;
        if description.arriving() || !description.missing().is_empty() {
            return;
        }
        let cx = self.ivars().cx.borrow().clone();
        if !draft.can_start(&cx) || self.services_problem(&draft, &cx).is_some() {
            return;
        }
        self.ui().side.starting();
        self.ivars().starting.set(true);
        host().factory(self.root()).start_draft(draft);
    }

    /// The draft's order started, or what kept it back.
    pub(crate) fn started(&self, outcome: Result<ide_factory::OrderId, Vec<String>>) {
        match outcome {
            Ok(order) => {
                let target = self.ivars().target.clone();
                self.close();
                target.refresh();
                target.open_order(&order);
            }
            Err(lines) => {
                self.ivars().starting.set(false);
                *self.ivars().refused.borrow_mut() = lines;
                self.show_state();
            }
        }
    }

    fn discard(&self) {
        let empty = {
            let draft = self.ivars().draft.borrow();
            draft.title().trim().is_empty() && draft.description().trim().is_empty() && draft.files().is_empty()
        };
        if empty {
            return self.discarded();
        }
        let Some(window) = self.window_of().window() else {
            return;
        };
        let label = self.ivars().draft.borrow().label();
        let weak = objc2::rc::Weak::from_retained(&objc2::Message::retain(self));
        Alert::new(window.mtm(), &tf("Entwurf „{}“ verwerfen?", &[&label]))
            .informative(t(
                "Beschreibung, Kriterien und die mitgebrachten Kopien von Dateien gehen verloren.",
            ))
            .button(t("Verwerfen"), Role::Destructive)
            .button(t("Abbrechen"), Role::CancelOnReturn)
            .sheet(&window, move |response| {
                if first(response)
                    && let Some(tab) = weak.load()
                {
                    tab.discarded();
                }
            });
    }

    fn discarded(&self) {
        host().factory(self.root()).discard_draft(self.id());
        self.close();
    }

    fn close(&self) {
        if let Some(tab) = self.ivars().tab.get() {
            self.window_of().close_tab(tab);
        }
    }
}

/// Whether the user has written nothing into `draft` yet.
fn untouched(draft: &Draft) -> bool {
    [draft.title(), draft.description(), draft.scope(), draft.budget()]
        .iter()
        .all(|text| text.trim().is_empty())
        && draft.files().is_empty()
        && draft.criteria().iter().all(|criterion| criterion.trim().is_empty())
}

/// The colour of the lines under "Starten".
fn message_color(ok: bool) -> Retained<NSColor> {
    if ok { paint::text_muted() } else { paint::red() }
}

/// The popup's selected index, as the draft keeps it.
fn selected(popup: &NSPopUpButton) -> usize {
    usize::try_from(popup.indexOfSelectedItem()).unwrap_or(0)
}

#[cfg(feature = "selftest")]
mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::draft::DraftFile;

    #[test]
    fn a_draft_key_reads_back_as_its_id() {
        assert_eq!(draft_of_key(&tab_key("d-1")), Some("d-1"));
        assert_eq!(draft_of_key(&tab_key("")), Some(""));
    }

    #[test]
    fn other_tabs_keys_name_no_draft() {
        assert_eq!(draft_of_key("order:o1"), None);
        assert_eq!(draft_of_key(crate::board::TAB_KEY), None);
        assert_eq!(draft_of_key("Draft:d1"), None);
        assert_eq!(draft_of_key("xdraft:d1"), None);
    }

    #[test]
    fn a_new_draft_and_one_of_blanks_are_untouched() {
        let mut draft = Draft::new("d1", 1);
        assert!(untouched(&draft));
        draft.set_texts("  ", "\n\t");
        draft.set_criteria(vec![String::new(), "   ".into()]);
        draft.set_options(0, " ", "", false);
        assert!(untouched(&draft));
    }

    #[test]
    fn any_written_text_touches_a_draft() {
        let mut titled = Draft::new("d1", 1);
        titled.set_texts("Export", "");
        assert!(!untouched(&titled));
        let mut described = Draft::new("d1", 1);
        described.set_texts("", "as CSV");
        assert!(!untouched(&described));
        let mut criterion = Draft::new("d1", 1);
        criterion.set_criteria(vec![String::new(), "exports CSV".into()]);
        assert!(!untouched(&criterion));
    }

    #[test]
    fn a_scope_a_budget_or_a_file_touch_a_draft() {
        let mut scoped = Draft::new("d1", 1);
        scoped.set_options(0, "src/**", "", false);
        assert!(!untouched(&scoped));
        let mut budgeted = Draft::new("d1", 1);
        budgeted.set_options(0, "", "5", false);
        assert!(!untouched(&budgeted));
        let mut with_file = Draft::new("d1", 1);
        with_file.set_files(vec![DraftFile::Project {
            path: "README.md".into(),
        }]);
        assert!(!untouched(&with_file));
    }

    #[test]
    fn options_that_are_no_words_leave_a_draft_untouched() {
        let mut draft = Draft::new("d1", 1);
        draft.set_options(2, "", "", true);
        assert!(untouched(&draft));
    }
}
