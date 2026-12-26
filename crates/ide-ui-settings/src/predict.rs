//! The tab of edit prediction (E91): which provider proposes edits while typing, what each needs (Copilot
//! its server and a sign-in through GitHub's device flow, the local ones a server address and a model), the files
//! that never go to a provider, the languages switched off in the status bar, and the providers outside the Mac the
//! user allowed, with taking that back. Local models need no consent: the code does not leave the Mac.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use ide_core::explain::Explain;
use ide_core::settings::Settings;
use ide_predict::copilot::Account;
use ide_ui_common::workspace_host::{Trust, Workspace};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSComboBox, NSControlTextEditingDelegate, NSPopUpButton, NSTextField, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

use dispatch2::MainThreadBound;

use super::form::{self, Row};
use crate::host::host;
use crate::model::predict as words;
use crate::state::State;
use ide_ui_common::build;
use ide_ui_common::util::{guarded, main_soon, ns, set_action};
use ide_ui_editor::predict::model::{self, Choice, Local};
use ide_ui_editor::predict::provider::{self, CopilotState};
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

pub(crate) struct Ivars {
    state: Weak<State>,
    views: OnceCell<Views>,
    /// The models the local server listed last.
    models: RefCell<Vec<String>>,
}

struct Views {
    provider: Retained<NSPopUpButton>,
    about: Retained<NSTextField>,
    copilot: Retained<NSTextField>,
    copilot_button: Retained<NSButton>,
    url: Retained<NSTextField>,
    model: Retained<NSComboBox>,
    model_note: Retained<NSTextField>,
    exclude: Retained<NSTextField>,
    off_for: Retained<NSTextField>,
    allowed: Retained<NSTextField>,
    revoke: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `PredictionSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPredictionSettings"]
    #[ivars = Ivars]
    pub(crate) struct PredictionSettings;

    unsafe impl NSObjectProtocol for PredictionSettings {}

    unsafe impl NSControlTextEditingDelegate for PredictionSettings {}

    impl PredictionSettings {
        #[unsafe(method(idePredictionProvider:))]
        fn provider_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.provider_chosen());
        }

        #[unsafe(method(idePredictionLocal:))]
        fn local_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.store_local();
                self.load_models();
            });
        }

        #[unsafe(method(idePredictionModel:))]
        fn model_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store_local());
        }

        #[unsafe(method(idePredictionExclude:))]
        fn exclude_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.store_exclusions());
        }

        #[unsafe(method(idePredictionCopilot:))]
        fn copilot_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.copilot_pressed());
        }

        #[unsafe(method(idePredictionRevoke:))]
        fn revoke_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                provider::revoke_all(&editors());
                self.fill();
            });
        }
    }
);

/// The tab while the settings window exists, which its controls send their actions to.
#[derive(Default)]
pub(crate) struct PredictionShown {
    shown: RefCell<Option<Retained<PredictionSettings>>>,
}

fn small(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    form::note_field(mtm, text, form::TEXT)
}

/// The tab of edit prediction; `shown` holds the object its controls send their actions to.
pub(crate) fn view(state: &Rc<State>, shown: &PredictionShown, mtm: MainThreadMarker) -> Retained<NSView> {
    let this = PredictionSettings::alloc(mtm).set_ivars(Ivars {
        state: Rc::downgrade(state),
        views: OnceCell::new(),
        models: RefCell::new(Vec::new()),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let this: Retained<PredictionSettings> = unsafe { msg_send![super(this), init] };
    let provider_menu = NSPopUpButton::new(mtm);
    for choice in Choice::ALL {
        provider_menu.addItemWithTitle(&ns(provider::name(choice)));
    }
    set_action(&provider_menu, &this, sel!(idePredictionProvider:));
    let url = NSTextField::new(mtm);
    url.widthAnchor().constraintEqualToConstant(260.0).setActive(true);
    set_action(&url, &this, sel!(idePredictionLocal:));
    let model = NSComboBox::new(mtm);
    model.setCompletes(true);
    model.widthAnchor().constraintEqualToConstant(260.0).setActive(true);
    set_action(&model, &this, sel!(idePredictionModel:));
    let exclude = NSTextField::new(mtm);
    exclude
        .widthAnchor()
        .constraintEqualToConstant(form::CONTROLS)
        .setActive(true);
    set_action(&exclude, &this, sel!(idePredictionExclude:));
    let views = Views {
        provider: provider_menu,
        about: small(mtm, ""),
        copilot: form::value(mtm, ""),
        copilot_button: build::button(mtm, "", &this, sel!(idePredictionCopilot:)),
        url,
        model,
        model_note: small(mtm, ""),
        exclude,
        off_for: form::value(mtm, ""),
        allowed: form::value(mtm, ""),
        revoke: build::button(mtm, t("Erlaubnisse zurücknehmen"), &this, sel!(idePredictionRevoke:)),
    };
    let groups = groups(mtm, &views);
    let _ = this.ivars().views.set(views);
    this.fill();
    this.load_models();
    *shown.shown.borrow_mut() = Some(this);
    form::page(mtm, &form::stack(mtm, &groups))
}

/// The page's groups: the provider, Copilot, the local server, and what never leaves the Mac.
fn groups(mtm: MainThreadMarker, views: &Views) -> Vec<Retained<NSView>> {
    let exclude_note = small(
        mtm,
        t("Muster für Dateinamen, durch Kommas getrennt, wie .env* oder *.pem"),
    );
    vec![
        form::grid(
            mtm,
            &[Row::new(mtm, t("Anbieter:"), &views.provider), Row::under(&views.about)],
        ),
        form::grid(
            mtm,
            &[
                Row::new(mtm, "Copilot:", &views.copilot),
                Row::under(&views.copilot_button),
            ],
        ),
        form::grid(
            mtm,
            &[
                Row::new(mtm, t("Adresse:"), &views.url),
                Row::new(mtm, t("Modell:"), &views.model),
                Row::under(&views.model_note),
            ],
        ),
        form::grid(
            mtm,
            &[
                Row::new(mtm, t("Nie senden:"), &views.exclude),
                Row::under(&exclude_note),
                Row::new(mtm, t("Sprachen:"), &views.off_for),
                Row::new(mtm, t("Erlaubnis:"), &views.allowed),
                Row::under(&views.revoke),
            ],
        ),
    ]
}

/// Shows `text` under the model, and the row only when there is something to say.
fn show_note(note: &NSTextField, text: &str) {
    note.setStringValue(&ns(text));
    form::show(note, !text.is_empty());
}

fn editors() -> ide_ui_editor::State {
    host().editor()
}

/// The folder whose Copilot the tab shows: the front window's, if it is trusted, else one Copilot runs for.
fn copilot_root() -> Option<PathBuf> {
    Workspace::frontmost()
        .filter(|w| w.is_trusted())
        .and_then(|w| w.project_root())
        .or_else(|| editors().predictions().copilot_roots().into_iter().next())
}

impl PredictionSettings {
    fn fill(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let chosen = editors().predictions().chosen();
        let index = Choice::ALL.iter().position(|c| *c == chosen.choice).unwrap_or(0);
        views.provider.selectItemAtIndex(isize::try_from(index).unwrap_or(0));
        let remote = chosen.local().filter(|local| !model::loopback(local.url()));
        views
            .about
            .setStringValue(&ns(&words::about(chosen.choice, remote.map(|local| local.url()))));
        let local = chosen.local().cloned();
        views.url.setEnabled(local.is_some());
        views.model.setEnabled(local.is_some());
        views.url.setStringValue(&ns(local.as_ref().map_or("", |l| l.url())));
        views
            .model
            .setStringValue(&ns(local.as_ref().map_or("", |l| l.model())));
        views.exclude.setStringValue(&ns(&chosen.exclude.join(", ")));
        views.off_for.setStringValue(&ns(&if chosen.off_for.is_empty() {
            t("Alle an; die Statusleiste des Editors schaltet eine Sprache aus.").to_string()
        } else {
            tf("Aus für: {}", &[&chosen.off_for.join(", ")])
        }));
        views.allowed.setStringValue(&ns(&if chosen.consent.is_empty() {
            t("Kein Anbieter außerhalb des Macs hat die Erlaubnis.").to_string()
        } else {
            tf("Erlaubt: {}", &[&chosen.consent.join(", ")])
        }));
        views.revoke.setEnabled(!chosen.consent.is_empty());
        self.fill_copilot();
        self.fill_model_note();
    }

    fn fill_copilot(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let on = editors().predictions().chosen().choice == Choice::Copilot;
        let root = copilot_root();
        let (text, action) = words::copilot_line(
            root.is_some(),
            root.as_deref().map(|root| editors().predictions().copilot_state(root)),
        );
        views.copilot.setStringValue(&ns(&text));
        views.copilot_button.setTitle(&ns(action.unwrap_or(t("Anmelden …"))));
        views.copilot_button.setEnabled(on && action.is_some());
    }

    fn copilot_pressed(&self) {
        let Some(root) = copilot_root() else { return };
        let cx = editors();
        match cx.predictions().copilot_state(&root) {
            CopilotState::NotStarted => provider::wake(&cx, &root),
            CopilotState::Failed(_) | CopilotState::Running(Some(Account::Unavailable(_))) => {
                provider::restart(&cx, &root);
            }
            CopilotState::Missing => provider::install(&cx, &root),
            CopilotState::Installing(_) => provider::cancel_install(&cx, &root),
            CopilotState::Running(Some(Account::NeedsSignIn)) => {
                ide_ui_editor::predict::sign_in_sheet(&cx, &root);
            }
            CopilotState::Running(Some(Account::SignedIn { .. } | Account::NoSubscription { .. })) => {
                if let Some(copilot) = provider::copilot(&cx, &root) {
                    copilot.sign_out(|signed_out| {
                        let Err(error) = signed_out else { return };
                        main_soon(move || {
                            if let Some(mtm) = MainThreadMarker::new() {
                                let title = t("Abmelden fehlgeschlagen");
                                ide_ui_common::alert::notice(mtm, "copilot-sign-out", title, &error.explain());
                            }
                        });
                    });
                }
            }
            _ => {}
        }
        self.fill_copilot();
    }

    fn fill_model_note(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let chosen = editors().predictions().chosen();
        let note = words::model_note(chosen.choice, chosen.local().map(|l| l.model()));
        show_note(&views.model_note, &note);
    }

    /// The user picked a provider: one outside the Mac asks for consent first and stays off without it.
    fn provider_chosen(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let index = usize::try_from(views.provider.indexOfSelectedItem()).unwrap_or(0);
        let choice = Choice::ALL.get(index).copied().unwrap_or_default();
        if !set_choice(choice) {
            return self.fill();
        }
        let chosen = editors().predictions().chosen();
        let state = self.ivars().state.upgrade();
        if !chosen.consented()
            && let Some(state) = state
            && let Some(window) = state.shown().map(|shown| shown.window().retain())
        {
            let tab = objc2::rc::Weak::from(self);
            // Declining keeps the choice without consent, so nothing goes out and the status bar says why.
            ide_ui_editor::predict::ask_consent(&window, provider::name(choice), move || {
                provider::consent(&editors());
                if let Some(this) = tab.load() {
                    this.fill();
                }
            });
        }
        if choice == Choice::Copilot
            && let Some(root) = copilot_root()
        {
            provider::wake(&editors(), &root);
        }
        self.fill();
        self.load_models();
    }

    fn store_local(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let local = Local::new(
            views.url.stringValue().to_string().trim(),
            views.model.stringValue().to_string().trim(),
        );
        let key = match editors().predictions().chosen().choice {
            Choice::Ollama => &model::OLLAMA,
            Choice::LmStudio => &model::LM_STUDIO,
            Choice::Off | Choice::Copilot => return,
        };
        let mut settings = Settings::load_user();
        let kept = ide_ui_common::unsaved::kept("saving the model for edit prediction", settings.set(key, &local));
        provider::settings_changed(&editors());
        if !kept {
            return self.fill();
        }
        self.fill_model_note();
    }

    fn store_exclusions(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let patterns = words::patterns(&views.exclude.stringValue().to_string());
        let mut settings = Settings::load_user();
        let kept = ide_ui_common::unsaved::kept(
            "saving the exclusions of edit prediction",
            settings.set(&model::EXCLUDE, &patterns),
        );
        provider::settings_changed(&editors());
        if !kept {
            self.fill();
        }
    }

    /// Asks the local server for its models off the main thread and offers them in the model field.
    fn load_models(&self) {
        let chosen = editors().predictions().chosen();
        let Some(local) = chosen.local().cloned() else { return };
        let choice = chosen.choice;
        let tab = MainThreadBound::new(objc2::rc::Weak::from(self), self.mtm());
        let started = ide_ui_common::util::spawn("prediction-models", move || {
            let models = match choice {
                Choice::Ollama => ide_predict::fim::Ollama::models(local.url()),
                _ => ide_predict::fim::LmStudio::models(local.url()),
            };
            ide_ui_common::util::main_soon(move || {
                let Some(this) = MainThreadMarker::new().and_then(|mtm| tab.get(mtm).load()) else {
                    return;
                };
                let Some(views) = this.ivars().views.get() else { return };
                views.model.removeAllItems();
                match models {
                    Ok(models) => {
                        for model in &models {
                            // SAFETY: The combo box takes any object as an item; a string is what it shows.
                            unsafe { views.model.addItemWithObjectValue(&ns(model)) };
                        }
                        *this.ivars().models.borrow_mut() = models;
                        this.fill_model_note();
                    }
                    Err(error) => show_note(&views.model_note, &ide_core::explain::Explain::explain(&error)),
                }
            });
        });
        if let Err(why) = started
            && let Some(views) = self.ivars().views.get()
        {
            show_note(&views.model_note, &why.0);
        }
    }
}

/// Keeps the provider `choice`; whether it was kept.
fn set_choice(choice: Choice) -> bool {
    let mut settings = Settings::load_user();
    let kept = ide_ui_common::unsaved::kept(
        "saving the provider of edit prediction",
        settings.set(&model::PROVIDER, &choice),
    );
    provider::settings_changed(&editors());
    kept
}

/// Shows the tab as the settings and the providers are now.
pub(crate) fn reload(shown: &PredictionShown) {
    let shown = shown.shown.borrow().clone();
    if let Some(this) = shown {
        this.fill();
    }
}
