//! Which provider answers an editor (E91): the one the settings name, Copilot started once per trusted folder through
//! the supervisor with the login shell's environment (E10, E22, E23) and installed only when the user asks, or a
//! fill-in-the-middle model under Ollama or LM Studio. Also the user's consent for a provider outside the Mac (E101).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::settings::Settings;
use ide_predict::Provider;
use ide_predict::copilot::{self, Account, Copilot};
use ide_process::Supervisor;
use splat_i18n::{t, tf};

use super::model::{self, Choice, Local};
use crate::State;
use crate::util::main_soon;
use ide_ui_common::workspace_host::try_environment;

/// The settings edit prediction follows, as last read.
#[derive(Debug, Clone, Default)]
pub struct Chosen {
    /// The provider.
    pub choice: Choice,
    /// The languages it is off for.
    pub off_for: Vec<String>,
    /// The patterns of files whose text never goes to a provider.
    pub exclude: Vec<String>,
    /// The model of Ollama.
    pub ollama: Option<Local>,
    /// The model of LM Studio.
    pub lm_studio: Option<Local>,
    /// The providers the user agreed to.
    pub consent: Vec<String>,
    /// Whether text may go to a provider outside the Mac unchecked while gitleaks is missing.
    pub unchecked: bool,
}

impl Chosen {
    fn load() -> Chosen {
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
type Made = (Choice, Local, Arc<dyn Provider>);

/// The providers of the app and what the editors asked them.
#[derive(Default)]
pub struct Predictions {
    chosen: RefCell<Option<Chosen>>,
    /// Counts questions, so that the answer to an older one is dropped.
    next: Cell<u64>,
    /// The provider of the self-test, in place of the settings'.
    forced: RefCell<Option<Arc<dyn Provider>>>,
    /// The local provider made for the settings it was made from.
    local: RefCell<Option<Made>>,
    copilots: RefCell<HashMap<PathBuf, Slot>>,
    accounts: RefCell<HashMap<PathBuf, Account>>,
    /// Whether this run already asked for consent from an editor, so typing does not ask again and again.
    pub(super) asked_consent: Cell<bool>,
    /// Whether the self-test's provider counts as one outside the Mac.
    forced_outside: Cell<bool>,
    /// The last secrets check of each file (R15).
    scans: super::guard::Scans,
    /// Whether this run already said that gitleaks is missing while text goes out unchecked.
    pub(super) told_missing: Cell<bool>,
}

impl Predictions {
    /// The settings as last read.
    pub fn chosen(&self) -> Chosen {
        self.chosen.borrow_mut().get_or_insert_with(Chosen::load).clone()
    }

    /// The id of the next question.
    pub(super) fn next_question(&self) -> u64 {
        self.next.set(self.next.get() + 1);
        self.next.get()
    }

    /// Where requests go: outside the Mac when the chosen provider needs consent or the self-test's counts as outside,
    /// and then whether the user chose to send unchecked while gitleaks is missing.
    pub(super) fn reach(&self) -> super::guard::Reach {
        let chosen = self.chosen();
        let outside = if self.forced() {
            self.forced_outside.get()
        } else {
            chosen.consent_id().is_some()
        };
        if outside {
            super::guard::Reach::Outside {
                unchecked: chosen.unchecked,
            }
        } else {
            super::guard::Reach::Here
        }
    }

    /// The last secrets check of each file.
    pub(super) fn scans(&self) -> super::guard::Scans {
        self.scans.clone()
    }

    /// Whether the self-test put a provider in place.
    pub(super) fn forced(&self) -> bool {
        self.forced.borrow().is_some()
    }

    /// Puts `slot` in place for `root`, handing back the slot it replaces once the map is no longer borrowed.
    fn insert_slot(&self, root: &Path, slot: Slot) -> Option<Slot> {
        self.copilots.borrow_mut().insert(root.to_path_buf(), slot)
    }

    /// Takes the slot of `root` out, handing it back once the map is no longer borrowed.
    fn remove_slot(&self, root: &Path) -> Option<Slot> {
        self.copilots.borrow_mut().remove(root)
    }
}

/// The settings as last read.
pub fn chosen() -> Chosen {
    crate::state().predictions().chosen()
}

/// Reads the settings again after they changed, and lets the editors follow.
pub fn settings_changed() {
    settings_changed_in(&crate::state());
}

/// Reads the settings again after they changed, and lets the editors of `cx` follow.
pub(super) fn settings_changed_in(cx: &State) {
    let p = cx.predictions();
    p.chosen.borrow_mut().take();
    p.local.borrow_mut().take();
    super::follow_settings(cx);
}

/// Keeps whether text goes to a provider outside the Mac unchecked while gitleaks is missing.
pub fn set_unchecked(unchecked: bool) {
    let mut settings = Settings::load_user();
    if let Err(error) = settings.set(&model::UNCHECKED, &unchecked) {
        ide_core::diag::report("saving whether edit prediction sends unchecked", error);
    }
    settings_changed();
}

/// The secrets check with gitleaks from the login shell's PATH, through the app's git; blocks, for worker threads.
pub fn gitleaks() -> super::guard::Scan {
    use super::guard::Verdict;
    Arc::new(|text: &str| {
        let Some(git) = ide_ui_git::git() else {
            return Verdict::Failed(t("Die Umgebung der Login-Shell fehlt.").to_string());
        };
        match git.scan_text(text) {
            Ok(ide_git::SecretScan::Clean) => Verdict::Clean,
            Ok(ide_git::SecretScan::NotInstalled) => Verdict::NotInstalled,
            Ok(ide_git::SecretScan::Found(_)) => Verdict::Found,
            Err(error) => Verdict::Failed(error.to_string()),
        }
    })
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

/// The provider for an editor in `root`, or why there is none now.
pub(super) fn provider(cx: &State, root: &Path) -> Result<Arc<dyn Provider>, Blocked> {
    let p = cx.predictions();
    let forced = p.forced.borrow().clone();
    if let Some(forced) = forced {
        return Ok(forced);
    }
    let chosen = p.chosen();
    if chosen.choice == Choice::Off {
        return Err(Blocked::Off);
    }
    if !chosen.consented() {
        return Err(Blocked::Consent);
    }
    match chosen.choice {
        Choice::Copilot => copilot_for(cx, root),
        _ => p.local_for(&chosen),
    }
}

fn copilot_for(cx: &State, root: &Path) -> Result<Arc<dyn Provider>, Blocked> {
    let answer = cx.predictions().copilot_answer(root);
    match answer {
        Some(answer) => answer,
        None => {
            start(cx, root);
            Err(Blocked::Busy(t("Copilot startet …").to_string()))
        }
    }
}

/// Copilot of `root`, once it runs.
pub fn copilot(root: &Path) -> Option<Arc<Copilot>> {
    crate::state().predictions().copilot(root)
}

/// Where Copilot stands for a folder, for the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopilotState {
    /// Nothing asked for it yet.
    NotStarted,
    /// Its server starts.
    Starting,
    /// It is not installed.
    Missing,
    /// It is being installed, with how far that is.
    Installing(String),
    /// It failed, for this reason.
    Failed(String),
    /// It runs, with the account it is signed in with.
    Running(Option<Account>),
}

/// Where Copilot of `root` stands now.
pub fn copilot_state(root: &Path) -> CopilotState {
    crate::state().predictions().copilot_state(root)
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
    fn local_for(&self, chosen: &Chosen) -> Result<Arc<dyn Provider>, Blocked> {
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
    fn copilot_answer(&self, root: &Path) -> Option<Result<Arc<dyn Provider>, Blocked>> {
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

    /// Where Copilot of `root` stands now.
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

/// The folders Copilot runs or starts for.
pub fn copilot_roots() -> Vec<PathBuf> {
    crate::state().predictions().copilot_roots()
}

/// Starts Copilot's server for the trusted folder `root`, off the main thread, unless it is missing.
fn start(cx: &State, root: &Path) {
    if !crate::host::tools().is_trusted(root) {
        return;
    }
    cx.predictions().insert_slot(root, Slot::Starting);
    let root = root.to_path_buf();
    let failed = root.clone();
    if let Err(why) = crate::util::spawn("copilot-start", move || {
        let environment = try_environment(std::time::Duration::from_secs(10)).unwrap_or_default();
        let Some(program) = copilot::find(&ide_lsp::default_tools(), &environment) else {
            main_soon(move || set_slot(&crate::state(), &root, Slot::Missing));
            return;
        };
        let account_root = root.clone();
        let started = Copilot::start(Supervisor::global(), &program, &root, environment, move |account| {
            let root = account_root.clone();
            main_soon(move || account_changed(&crate::state(), &root, account));
        });
        main_soon(move || {
            let slot = match started {
                Ok(copilot) => Slot::Running(Arc::new(copilot)),
                Err(error) => Slot::Failed(tf(
                    "Copilot startet nicht: {}",
                    &[&ide_core::explain::Explain::explain(&error)],
                )),
            };
            set_slot(&crate::state(), &root, slot);
        });
    }) {
        set_slot(cx, &failed, Slot::Failed(why.0));
    }
}

fn set_slot(cx: &State, root: &Path, slot: Slot) {
    cx.predictions().insert_slot(root, slot);
    super::follow_settings(cx);
}

fn account_changed(cx: &State, root: &Path, account: Account) {
    let signed_in = matches!(account, Account::SignedIn { .. });
    cx.predictions()
        .accounts
        .borrow_mut()
        .insert(root.to_path_buf(), account);
    super::follow_settings(cx);
    crate::host::tools().prediction_changed();
    if signed_in {
        super::ask_again(cx, root);
    }
}

/// Installs Copilot's server into the app's tools folder, after the user asked for it, then starts it for `root`.
pub fn install(root: &Path) {
    install_in(&crate::state(), root);
}

/// Installs Copilot's server as `install` does, with the context at hand.
pub(super) fn install_in(cx: &State, root: &Path) {
    let cancel = ide_lsp::Cancel::new();
    set_slot(
        cx,
        root,
        Slot::Installing(cancel.clone(), t("Installiere …").to_string()),
    );
    let root = root.to_path_buf();
    let failed = root.clone();
    if let Err(why) = crate::util::spawn("copilot-install", move || {
        let environment = try_environment(std::time::Duration::ZERO).unwrap_or_default();
        let installer = ide_lsp::Installer::new(
            Supervisor::global(),
            environment,
            ide_lsp::default_tools(),
            Arc::new(ide_net::Http::new("Copilot installer")),
        );
        let progress_root = root.clone();
        let mut report = move |progress: ide_lsp::Progress| {
            if let ide_lsp::Progress::Output(line) = progress {
                let root = progress_root.clone();
                let line: String = line.chars().take(80).collect();
                main_soon(move || {
                    let cx = crate::state();
                    if let Some(Slot::Installing(_, shown)) = cx.predictions().copilots.borrow_mut().get_mut(&root) {
                        *shown = tf("Installiere … {}", &[&line]);
                    }
                    super::follow_settings(&cx);
                });
            }
        };
        let result = installer.install(copilot::INSTALL, &cancel, &mut report);
        main_soon(move || {
            let cx = crate::state();
            match result {
                Ok(_) => {
                    cx.predictions().remove_slot(&root);
                    start(&cx, &root);
                    super::follow_settings(&cx);
                }
                Err(error) => {
                    ide_core::diag::report("installing Copilot", error.to_string());
                    set_slot(
                        &cx,
                        &root,
                        Slot::Failed(tf(
                            "Installation fehlgeschlagen: {}",
                            &[&ide_core::explain::Explain::explain(&error)],
                        )),
                    );
                }
            }
        });
    }) {
        set_slot(cx, &failed, Slot::Failed(why.0));
    }
}

/// Stops the installation of Copilot for `root`, if one runs.
pub fn cancel_install(root: &Path) {
    if let Some(Slot::Installing(cancel, _)) = crate::state().predictions().copilots.borrow().get(root) {
        cancel.cancel();
    }
}

/// Starts Copilot for `root` if the settings choose it and nothing runs there yet, so its state can show.
pub fn wake(root: &Path) {
    let cx = crate::state();
    let p = cx.predictions();
    if p.chosen().choice == Choice::Copilot && !p.copilots.borrow().contains_key(root) {
        start(&cx, root);
    }
}

/// Keeps the user's consent for the chosen provider.
pub fn consent() {
    consent_in(&crate::state());
}

/// Keeps the user's consent for the provider `cx` has chosen.
pub(super) fn consent_in(cx: &State) {
    let Some(id) = cx.predictions().chosen().consent_id() else {
        return;
    };
    let mut settings = Settings::load_user();
    let mut all = settings.get(&model::CONSENT);
    if !all.contains(&id) {
        all.push(id);
        if let Err(error) = settings.set(&model::CONSENT, &all) {
            ide_core::diag::report("saving the consent for edit prediction", error);
        }
    }
    settings_changed_in(cx);
}

/// Takes back every consent given, sending unchecked among them.
pub fn revoke_all() {
    let mut settings = Settings::load_user();
    if let Err(error) = settings.set(&model::CONSENT, &Vec::new()) {
        ide_core::diag::report("taking back the consent for edit prediction", error);
    }
    if let Err(error) = settings.set(&model::UNCHECKED, &false) {
        ide_core::diag::report("taking back sending unchecked", error);
    }
    let cx = crate::state();
    cx.predictions().asked_consent.set(false);
    settings_changed_in(&cx);
}

/// The provider's name for the user.
pub fn name(choice: Choice) -> &'static str {
    match choice {
        Choice::Off => t("Aus"),
        Choice::Copilot => "GitHub Copilot",
        Choice::Ollama => "Ollama",
        Choice::LmStudio => "LM Studio",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(choice: Choice, model: &str) -> Chosen {
        let local = Local {
            url: "http://127.0.0.1:11434".into(),
            model: model.into(),
        };
        Chosen {
            choice,
            ollama: Some(local.clone()),
            lm_studio: Some(local),
            ..Chosen::default()
        }
    }

    #[test]
    fn a_local_model_is_made_once_for_its_settings_and_anew_when_they_change() {
        let predictions = Predictions::default();
        let first = predictions.local_for(&chosen(Choice::Ollama, "qwen")).unwrap();
        let again = predictions.local_for(&chosen(Choice::Ollama, "qwen")).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        let other = predictions.local_for(&chosen(Choice::Ollama, "llama")).unwrap();
        assert!(!Arc::ptr_eq(&first, &other));
        let studio = predictions.local_for(&chosen(Choice::LmStudio, "llama")).unwrap();
        assert_ne!(studio.name(), other.name());
    }

    #[test]
    fn without_a_local_model_there_is_nothing_to_ask() {
        let predictions = Predictions::default();
        let unnamed = predictions.local_for(&chosen(Choice::Ollama, "  ")).err();
        assert_eq!(
            unnamed,
            Some(Blocked::Unavailable(
                t("Kein Modell gewählt – in den Einstellungen unter „Vorhersage“").to_string()
            ))
        );
        assert_eq!(
            predictions.local_for(&chosen(Choice::Copilot, "x")).err(),
            Some(Blocked::Off)
        );
    }

    #[test]
    fn copilot_says_why_it_cannot_answer_yet() {
        let predictions = Predictions::default();
        let root = Path::new("/project");
        assert!(predictions.copilot_answer(root).is_none());
        assert_eq!(predictions.copilot_state(root), CopilotState::NotStarted);
        let cases = [
            (
                Slot::Starting,
                Blocked::Busy(t("Copilot startet …").to_string()),
                CopilotState::Starting,
            ),
            (Slot::Missing, Blocked::Missing, CopilotState::Missing),
            (
                Slot::Installing(ide_lsp::Cancel::new(), "40 %".into()),
                Blocked::Busy("40 %".into()),
                CopilotState::Installing("40 %".into()),
            ),
            (
                Slot::Failed("no node".into()),
                Blocked::Unavailable("no node".into()),
                CopilotState::Failed("no node".into()),
            ),
        ];
        for (slot, blocked, state) in cases {
            predictions.copilots.borrow_mut().insert(root.to_path_buf(), slot);
            assert_eq!(predictions.copilot_answer(root).map(Result::err), Some(Some(blocked)));
            assert_eq!(predictions.copilot_state(root), state);
        }
    }

    #[test]
    fn consent_is_needed_only_for_a_provider_outside_the_mac() {
        let local = chosen(Choice::Ollama, "qwen");
        assert_eq!(local.consent_id(), None);
        assert!(local.consented());
        let mut copilot = chosen(Choice::Copilot, "");
        assert_eq!(copilot.local(), None);
        assert!(!copilot.consented());
        copilot.consent = vec!["copilot".into()];
        assert!(copilot.consented());
        assert_eq!(name(Choice::LmStudio), "LM Studio");
        assert_eq!(name(Choice::Off), t("Aus"));
    }

    fn with_chosen(chosen: Chosen) -> State {
        let cx = State::default();
        *cx.predictions().chosen.borrow_mut() = Some(chosen);
        cx
    }

    #[test]
    fn an_editor_gets_no_provider_while_prediction_is_off_or_lacks_consent() {
        let root = Path::new("/project");
        let off = with_chosen(chosen(Choice::Off, "qwen"));
        assert_eq!(provider(&off, root).err(), Some(Blocked::Off));
        let unconsented = with_chosen(chosen(Choice::Copilot, ""));
        assert_eq!(provider(&unconsented, root).err(), Some(Blocked::Consent));
        let mut remote = chosen(Choice::Ollama, "qwen");
        remote.ollama = Some(Local {
            url: "http://gpu.example:11434".into(),
            model: "qwen".into(),
        });
        let remote = with_chosen(remote);
        assert_eq!(provider(&remote, root).err(), Some(Blocked::Consent));
    }

    #[test]
    fn an_editor_gets_the_local_model_once_and_the_self_tests_provider_before_any() {
        let root = Path::new("/project");
        let cx = with_chosen(chosen(Choice::LmStudio, "llama"));
        let first = provider(&cx, root).ok().unwrap();
        let again = provider(&cx, root).ok().unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        let forced: Arc<dyn Provider> = Arc::new(ide_predict::fim::Ollama::new("http://127.0.0.1:1", "forced"));
        *cx.predictions().forced.borrow_mut() = Some(forced.clone());
        assert!(cx.predictions().forced());
        assert!(Arc::ptr_eq(&provider(&cx, root).ok().unwrap(), &forced));
    }

    #[test]
    fn copilot_that_is_known_to_be_missing_is_not_started_again() {
        let root = Path::new("/project");
        let mut copilot = chosen(Choice::Copilot, "");
        copilot.consent = vec!["copilot".into()];
        let cx = with_chosen(copilot);
        set_slot(&cx, root, Slot::Missing);
        assert_eq!(provider(&cx, root).err(), Some(Blocked::Missing));
        assert_eq!(cx.predictions().copilot_roots(), vec![root.to_path_buf()]);
        assert!(cx.predictions().copilot(root).is_none());
    }

    #[test]
    fn requests_reach_outside_the_mac_only_for_a_provider_that_needs_consent() {
        let local = with_chosen(chosen(Choice::Ollama, "qwen"));
        assert_eq!(local.predictions().reach(), ide_predict::guard::Reach::Here);
        let mut copilot = chosen(Choice::Copilot, "");
        copilot.unchecked = true;
        let outside = with_chosen(copilot);
        assert_eq!(
            outside.predictions().reach(),
            ide_predict::guard::Reach::Outside { unchecked: true }
        );
        let forced: Arc<dyn Provider> = Arc::new(ide_predict::fim::Ollama::new("http://127.0.0.1:1", "forced"));
        *outside.predictions().forced.borrow_mut() = Some(forced.clone());
        assert_eq!(
            outside.predictions().reach(),
            ide_predict::guard::Reach::Here,
            "the self-test's provider is here"
        );
        *local.predictions().forced.borrow_mut() = Some(forced);
        local.predictions().forced_outside.set(true);
        assert_eq!(
            local.predictions().reach(),
            ide_predict::guard::Reach::Outside { unchecked: false }
        );
    }

    #[test]
    fn every_question_gets_a_newer_id() {
        let predictions = Predictions::default();
        assert_eq!(predictions.next_question(), 1);
        assert_eq!(predictions.next_question(), 2);
        let _ = predictions.scans();
    }

    #[test]
    fn a_replaced_or_removed_slot_comes_back() {
        let predictions = Predictions::default();
        let root = Path::new("/project");
        assert!(predictions.insert_slot(root, Slot::Starting).is_none());
        let old = predictions.insert_slot(root, Slot::Failed("gone".into()));
        assert!(matches!(old, Some(Slot::Starting)));
        assert!(matches!(predictions.remove_slot(root), Some(Slot::Failed(why)) if why == "gone"));
        assert!(predictions.remove_slot(root).is_none());
        assert!(predictions.copilot_roots().is_empty());
    }

    #[test]
    fn changed_settings_are_read_again_and_the_local_model_made_anew() {
        let cx = with_chosen(chosen(Choice::Ollama, "qwen"));
        let chosen = cx.predictions().chosen();
        assert!(cx.predictions().local_for(&chosen).is_ok());
        assert!(cx.predictions().local.borrow().is_some());
        settings_changed_in(&cx);
        assert!(cx.predictions().chosen.borrow().is_none());
        assert!(cx.predictions().local.borrow().is_none());
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
