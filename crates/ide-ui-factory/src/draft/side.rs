//! The side column of a draft's tab: the course with planning, without or by a single agent (E220, E597) with the chain of agents and why
//! planning cannot run where it cannot, the options in everyday words (E226), what keeps the draft back, "Starten" and
//! "Verwerfen".

use ide_factory::options::Flow;
use ide_ui_common::build;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSButton, NSControlStateValueOn, NSLayoutConstraint, NSPopUpButton, NSStackView, NSStackViewGravity, NSTextField,
    NSView,
};
use splat_i18n::{t, tf};

use super::services::ServicesRow;
use super::{NARROWEST, message_color, selected};
use crate::model::draft::{Draft, DraftContext, RISKS, risk_title};
use crate::project::form::Form;
use crate::ui;
use ide_ui_common::scale;
use ide_ui_common::style::space;
use ide_ui_common::ui_size::scaled;

pub(super) struct Side {
    pub(super) column: Retained<NSStackView>,
    pub(super) planned: Retained<NSButton>,
    pub(super) direct: Retained<NSButton>,
    pub(super) single: Retained<NSButton>,
    pub(super) why: Retained<NSTextField>,
    pub(super) chain: Retained<NSTextField>,
    pub(super) services: ServicesRow,
    pub(super) risk: Retained<NSPopUpButton>,
    pub(super) scope: Retained<NSTextField>,
    pub(super) budget: Retained<NSTextField>,
    pub(super) skip: Retained<NSButton>,
    pub(super) messages: Retained<NSTextField>,
    explanation: Retained<NSTextField>,
    issue: Option<Retained<NSTextField>>,
    /// The widths of the fields beside the titles.
    field_widths: Vec<Retained<NSLayoutConstraint>>,
    pub(super) start: Retained<NSButton>,
    #[cfg_attr(not(feature = "selftest"), expect(dead_code, reason = "pressed by the self-test"))]
    pub(super) discard: Retained<NSButton>,
}

fn radio(mtm: MainThreadMarker, title: &str, me: &AnyObject, tag: isize) -> Retained<NSButton> {
    // SAFETY: The tab answers the action and outlives its views.
    let button = unsafe {
        NSButton::radioButtonWithTitle_target_action(&ns(title), Some(me), Some(sel!(ideFactoryDraftFlow:)), mtm)
    };
    button.setTag(tag);
    ui::following(button)
}

fn field(mtm: MainThreadMarker, me: &AnyObject, placeholder: &str) -> Retained<NSTextField> {
    let field = crate::actions::line_field(mtm, "", placeholder);
    if let Some(delegate) = me.downcast_ref::<super::DraftTab>() {
        // SAFETY: The field holds its delegate weakly; the tab outlives its own views.
        unsafe { field.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(delegate))) };
    }
    field
}

/// How much of the column the options' titles take; the notes beside the course and the fields have the rest.
const TITLES: f64 = 120.0;

/// How wide the notes beside the course are until the tab fits the column to its width.
const NOTE: f64 = NARROWEST - TITLES;

/// `control` titled `words` in the form's next row, which VoiceOver reads as its title.
fn row(form: &Form, words: &str, control: &NSView) {
    let title = form.row(words, control);
    if let Some(control) = control.downcast_ref::<objc2_app_kit::NSControl>() {
        ide_ui_common::util::set_title_element(control, &title);
    }
}

/// What the text of issue `number` means for the order, whose start `releases` the issue or leaves its specification to
/// be approved.
fn issue_note(number: u64, releases: bool) -> String {
    let number = number.to_string();
    if releases {
        return tf(
            "Titel und Beschreibung stammen aus Issue #{}. Der Text geht als Fremdtext an den Agenten. Mit dem Start gibst du das Issue so, wie es hier steht, zur Umsetzung frei.",
            &[&number],
        );
    }
    tf(
        "Titel und Beschreibung stammen aus Issue #{}. Der Text geht als Fremdtext an die Agenten, und die Spezifikation braucht immer die Freigabe.",
        &[&number],
    )
}

impl Side {
    pub(super) fn new(mtm: MainThreadMarker, me: &AnyObject, issue: Option<u64>) -> Side {
        let form = Form::new(mtm);
        let planned = radio(mtm, t("Mit Planung"), me, 0);
        let direct = radio(mtm, t("Direkt"), me, 1);
        let single = radio(mtm, t("Einzelauftrag"), me, 2);
        let why = ui::note(mtm, "", NOTE);
        let chain = ui::note(mtm, "", NOTE);
        let course = ui::column(mtm, space::XS);
        for view in [&*planned as &NSView, &why, &direct, &single, &chain] {
            course.addArrangedSubview(view);
        }
        let explanation = ui::note(
            mtm,
            &[
                t(
                    "Mit Planung schreibt ein Planer aus deiner Beschreibung Spezifikation und Kriterien, die du freigibst. Direkt baut der Builder nach deinen Kriterien.",
                ),
                t(
                    "Ein Einzelauftrag geht an einen einzigen Agenten, ohne Planer und Prüfer; danach laufen die Prüfungen, und du nimmst ihn ab.",
                ),
            ]
            .join("\n"),
            NOTE,
        );
        course.addArrangedSubview(&explanation);
        scale::set_room_after(&course, space::M, &chain);
        row(&form, t("Ablauf"), &course);
        let services = ServicesRow::new(mtm, me, &form, NOTE);
        let risk = ui::following(NSPopUpButton::new(mtm));
        for choice in RISKS {
            risk.addItemWithTitle(&ns(risk_title(choice)));
        }
        ide_ui_common::util::set_action(&risk, me, sel!(ideFactoryDraftChanged:));
        row(&form, t("Risikoklasse"), &risk);
        form.group();
        let scope = field(mtm, me, t("Erlaubte Pfade, etwa src/export/** (freiwillig)"));
        row(&form, t("Erlaubte Pfade"), &scope);
        let budget = field(mtm, me, t("Vorgabe"));
        row(&form, t("Budget in Dollar"), &budget);
        let skip = ui::following(build::checkbox(mtm, t("Spezifikation ohne Freigabe")));
        ide_ui_common::util::set_action(&skip, me, sel!(ideFactoryDraftChanged:));
        form.row("", &skip);
        let field_widths: Vec<_> = [&*scope, &*budget]
            .into_iter()
            .map(|control| control.widthAnchor().constraintEqualToConstant(NOTE))
            .collect();
        ide_ui_common::util::activate(field_widths.iter().cloned());
        let column = ui::column(mtm, space::L);
        form.grid
            .setContentHuggingPriority_forOrientation(999.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        column.addArrangedSubview(&form.grid);
        let issue = issue.map(|number| {
            let note = ui::note(mtm, &issue_note(number, false), NARROWEST);
            column.addArrangedSubview(&note);
            note
        });
        let messages = ui::note(mtm, "", NARROWEST);
        column.addArrangedSubview(&messages);
        let start = ui::button(mtm, t("Starten"), me, sel!(ideFactoryDraftStart:), 0);
        start.setKeyEquivalent(&ns("\r"));
        start.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Command);
        let discard = ui::button(mtm, t("Verwerfen"), me, sel!(ideFactoryDraftDiscard:), 0);
        let buttons = ui::row(mtm, space::M);
        buttons.addView_inGravity(&discard, NSStackViewGravity::Trailing);
        buttons.addView_inGravity(&start, NSStackViewGravity::Trailing);
        column.addArrangedSubview(&buttons);
        scale::set_room_after(&column, space::GROUP, &form.grid);
        buttons
            .widthAnchor()
            .constraintEqualToAnchor(&column.widthAnchor())
            .setActive(true);
        Side {
            column,
            planned,
            direct,
            single,
            why,
            chain,
            services,
            risk,
            scope,
            budget,
            skip,
            messages,
            explanation,
            issue,
            field_widths,
            start,
            discard,
        }
    }

    /// Narrows the column to `width`: the notes wrap within it and the fields take what the titles leave.
    pub(super) fn fit(&self, width: f64) {
        for note in [&self.why, &self.chain, &self.explanation, &self.services.summary] {
            // Not `ui::wrap`: the course's stack is as narrow as its radio buttons, so a note that gives way gets cut.
            note.setPreferredMaxLayoutWidth(width - scaled(TITLES));
        }
        for constraint in &self.field_widths {
            constraint.setConstant(width - scaled(TITLES));
        }
        for note in self.issue.iter().chain([&self.messages]) {
            ui::wrap(note, width);
        }
    }

    pub(super) fn fill(&self, draft: &Draft) {
        self.risk
            .selectItemAtIndex(isize::try_from(draft.risk_index()).unwrap_or(0));
        self.scope.setStringValue(&ns(draft.scope()));
        self.budget.setStringValue(&ns(draft.budget()));
        self.skip.setState(ui::state(draft.skip()));
    }

    pub(super) fn read(&self, draft: &mut Draft) {
        draft.set_options(
            selected(&self.risk),
            &self.scope.stringValue().to_string(),
            &self.budget.stringValue().to_string(),
            self.skip.state() == NSControlStateValueOn,
        );
    }

    /// Shows the course `draft` takes under `cx`, the chain of agents, `lines`, in red as an `error`, and whether it
    /// can start.
    pub(super) fn show(&self, draft: &Draft, cx: &DraftContext, lines: &[String], ok: bool, error: bool) {
        let flow = draft.flow(cx);
        self.planned.setEnabled(cx.can_plan());
        self.planned.setState(ui::state(flow == Flow::Planned));
        self.direct.setState(ui::state(flow == Flow::Direct));
        self.single.setState(ui::state(flow == Flow::Single));
        if let (Some(note), Some(number)) = (&self.issue, draft.issue()) {
            note.setStringValue(&ns(&issue_note(number, draft.releases(cx))));
        }
        let why = cx.why_no_planning();
        self.why.setStringValue(&ns(why.as_deref().unwrap_or("")));
        self.why.setHidden(why.is_none());
        let chain = draft
            .chain(cx)
            .unwrap_or_else(|| t("Kein Builder ist bereit.").to_string());
        self.chain.setStringValue(&ns(&chain));
        self.skip
            .setEnabled(cx.skip_allowed() && draft.issue().is_none() && flow == Flow::Planned);
        self.messages.setStringValue(&ns(&lines.join("\n")));
        self.messages.setTextColor(Some(&message_color(!error)));
        self.messages.setHidden(lines.is_empty());
        self.start.setEnabled(ok);
        // A disabled button drawn as the main action keeps its tint and leaves its title barely legible.
        ui::prominent(&self.start, ok);
        let title = if draft.releases(cx) {
            t("Zur Umsetzung freigeben")
        } else {
            t("Starten")
        };
        self.start.setTitle(&ns(title));
    }

    /// The start runs: its files are being frozen.
    pub(super) fn starting(&self) {
        self.start.setEnabled(false);
        ui::prominent(&self.start, false);
        self.start.setTitle(&ns(t("Startet …")));
    }
}
