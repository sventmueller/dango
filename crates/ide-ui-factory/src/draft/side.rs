//! The side column of a draft's tab: the course with planning or without (E220) with the chain of agents and why
//! planning cannot run where it cannot, the options in everyday words (E226), what keeps the draft back, "Starten" and
//! "Verwerfen".

use ide_factory::options::Flow;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSPopUpButton, NSStackView, NSTextField};
use splat_i18n::{t, tf};

use super::{SIDE, message_color, selected, state};
use crate::model::draft::{Draft, DraftContext, RISKS, risk_title};
use crate::ui;
use ide_ui_common::style::space;

pub(super) struct Side {
    pub(super) column: Retained<NSStackView>,
    pub(super) planned: Retained<NSButton>,
    pub(super) direct: Retained<NSButton>,
    pub(super) why: Retained<NSTextField>,
    pub(super) chain: Retained<NSTextField>,
    pub(super) risk: Retained<NSPopUpButton>,
    pub(super) scope: Retained<NSTextField>,
    pub(super) budget: Retained<NSTextField>,
    pub(super) skip: Retained<NSButton>,
    pub(super) messages: Retained<NSTextField>,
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
    button
}

fn field(mtm: MainThreadMarker, me: &AnyObject, placeholder: &str) -> Retained<NSTextField> {
    let field = crate::actions::line_field(mtm, "", placeholder);
    if let Some(delegate) = me.downcast_ref::<super::DraftTab>() {
        // SAFETY: The field holds its delegate weakly; the tab outlives its own views.
        unsafe { field.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(delegate))) };
    }
    field
}

/// `view` under its caption `title` in `stack`.
fn labelled(mtm: MainThreadMarker, stack: &NSStackView, title: &str, view: &objc2_app_kit::NSView) {
    let caption = ide_ui_common::util::label(mtm, title);
    if let Some(control) = view.downcast_ref::<objc2_app_kit::NSControl>() {
        ide_ui_common::util::set_title_element(control, &caption);
    }
    stack.addArrangedSubview(&caption);
    stack.setCustomSpacing_afterView(space::XS, &caption);
    stack.addArrangedSubview(view);
}

impl Side {
    pub(super) fn new(mtm: MainThreadMarker, me: &AnyObject, issue: Option<u64>) -> Side {
        let column = ui::column(mtm, space::M);
        column.addArrangedSubview(&ui::subheading(mtm, t("Ablauf")));
        let planned = radio(mtm, t("Mit Planung"), me, 0);
        let direct = radio(mtm, t("Direkt"), me, 1);
        let why = ui::note(mtm, "", SIDE);
        let chain = ui::note(mtm, "", SIDE);
        for view in [&*planned as &objc2_app_kit::NSView, &why, &direct, &chain] {
            column.addArrangedSubview(view);
            column.setCustomSpacing_afterView(space::XS, view);
        }
        column.addArrangedSubview(&ui::note(
            mtm,
            t("Mit Planung schreibt ein Planer aus deiner Beschreibung Spezifikation und Kriterien, die du freigibst. Direkt baut der Builder nach deinen Kriterien."),
            SIDE,
        ));
        column.addArrangedSubview(&ui::subheading(mtm, t("Optionen")));
        let risk = NSPopUpButton::new(mtm);
        for choice in RISKS {
            risk.addItemWithTitle(&ns(risk_title(choice)));
        }
        ide_ui_common::util::set_action(&risk, me, sel!(ideFactoryDraftChanged:));
        labelled(mtm, &column, t("Risikoklasse"), &risk);
        let scope = field(mtm, me, t("Erlaubte Pfade, etwa src/export/** (freiwillig)"));
        labelled(mtm, &column, t("Erlaubte Pfade"), &scope);
        let budget = field(mtm, me, t("Vorgabe"));
        labelled(mtm, &column, t("Budget in Dollar"), &budget);
        // SAFETY: The tab answers the action and outlives its views.
        let skip = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &ns(t("Spezifikation ohne Freigabe")),
                Some(me),
                Some(sel!(ideFactoryDraftChanged:)),
                mtm,
            )
        };
        column.addArrangedSubview(&skip);
        if let Some(number) = issue {
            column.addArrangedSubview(&ui::note(
                mtm,
                &tf(
                    "Titel und Beschreibung stammen aus Issue #{}. Der Text geht als Fremdtext an die Agenten, und die Spezifikation braucht immer die Freigabe.",
                    &[&number.to_string()],
                ),
                SIDE,
            ));
        }
        let messages = ui::note(mtm, "", SIDE);
        column.addArrangedSubview(&messages);
        let start = ui::button(mtm, t("Starten"), me, sel!(ideFactoryDraftStart:), 0);
        start.setKeyEquivalent(&ns("\r"));
        start.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Command);
        ui::prominent(&start, true);
        let discard = ui::button(mtm, t("Verwerfen"), me, sel!(ideFactoryDraftDiscard:), 0);
        let buttons = ui::row(mtm, space::M);
        buttons.addArrangedSubview(&start);
        buttons.addArrangedSubview(&discard);
        column.addArrangedSubview(&buttons);
        column.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
        Side {
            column,
            planned,
            direct,
            why,
            chain,
            risk,
            scope,
            budget,
            skip,
            messages,
            start,
            discard,
        }
    }

    /// Puts the draft's options into the views.
    pub(super) fn fill(&self, draft: &Draft) {
        self.risk
            .selectItemAtIndex(isize::try_from(draft.risk_index()).unwrap_or(0));
        self.scope.setStringValue(&ns(draft.scope()));
        self.budget.setStringValue(&ns(draft.budget()));
        self.skip.setState(state(draft.skip()));
    }

    /// Reads the options into `draft`.
    pub(super) fn read(&self, draft: &mut Draft) {
        draft.set_options(
            selected(&self.risk),
            &self.scope.stringValue().to_string(),
            &self.budget.stringValue().to_string(),
            self.skip.state() == NSControlStateValueOn,
        );
    }

    /// Shows the course `draft` takes under `cx`, the chain of agents, `lines` and whether it can start.
    pub(super) fn show(&self, draft: &Draft, cx: &DraftContext, lines: &[String], ok: bool) {
        let flow = draft.flow(cx);
        self.planned.setEnabled(cx.can_plan());
        self.planned.setState(state(flow == Flow::Planned));
        self.direct.setState(state(flow == Flow::Direct));
        let why = cx.why_no_planning();
        self.why.setStringValue(&ns(why.as_deref().unwrap_or("")));
        self.why.setHidden(why.is_none());
        let chain = cx
            .chain(flow)
            .unwrap_or_else(|| t("Kein Builder ist bereit.").to_string());
        self.chain.setStringValue(&ns(&chain));
        self.skip
            .setEnabled(cx.skip_allowed() && draft.issue().is_none() && flow == Flow::Planned);
        self.messages.setStringValue(&ns(&lines.join("\n")));
        self.messages.setTextColor(Some(&message_color(ok)));
        self.messages.setHidden(lines.is_empty());
        self.start.setEnabled(ok);
        self.start.setTitle(&ns(t("Starten")));
    }

    /// The start runs: its files are being frozen.
    pub(super) fn starting(&self) {
        self.start.setEnabled(false);
        self.start.setTitle(&ns(t("Startet …")));
    }
}
