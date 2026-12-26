//! Which provider answers an editor (E91): the one the settings name, Copilot started once per trusted folder through
//! the supervisor with the login shell's environment (E10, E22, E23) and installed only when the user asks, or a
//! fill-in-the-middle model under Ollama or LM Studio. Also the user's consent for a provider outside the Mac (E101).

use std::path::Path;
use std::sync::Arc;

use ide_core::settings::Settings;
use ide_predict::Provider;
use ide_predict::copilot::{self, Account, Copilot};
use ide_process::Supervisor;
use splat_i18n::{t, tf};

use crate::prediction::model::{self, Choice};
pub(crate) use crate::prediction::{Blocked, Slot};
pub use crate::prediction::{Chosen, CopilotState};
use crate::view::State;
use ide_ui_common::workspace_host::try_environment;

/// Reads the settings again after they changed, and lets the editors of `cx` follow.
pub fn settings_changed(cx: &State) {
    let p = cx.predictions();
    p.chosen.borrow_mut().take();
    p.local.borrow_mut().take();
    super::follow_settings(cx);
}

/// Keeps whether text goes to a provider outside the Mac unchecked while gitleaks is missing.
pub fn set_unchecked(cx: &State, unchecked: bool) {
    let mut settings = Settings::load_user();
    ide_ui_common::unsaved::kept(
        "saving whether edit prediction sends unchecked",
        settings.set(&model::UNCHECKED, &unchecked),
    );
    settings_changed(cx);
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
pub fn copilot(cx: &State, root: &Path) -> Option<Arc<Copilot>> {
    cx.predictions().copilot(root)
}

/// Starts Copilot's server for the trusted folder `root`, off the main thread, unless it is missing.
fn start(cx: &State, root: &Path) {
    if !crate::host::prediction_host().is_trusted(root) {
        return;
    }
    cx.predictions().insert_slot(root, Slot::Starting);
    let root = root.to_path_buf();
    let (failed, way) = (root.clone(), cx.way());
    if let Err(why) = crate::util::spawn("copilot-start", move || {
        let environment = try_environment(std::time::Duration::from_secs(10)).unwrap_or_default();
        let Some(program) = copilot::find(&ide_lsp::default_tools(), &environment) else {
            way.soon(move |cx| set_slot(cx, &root, Slot::Missing));
            return;
        };
        let tools = ide_lsp::default_tools();
        let node = ide_net::node::Resolver::new(Supervisor::global(), tools.clone()).major_found(&environment);
        copilot::remove_unused_packages(&tools, node);
        let (account_root, back) = (root.clone(), way.clone());
        let started = Copilot::start(Supervisor::global(), &program, &root, environment, move |account| {
            let root = account_root.clone();
            back.soon(move |cx| account_changed(cx, &root, account));
        });
        way.soon(move |cx| {
            let slot = match started {
                Ok(copilot) => Slot::Running(Arc::new(copilot)),
                Err(error) => Slot::Failed(tf(
                    "Copilot startet nicht: {}",
                    &[&ide_core::explain::Explain::explain(&error)],
                )),
            };
            set_slot(cx, &root, slot);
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
    crate::host::prediction_host().prediction_changed();
    if signed_in {
        super::ask_again(cx, root);
    }
}

/// Installs Copilot's server into the app's tools folder, after the user asked for it, then starts it for `root`.
pub fn install(cx: &State, root: &Path) {
    let cancel = ide_lsp::Cancel::new();
    set_slot(
        cx,
        root,
        Slot::Installing(cancel.clone(), t("Installiere …").to_string()),
    );
    let root = root.to_path_buf();
    let (failed, way) = (root.clone(), cx.way());
    if let Err(why) = crate::util::spawn("copilot-install", move || {
        let environment = try_environment(std::time::Duration::ZERO).unwrap_or_default();
        let installer = ide_lsp::Installer::new(
            Supervisor::global(),
            environment,
            ide_lsp::default_tools(),
            Arc::new(ide_net::Http::new("Copilot installer")),
        );
        let (progress_root, back) = (root.clone(), way.clone());
        let mut report = move |progress: ide_lsp::Progress| {
            if let ide_lsp::Progress::Output(line) = progress {
                let root = progress_root.clone();
                let line: String = line.chars().take(80).collect();
                back.soon(move |cx| {
                    if let Some(Slot::Installing(_, shown)) = cx.predictions().copilots.borrow_mut().get_mut(&root) {
                        *shown = tf("Installiere … {}", &[&line]);
                    }
                    super::follow_settings(cx);
                });
            }
        };
        let result = installer.install(copilot::INSTALL, &cancel, &mut report);
        way.soon(move |cx| match result {
            Ok(_) => {
                cx.predictions().remove_slot(&root);
                start(cx, &root);
                super::follow_settings(cx);
            }
            Err(error) => {
                ide_core::diag::report("installing Copilot", error.to_string());
                let why = ide_core::explain::Explain::explain(&error);
                set_slot(cx, &root, Slot::Failed(tf("Installation fehlgeschlagen: {}", &[&why])));
            }
        });
    }) {
        set_slot(cx, &failed, Slot::Failed(why.0));
    }
}

/// Stops the installation of Copilot for `root`, if one runs.
pub fn cancel_install(cx: &State, root: &Path) {
    if let Some(Slot::Installing(cancel, _)) = cx.predictions().copilots.borrow().get(root) {
        cancel.cancel();
    }
}

/// Starts Copilot for `root` if the settings choose it and nothing runs there yet, so its state can show.
pub fn wake(cx: &State, root: &Path) {
    let p = cx.predictions();
    if p.chosen().choice == Choice::Copilot && !p.copilots.borrow().contains_key(root) {
        start(cx, root);
    }
}

/// Starts Copilot for `root` anew after it failed or its server gave up.
pub fn restart(cx: &State, root: &Path) {
    drop(cx.predictions().forget_copilot(root));
    wake(cx, root);
    super::follow_settings(cx);
}

/// Keeps the user's consent for the provider the settings name.
pub fn consent(cx: &State) {
    let Some(id) = cx.predictions().chosen().consent_id() else {
        return;
    };
    let mut settings = Settings::load_user();
    let mut all = settings.get(&model::CONSENT);
    if !all.contains(&id) {
        all.push(id);
        ide_ui_common::unsaved::kept(
            "saving the consent for edit prediction",
            settings.set(&model::CONSENT, &all),
        );
    }
    settings_changed(cx);
}

/// Takes back every consent given, sending unchecked among them.
pub fn revoke_all(cx: &State) {
    let mut settings = Settings::load_user();
    ide_ui_common::unsaved::kept(
        "taking back the consent for edit prediction",
        settings.set(&model::CONSENT, &Vec::new()),
    );
    ide_ui_common::unsaved::kept("taking back sending unchecked", settings.set(&model::UNCHECKED, &false));
    cx.predictions().asked_consent.set(false);
    settings_changed(cx);
}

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
    use crate::prediction::Predictions;
    use crate::prediction::model::Local;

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
    fn a_failed_copilot_is_forgotten_with_its_account_to_start_anew() {
        let predictions = Predictions::default();
        let root = Path::new("/project");
        predictions.insert_slot(root, Slot::Failed("no node".into()));
        let down = Account::Unavailable("down".into());
        predictions.accounts.borrow_mut().insert(root.to_path_buf(), down);
        assert!(predictions.forget_copilot(root).is_some());
        assert_eq!(predictions.copilot_state(root), CopilotState::NotStarted);
        assert!(predictions.accounts.borrow().is_empty());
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
        settings_changed(&cx);
        assert!(cx.predictions().chosen.borrow().is_none());
        assert!(cx.predictions().local.borrow().is_none());
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
