//! What edit prediction holds, for the app and for each editor (E92): the providers with the settings they follow, the
//! question under way and the proposal on view.

pub(crate) mod links;
pub mod model;
pub(crate) mod question;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::settings::Settings;
use ide_predict::copilot::{Account, Copilot};
use ide_predict::{Provider, guard};
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSButton, NSTextField};
use splat_i18n::{t, tf};

use model::{Choice, Local, Proposal};

/// What edit prediction knows about one editor.
#[derive(Default)]
pub(crate) struct ViewState {
    /// The proposal on view, with the provider that made it.
    pub(crate) shown: Option<(Proposal, Arc<dyn Provider>)>,
    pub(crate) questions: question::Questions,
    /// Set while the editor itself moves the caret or edits for a proposal, which then neither drops nor asks.
    pub(crate) quiet: bool,
    /// What the provider last said instead of proposals, for the status bar.
    pub(crate) note: Option<String>,
    /// What the secrets check said once, shown until the next edit.
    pub(crate) warning: Option<String>,
    /// Why no text of the file goes out, which only a look at the disk told.
    pub(crate) barred: Option<String>,
    /// The provider outside the Mac requests wait for while gitleaks is missing, as the status bar last said.
    pub(crate) held: Option<&'static str>,
    pub(crate) parts: Parts,
}

/// The views a proposal and the status bar use.
#[derive(Default)]
pub(crate) struct Parts {
    pub(crate) boxed: Option<Retained<NSBox>>,
    pub(crate) field: Option<Retained<NSTextField>>,
    /// The range of the text marked as changing, in UTF-16 code units.
    pub(crate) marked: Option<Range<usize>>,
    pub(crate) button: Option<Retained<NSButton>>,
}

/// The settings edit prediction follows, as last read.
#[derive(Debug, Clone, Default)]
pub struct Chosen {
    pub choice: Choice,
    /// The languages it is off for.
    pub off_for: Vec<String>,
    /// The patterns of files whose text never goes to a provider.
    pub exclude: Vec<String>,
    pub ollama: Option<Local>,
    pub lm_studio: Option<Local>,
    /// The providers the user agreed to.
    pub consent: Vec<String>,
    /// Whether text may go to a provider outside the Mac unchecked while gitleaks is missing.
    pub unchecked: bool,
}

impl Chosen {
    pub(crate) fn load() -> Chosen {
        let settings = Settings::load_user();
        Chosen {
            choice: settings.get(&model::PROVIDER),
            off_for: settings.get(&model::OFF_FOR),
            exclude: settings.get(&model::EXCLUDE),
            ollama: Some(settings.get(&model::OLLAMA)),
            lm_studio: Some(settings.get(&model::LM_STUDIO)),
            consent: settings.get(&model::CONSENT),
            unchecked: settings.get(&model::UNCHECKED),
        }
    }

    /// The local model the choice names, if it is one.
    pub fn local(&self) -> Option<&Local> {
        match self.choice {
            Choice::Ollama => self.ollama.as_ref(),
            Choice::LmStudio => self.lm_studio.as_ref(),
            Choice::Off | Choice::Copilot => None,
        }
    }

    /// The name the consent for the chosen provider is kept under, when it needs one.
    pub(crate) fn consent_id(&self) -> Option<String> {
        model::consent_id(self.choice, self.local())
    }

    /// Whether the chosen provider may get text: it needs no consent, or has it.
    pub fn consented(&self) -> bool {
        self.consent_id().is_none_or(|id| self.consent.contains(&id))
    }
}

/// Copilot for one folder.
pub(crate) enum Slot {
    Starting,
    Running(Arc<Copilot>),
    /// Its server is not installed.
    Missing,
    /// Being installed, with how to stop it and what it does now.
    Installing(ide_lsp::Cancel, String),
    Failed(String),
}

/// A local provider with the choice and model it was made for.
pub(crate) type Made = (Choice, Local, Arc<dyn Provider>);

/// The providers of the app and what the editors asked them.
#[derive(Default)]
pub struct Predictions {
    pub(crate) chosen: RefCell<Option<Chosen>>,
    /// Counts questions, so that the answer to an older one is dropped.
    pub(crate) next: Cell<u64>,
    /// The provider of the self-test, in place of the settings'.
    pub(crate) forced: RefCell<Option<Arc<dyn Provider>>>,
    /// The local provider made for the settings it was made from.
    pub(crate) local: RefCell<Option<Made>>,
    pub(crate) copilots: RefCell<HashMap<PathBuf, Slot>>,
    pub(crate) accounts: RefCell<HashMap<PathBuf, Account>>,
    /// Whether this run already asked for consent from an editor, so typing does not ask again and again.
    pub(crate) asked_consent: Cell<bool>,
    /// Whether the self-test's provider counts as one outside the Mac.
    pub(crate) forced_outside: Cell<bool>,
    /// The last secrets check of each file.
    pub(crate) scans: guard::Scans,
    /// Whether this run already said that gitleaks is missing while text goes out unchecked.
    pub(crate) told_missing: Cell<bool>,
}

impl Predictions {
    /// The settings as last read.
    pub fn chosen(&self) -> Chosen {
        self.chosen.borrow_mut().get_or_insert_with(Chosen::load).clone()
    }

    pub(crate) fn next_question(&self) -> u64 {
        self.next.set(self.next.get() + 1);
        self.next.get()
    }

    /// Where requests go: outside the Mac when the chosen provider needs consent or the self-test's counts as outside,
    /// and then whether the user chose to send unchecked while gitleaks is missing.
    pub(crate) fn reach(&self) -> guard::Reach {
        let chosen = self.chosen();
        let outside = if self.forced() {
            self.forced_outside.get()
        } else {
            chosen.consent_id().is_some()
        };
        if outside {
            guard::Reach::Outside {
                unchecked: chosen.unchecked,
            }
        } else {
            guard::Reach::Here
        }
    }

    pub(crate) fn scans(&self) -> guard::Scans {
        self.scans.clone()
    }

    /// Whether the self-test put a provider in place.
    pub(crate) fn forced(&self) -> bool {
        self.forced.borrow().is_some()
    }

    /// Puts `slot` in place for `root`, handing back the slot it replaces once the map is no longer borrowed.
    pub(crate) fn insert_slot(&self, root: &Path, slot: Slot) -> Option<Slot> {
        self.copilots.borrow_mut().insert(root.to_path_buf(), slot)
    }

    /// Takes the slot of `root` out, handing it back once the map is no longer borrowed.
    pub(crate) fn remove_slot(&self, root: &Path) -> Option<Slot> {
        self.copilots.borrow_mut().remove(root)
    }

    /// Forgets the Copilot of `root` and its account, so that it can start anew, handing its slot back like
    /// `remove_slot`.
    pub(crate) fn forget_copilot(&self, root: &Path) -> Option<Slot> {
        self.accounts.borrow_mut().remove(root);
        self.remove_slot(root)
    }
}

/// What keeps an editor from proposals, for its status bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Blocked {
    Off,
    /// Not set up or not reachable, in the user's words.
    Unavailable(String),
    /// Copilot is not installed; the status bar offers to install it.
    Missing,
    SignIn,
    Consent,
    Busy(String),
}

/// Where Copilot stands for a folder, for the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopilotState {
    /// Nothing asked for it yet.
    NotStarted,
    Starting,
    Missing,
    /// It is being installed, with how far that is.
    Installing(String),
    Failed(String),
    /// It runs, with the account it is signed in with.
    Running(Option<Account>),
}

impl Predictions {
    /// Copilot of `root`, once it runs.
    pub fn copilot(&self, root: &Path) -> Option<Arc<Copilot>> {
        match self.copilots.borrow().get(root) {
            Some(Slot::Running(copilot)) => Some(copilot.clone()),
            _ => None,
        }
    }

    /// The folders Copilot runs or starts for.
    pub fn copilot_roots(&self) -> Vec<PathBuf> {
        self.copilots.borrow().keys().cloned().collect()
    }

    /// The local provider `chosen` names, made once for the settings it was made from.
    pub(crate) fn local_for(&self, chosen: &Chosen) -> Result<Arc<dyn Provider>, Blocked> {
        let Some(local) = chosen.local().cloned() else {
            return Err(Blocked::Off);
        };
        if local.model.trim().is_empty() {
            return Err(Blocked::Unavailable(
                t("Kein Modell gewählt – in den Einstellungen unter „Vorhersage“").to_string(),
            ));
        }
        let mut cell = self.local.borrow_mut();
        if let Some((choice, made, provider)) = cell.as_ref()
            && *choice == chosen.choice
            && *made == local
        {
            return Ok(provider.clone());
        }
        let provider: Arc<dyn Provider> = match chosen.choice {
            Choice::Ollama => Arc::new(ide_predict::fim::Ollama::new(&local.url, &local.model)),
            _ => Arc::new(ide_predict::fim::LmStudio::new(&local.url, &local.model)),
        };
        *cell = Some((chosen.choice, local, provider.clone()));
        Ok(provider)
    }

    /// Copilot of `root` for an editor, or why it cannot answer; `None` while nothing runs or starts for `root`.
    pub(crate) fn copilot_answer(&self, root: &Path) -> Option<Result<Arc<dyn Provider>, Blocked>> {
        let running: Arc<dyn Provider> = match self.copilots.borrow().get(root)? {
            Slot::Running(copilot) => copilot.clone(),
            Slot::Starting => return Some(Err(Blocked::Busy(t("Copilot startet …").to_string()))),
            Slot::Missing => return Some(Err(Blocked::Missing)),
            Slot::Installing(_, progress) => return Some(Err(Blocked::Busy(progress.clone()))),
            Slot::Failed(message) => return Some(Err(Blocked::Unavailable(message.clone()))),
        };
        Some(match self.accounts.borrow().get(root).cloned() {
            Some(Account::SignedIn { .. }) => Ok(running),
            Some(Account::NeedsSignIn) => Err(Blocked::SignIn),
            Some(Account::NoSubscription { user }) => {
                Err(Blocked::Unavailable(tf("Copilot: {} hat kein Copilot-Abo", &[&user])))
            }
            Some(Account::Unavailable(message)) => Err(Blocked::Unavailable(message)),
            Some(Account::Starting) | None => Err(Blocked::Busy(t("Copilot startet …").to_string())),
        })
    }

    pub fn copilot_state(&self, root: &Path) -> CopilotState {
        let account = self.accounts.borrow().get(root).cloned();
        match self.copilots.borrow().get(root) {
            None => CopilotState::NotStarted,
            Some(Slot::Starting) => CopilotState::Starting,
            Some(Slot::Missing) => CopilotState::Missing,
            Some(Slot::Installing(_, progress)) => CopilotState::Installing(progress.clone()),
            Some(Slot::Failed(message)) => CopilotState::Failed(message.clone()),
            Some(Slot::Running(_)) => CopilotState::Running(account),
        }
    }
}
