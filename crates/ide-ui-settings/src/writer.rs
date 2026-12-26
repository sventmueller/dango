//! The parts about texts a model writes: commit messages on the own agent's page (E88, E101) and rewriting on that of the
//! agents (E572). Each says which of the own agent's providers and models writes, `claude -p` when none is chosen, and
//! which providers outside the Mac the user allowed to get the text, and takes those permissions back.

use std::cell::{OnceCell, RefCell};

use ide_agent::Endpoint;
use ide_core::settings::{Key, Settings};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBezelStyle, NSButton, NSComboBox, NSPopUpButton, NSTextField, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use dispatch2::MainThreadBound;

use super::form::{self, Row};
use crate::model::writer::allowed_text;
use ide_ui_agent::own_agent::{self, ModelChoice};
use ide_ui_common::util::{guarded, ns, set_action};
use ide_ui_editor::rewrite::source as rewriting;
use ide_ui_git::message::source as messages;

/// The width of the model field, as in the row for new threads.
const MODEL_WIDTH: f64 = 260.0;

/// What the model of a part writes.
pub(crate) struct Subject {
    model: Key<Option<ModelChoice>>,
    consent: Key<Vec<String>>,
    /// What `claude` writes with when no provider is chosen.
    claude_model: &'static str,
    /// What storing the model is called in the diagnostics.
    storing: &'static str,
    revoke_all: fn(),
    actions: fn() -> Actions,
    words: fn() -> Words,
}

/// The actions of a part's controls, different for each part so that a control is found by its own.
struct Actions {
    endpoint: Sel,
    model: Sel,
    revoke: Sel,
}

struct Words {
    heading: &'static str,
    note: &'static str,
    /// The provider's menu item for `claude`.
    automatic: &'static str,
    /// What stands in place of the allowed providers while there are none.
    nobody: &'static str,
}

/// The commit message (E88).
pub(crate) const COMMIT_MESSAGES: Subject = Subject {
    model: messages::MODEL,
    consent: messages::CONSENT,
    claude_model: ide_ui_git::message::CLAUDE_MODEL,
    storing: "saving the model for commit messages",
    revoke_all: messages::revoke_all,
    actions: || Actions {
        endpoint: sel!(ideCommitMessageEndpoint:),
        model: sel!(ideCommitMessageModel:),
        revoke: sel!(ideCommitMessageRevoke:),
    },
    words: || Words {
        heading: t("Commit-Nachrichten"),
        note: t(
            "Der Knopf im Commit-Feld lässt ein Modell die Nachricht schreiben. Ohne gewähltes Modell schreibt claude mit einem kleinen Modell und ohne Werkzeuge. Vorher prüft gitleaks den Text auf Secrets; bei einem Fund geht nichts hinaus.",
        ),
        automatic: t("Automatisch: claude mit kleinem Modell"),
        nobody: t("Noch kein Anbieter hat die Erlaubnis, Änderungen zu bekommen."),
    },
};

/// The rewriting of a selection in the editor (E572).
pub(crate) const REWRITING: Subject = Subject {
    model: rewriting::MODEL,
    consent: rewriting::CONSENT,
    claude_model: rewriting::CLAUDE_MODEL,
    storing: "saving the model for rewriting",
    revoke_all: rewriting::revoke_all,
    actions: || Actions {
        endpoint: sel!(ideRewritingEndpoint:),
        model: sel!(ideRewritingModel:),
        revoke: sel!(ideRewritingRevoke:),
    },
    words: || Words {
        heading: t("Umschreiben im Editor"),
        note: t(
            "„Mit AI umschreiben …“ im Menü „Editor“ lässt ein Modell die Auswahl nach deiner Anweisung umschreiben. Ohne gewähltes Modell schreibt claude mit einem mittleren Modell und ohne Werkzeuge. Vorher prüft gitleaks den Text auf Secrets; bei einem Fund geht nichts hinaus. Anbieter richtest du unter „Eigener Agent“ ein.",
        ),
        automatic: t("Automatisch: claude mit mittlerem Modell"),
        nobody: t("Noch kein Anbieter hat die Erlaubnis, Text zum Umschreiben zu bekommen."),
    },
};

pub(crate) struct Ivars {
    subject: &'static Subject,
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
    // SAFETY: NSObject has no subclassing requirements and `WriterSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEWriterSettings"]
    #[ivars = Ivars]
    pub(crate) struct WriterSettings;

    unsafe impl NSObjectProtocol for WriterSettings {}

    impl WriterSettings {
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
            guarded((), || self.revoke());
        }

        #[unsafe(method(ideRewritingEndpoint:))]
        fn rewriting_endpoint_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.endpoint_chosen());
        }

        #[unsafe(method(ideRewritingModel:))]
        fn rewriting_model_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store());
        }

        #[unsafe(method(ideRewritingRevoke:))]
        fn rewriting_revoke_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.revoke());
        }
    }
);

#[derive(Default)]
pub(crate) struct WriterShown {
    /// The part on view, which its controls send their actions to.
    shown: RefCell<Option<Retained<WriterSettings>>>,
}

/// Shows the part's settings as they are stored.
pub(crate) fn reload(shown: &WriterShown) {
    if let Some(part) = shown.shown.borrow().as_ref() {
        part.fill();
    }
}

/// The heading, notes and controls of the part about `subject`, for a page's column of views; `shown` holds the part.
pub(crate) fn views(subject: &'static Subject, shown: &WriterShown, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
    let (actions, words) = ((subject.actions)(), (subject.words)());
    let this = WriterSettings::alloc(mtm).set_ivars(Ivars {
        subject,
        endpoints: RefCell::new(Vec::new()),
        views: OnceCell::new(),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let this: Retained<WriterSettings> = unsafe { msg_send![super(this), init] };
    let endpoint = NSPopUpButton::new(mtm);
    set_action(&endpoint, &this, actions.endpoint);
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
    set_action(&model, &this, actions.model);
    let allowed = form::value(mtm, "");
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let revoke =
        unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Erlaubnisse zurücknehmen")), None, None, mtm) };
    set_action(&revoke, &this, actions.revoke);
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
    let views = vec![form::heading(mtm, words.heading), form::note(mtm, words.note), grid];
    let _ = this.ivars().views.set(Views {
        endpoint,
        model,
        allowed,
        revoke,
    });
    this.fill();
    *shown.shown.borrow_mut() = Some(this);
    views
}

impl WriterSettings {
    fn revoke(&self) {
        (self.ivars().subject.revoke_all)();
        self.fill();
    }

    fn fill(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let subject = self.ivars().subject;
        let words = (subject.words)();
        let endpoints = own_agent::endpoints();
        let settings = Settings::load_user();
        let choice = settings.get(&subject.model);
        views.endpoint.removeAllItems();
        views.endpoint.addItemWithTitle(&ns(words.automatic));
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
        let automatic = (index == 0).then(|| ns(subject.claude_model));
        views.model.setPlaceholderString(automatic.as_deref());
        let consent = settings.get(&subject.consent);
        views
            .allowed
            .setStringValue(&ns(&allowed_text(&consent, &endpoints, words.nobody)));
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
        let chosen = self.chosen();
        let model = chosen.as_ref().and_then(|endpoint| endpoint.kind.default_model());
        views.model.setStringValue(&ns(model.unwrap_or_default()));
        views.model.setEnabled(chosen.is_some());
        self.store();
        let Some(endpoint) = chosen else { return };
        self.fill_models();
        if !own_agent::usable(&endpoint) {
            return;
        }
        let asked = endpoint.clone();
        let part = MainThreadBound::new(objc2::rc::Weak::from(self), self.mtm());
        own_agent::load_models(endpoint, move |result| {
            let Some(this) = MainThreadMarker::new().and_then(|mtm| part.get(mtm).load()) else {
                return;
            };
            let Some(views) = this.ivars().views.get() else { return };
            if this.chosen().as_ref() != Some(&asked) {
                return;
            }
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

    /// Keeps what the controls show. A provider is kept without a model too: it writes nothing until it has one, and
    /// neither does the one chosen before.
    fn store(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let choice = self.chosen().map(|endpoint| ModelChoice {
            endpoint: endpoint.id,
            model: views.model.stringValue().to_string().trim().to_string(),
        });
        let subject = self.ivars().subject;
        let mut settings = Settings::load_user();
        if !ide_ui_common::unsaved::kept(subject.storing, settings.set(&subject.model, &choice)) {
            self.fill();
        }
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
