//! The part of the Agent tab about commit messages (E88, E101): which of the own agent's providers and models writes
//! them, `claude -p` when none is chosen, which providers outside the Mac the user allowed to get the changes, and
//! taking those permissions back.

use std::cell::{OnceCell, RefCell};

use ide_agent::Endpoint;
use ide_core::settings::Settings;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBezelStyle, NSButton, NSComboBox, NSPopUpButton, NSTextField, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use dispatch2::MainThreadBound;

use super::form::{self, Row};
use crate::State;
use crate::model::commit_message::allowed_text;
use ide_ui_agent::own_agent::{self, ModelChoice};
use ide_ui_common::util::{guarded, ns, set_action};
use ide_ui_git::message::source::{self, CONSENT, MODEL};

/// The width of the model field, as in the row for new threads.
const MODEL_WIDTH: f64 = 260.0;

pub(crate) struct Ivars {
    endpoints: RefCell<Vec<Endpoint>>,
    views: OnceCell<Views>,
}

struct Views {
    endpoint: Retained<NSPopUpButton>,
    model: Retained<NSComboBox>,
    allowed: Retained<NSTextField>,
    revoke: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `CommitMessageSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECommitMessageSettings"]
    #[ivars = Ivars]
    pub(crate) struct CommitMessageSettings;

    unsafe impl NSObjectProtocol for CommitMessageSettings {}

    impl CommitMessageSettings {
        #[unsafe(method(ideCommitMessageEndpoint:))]
        fn endpoint_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.endpoint_chosen());
        }

        #[unsafe(method(ideCommitMessageModel:))]
        fn model_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store());
        }

        #[unsafe(method(ideCommitMessageRevoke:))]
        fn revoke_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                source::revoke_all();
                self.fill();
            });
        }
    }
);

#[derive(Default)]
pub(crate) struct CommitMessageShown {
    /// The part on view, which its controls send their actions to.
    shown: RefCell<Option<Retained<CommitMessageSettings>>>,
}

/// Shows the part's settings as they are stored.
pub(crate) fn reload(state: &State) {
    if let Some(part) = state.commit_message_settings.shown.borrow().as_ref() {
        part.fill();
    }
}

/// The heading, notes and controls of the part, for the Agent tab's column of views.
pub(crate) fn views(state: &State, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
    let this = CommitMessageSettings::alloc(mtm).set_ivars(Ivars {
        endpoints: RefCell::new(Vec::new()),
        views: OnceCell::new(),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let this: Retained<CommitMessageSettings> = unsafe { msg_send![super(this), init] };
    let endpoint = NSPopUpButton::new(mtm);
    set_action(&endpoint, &this, sel!(ideCommitMessageEndpoint:));
    // The provider's names may be long; its title gives way before the row grows past the tab's column.
    endpoint.setContentCompressionResistancePriority_forOrientation(
        250.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    endpoint
        .widthAnchor()
        .constraintLessThanOrEqualToConstant(form::CONTROLS)
        .setActive(true);
    let model = NSComboBox::new(mtm);
    model.setCompletes(true);
    model
        .widthAnchor()
        .constraintEqualToConstant(MODEL_WIDTH)
        .setActive(true);
    set_action(&model, &this, sel!(ideCommitMessageModel:));
    let allowed = form::value(mtm, "");
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let revoke =
        unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Erlaubnisse zurücknehmen")), None, None, mtm) };
    set_action(&revoke, &this, sel!(ideCommitMessageRevoke:));
    revoke.setBezelStyle(NSBezelStyle::Push);
    let consent = form::note_field(
        mtm,
        t(
            "Anbieter außerhalb des Macs fragen einmal um Erlaubnis. Ollama und LM Studio auf diesem Mac brauchen keine: Der Code verlässt den Mac nicht.",
        ),
        form::CONTROLS,
    );
    let grid = form::grid(
        mtm,
        &[
            Row::new(mtm, t("Anbieter:"), &endpoint),
            Row::new(mtm, t("Modell:"), &model),
            Row::new(mtm, t("Erlaubnis:"), &allowed),
            Row::under(&revoke),
            Row::under(&consent),
        ],
    );
    let views = vec![
        form::heading(mtm, t("Commit-Nachrichten")),
        form::note(
            mtm,
            t(
                "Der Knopf im Commit-Feld lässt ein Modell die Nachricht schreiben. Ohne gewähltes Modell schreibt claude mit einem kleinen Modell und ohne Werkzeuge. Vorher prüft gitleaks den Text auf Secrets; bei einem Fund geht nichts hinaus.",
            ),
        ),
        grid,
    ];
    let _ = this.ivars().views.set(Views {
        endpoint,
        model,
        allowed,
        revoke,
    });
    this.fill();
    *state.commit_message_settings.shown.borrow_mut() = Some(this);
    views
}

impl CommitMessageSettings {
    fn fill(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let endpoints = own_agent::endpoints();
        let settings = Settings::load_user();
        let choice = settings.get(&MODEL);
        views.endpoint.removeAllItems();
        views
            .endpoint
            .addItemWithTitle(&ns(t("Automatisch: claude mit kleinem Modell")));
        for endpoint in &endpoints {
            views.endpoint.addItemWithTitle(&ns(&endpoint.name));
        }
        let index = choice
            .as_ref()
            .and_then(|c| endpoints.iter().position(|e| e.id == c.endpoint))
            .map_or(0, |n| n + 1);
        views.endpoint.selectItemAtIndex(isize::try_from(index).unwrap_or(0));
        views
            .model
            .setStringValue(&ns(choice.as_ref().map_or("", |c| c.model.as_str())));
        views.model.setEnabled(index > 0);
        // Without a provider, claude writes with this model; the field says so instead of standing empty.
        let automatic = (index == 0).then(|| ns(ide_ui_git::message::CLAUDE_MODEL));
        views.model.setPlaceholderString(automatic.as_deref());
        let consent = settings.get(&CONSENT);
        views.allowed.setStringValue(&ns(&allowed_text(&consent, &endpoints)));
        views.revoke.setEnabled(!consent.is_empty());
        *self.ivars().endpoints.borrow_mut() = endpoints;
        self.fill_models();
    }

    fn chosen(&self) -> Option<Endpoint> {
        let views = self.ivars().views.get()?;
        let index = usize::try_from(views.endpoint.indexOfSelectedItem()).ok()?;
        self.ivars().endpoints.borrow().get(index.checked_sub(1)?).cloned()
    }

    fn fill_models(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        views.model.removeAllItems();
        let Some(endpoint) = self.chosen() else { return };
        for model in own_agent::models(&endpoint.id) {
            // SAFETY: The combo box takes any object as an item; a string is what it shows and completes.
            unsafe { views.model.addItemWithObjectValue(&ns(&model.id)) };
        }
    }

    /// Another provider was chosen: its models are loaded, the first proposed unless one was typed.
    fn endpoint_chosen(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        views.model.setStringValue(&ns(""));
        let Some(endpoint) = self.chosen() else {
            views.model.setEnabled(false);
            self.store();
            return;
        };
        views.model.setEnabled(true);
        if let Some(model) = endpoint.kind.default_model() {
            views.model.setStringValue(&ns(model));
            self.store();
        }
        self.fill_models();
        if !own_agent::usable(&endpoint) {
            return;
        }
        let part = MainThreadBound::new(objc2::rc::Weak::from(self), self.mtm());
        own_agent::load_models(endpoint, move |result| {
            let Some(this) = MainThreadMarker::new().and_then(|mtm| part.get(mtm).load()) else {
                return;
            };
            let Some(views) = this.ivars().views.get() else { return };
            this.fill_models();
            let models = match result {
                Ok(models) => models,
                Err(error) => {
                    let message = t("Die Modelle des Anbieters ließen sich nicht laden.");
                    ide_ui_common::alert::notice(this.mtm(), "unread-models", message, &error.0);
                    return;
                }
            };
            if views.model.stringValue().to_string().trim().is_empty()
                && let Some(first) = models.first()
            {
                views.model.setStringValue(&ns(&first.id));
                this.store();
            }
        });
    }

    fn store(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let model = views.model.stringValue().to_string().trim().to_string();
        let choice = self.chosen().filter(|_| !model.is_empty()).map(|endpoint| ModelChoice {
            endpoint: endpoint.id,
            model,
        });
        let mut settings = Settings::load_user();
        if !ide_ui_common::unsaved::kept("saving the model for commit messages", settings.set(&MODEL, &choice)) {
            self.fill();
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
