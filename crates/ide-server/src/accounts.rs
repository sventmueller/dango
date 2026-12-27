//! The agents' accounts a server without a Mac keeps on its own machine (E575): its sessions, orders and automations
//! run with the active one, and another takes over at a limit where the user wants that. Only subscriptions, as an API
//! key would have to lie in the open there.

use std::sync::{MutexGuard, OnceLock};
use std::time::SystemTime;

use ide_accounts::wire::{AccountList, Added, AgentAccounts, Call, ListedAccount};
use ide_accounts::{AUTOMATIC, switching};
use ide_core::explain::Explained;
use ide_core::settings::Settings;
use ide_core::sync::LockRepairing;
use ide_leitstand::wire::AccountLimit;
use ide_secrets::NotReady;
use ide_session::accounts::{Account, Chosen, Harness, Kind};
use ide_wire::{Content, Refusal, refusal};
use splat_i18n::t;

/// The accounts this server keeps; without settings it keeps none, as on a Mac, where the app does.
#[derive(Default)]
pub(crate) struct Accounts(OnceLock<std::sync::Mutex<Settings>>);

fn unwritten(why: &std::io::Error) -> Refusal {
    Refusal::coded(refusal::FAILED, why.to_string())
}

impl Accounts {
    /// Keeps accounts in `settings` from now on.
    pub(crate) fn keep_in(&self, settings: Settings) {
        let _ = self.0.set(std::sync::Mutex::new(settings));
    }

    pub(crate) fn are_kept(&self) -> bool {
        self.0.get().is_some()
    }

    fn settings(&self) -> Option<MutexGuard<'_, Settings>> {
        Some(self.0.get()?.lock_repairing("the accounts", |_| {}))
    }

    /// The account new sessions of `harness` run with; none for the agent's own login.
    pub(crate) fn chosen(&self, harness: Harness) -> Option<Chosen> {
        ide_accounts::chosen(&*self.settings()?, &NotReady, harness)
    }

    /// Account `id` of `harness` used up its plan until `resets`; the name of the account that takes over, if any.
    pub(crate) fn limit_reached(&self, harness: Harness, id: &str, resets: Option<SystemTime>) -> Option<String> {
        switching::taken_over(&mut *self.settings()?, (harness, id), switching::Used::Plan, resets)
    }

    /// [`Self::limit_reached`] for orders.
    pub(crate) fn order_limit_reached(&self, limit: &AccountLimit) -> Option<String> {
        let spent = (limit.agent.as_str(), limit.account.as_str());
        switching::taken_over_from(&mut *self.settings()?, spent, limit.orders_share, limit.resets)
    }

    /// The id of the active account of `harness`.
    pub(crate) fn active(&self, harness: Harness) -> Option<String> {
        Some(ide_accounts::active(&*self.settings()?, harness).id)
    }

    /// Whether another subscription takes over at a limit.
    pub(crate) fn switch(&self) -> bool {
        self.settings().is_some_and(|settings| settings.get(&AUTOMATIC))
    }

    /// Answers `call`, a new account sharing the agent's settings under the login shell's environment `env`.
    pub(crate) fn answer(&self, call: Call, env: &[(String, String)]) -> Result<Content, Refusal> {
        let Some(mut settings) = self.settings() else {
            return Err(crate::calls::no_addon(ide_wire::capability::ACCOUNTS));
        };
        let settings = &mut *settings;
        let changed = match call {
            Call::List {} => Ok(()),
            Call::Add { agent, name, .. } => return add(settings, harness_of(&agent)?, &name, env),
            Call::Rename { agent, account, name } => {
                ide_accounts::rename(settings, harness_of(&agent)?, &account, &name)
            }
            Call::Remove { agent, account } => remove(settings, harness_of(&agent)?, &account),
            Call::Activate { agent, account } => ide_accounts::activate(settings, harness_of(&agent)?, &account),
            Call::SetAutomatic { on } => settings.set(&AUTOMATIC, &on),
        };
        changed.map_err(|why| unwritten(&why))?;
        content(&listed(settings))
    }
}

fn content(answer: &impl serde::Serialize) -> Result<Content, Refusal> {
    Content::of(answer).map_err(|error| Refusal::coded(refusal::FAILED, error.to_string()))
}

fn harness_of(id: &str) -> Result<Harness, Refusal> {
    (Harness::ALL.into_iter())
        .find(|harness| harness.id() == id)
        .ok_or_else(|| Refusal::coded(refusal::GONE, format!("the server keeps no accounts of `{id}`")))
}

fn listed(settings: &Settings) -> AccountList {
    let now = SystemTime::now();
    let account = |account: Account| ListedAccount {
        own: account.is_own(),
        waits_until: switching::waits_until(settings, &account, now),
        id: account.id,
        name: account.name,
    };
    let agents = Harness::ALL.into_iter().map(|harness| AgentAccounts {
        agent: harness.id().to_owned(),
        name: ide_accounts::agent_name(harness).to_owned(),
        active: ide_accounts::active(settings, harness).id,
        accounts: ide_accounts::all(settings, harness).into_iter().map(account).collect(),
    });
    AccountList {
        automatic: settings.get(&AUTOMATIC),
        agents: agents.collect(),
    }
}

/// Adds a subscription of `harness`, whose folder shares the user's settings of the agent, and has new sessions run
/// with it.
fn add(settings: &mut Settings, harness: Harness, name: &str, env: &[(String, String)]) -> Result<Content, Refusal> {
    let refused = |why: Explained| Refusal::coded(refusal::FAILED, why.0);
    if name.trim().is_empty() {
        return Err(refused(Explained(t("Das Konto braucht einen Namen.").to_owned())));
    }
    let account = ide_accounts::add(settings, &NotReady, harness, name, Kind::Login, None)
        .map_err(|not_added| refused(not_added.why))?;
    let Some(folder) = account.folder(&ide_accounts::folder(harness)) else {
        return Err(Refusal::of(refusal::FAILED));
    };
    let shared = ide_session::accounts::share(harness, &folder, &harness.user_folder(env), &ide_core::home())
        .and_then(|()| settings.set(&ide_accounts::ENABLED, &true))
        .and_then(|()| ide_accounts::activate(settings, harness, &account.id));
    if let Err(why) = shared {
        if let Err(left) = remove(settings, harness, &account.id) {
            ide_core::diag::report("taking back an agent's account", left);
        }
        return Err(unwritten(&why));
    }
    content(&Added {
        sign_in: ide_accounts::sign_in_line_away(harness, &folder),
        account: account.id,
    })
}

/// Forgets account `id` of `harness` with its login; what its folder shares are links, whose targets stay.
fn remove(settings: &mut Settings, harness: Harness, id: &str) -> std::io::Result<()> {
    let Some(removed) = ide_accounts::remove(settings, harness, id)? else {
        return Ok(());
    };
    if let Some(folder) = removed.account.folder(&ide_accounts::folder(harness))
        && folder.exists()
    {
        std::fs::remove_dir_all(folder)?;
    }
    removed.still_active.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(name: &str) -> (Accounts, ide_core::testing::Scratch, String) {
        let dir = ide_core::testing::Scratch::new(name);
        let mut settings = Settings::load(dir.path().join("settings.json"));
        let work = ide_accounts::add(&mut settings, &NotReady, Harness::Claude, "Work", Kind::Login, None).unwrap();
        settings.set(&ide_accounts::ENABLED, &true).unwrap();
        let accounts = Accounts::default();
        accounts.keep_in(settings);
        (accounts, dir, work.id)
    }

    fn list(accounts: &Accounts, call: Call) -> AccountList {
        accounts.answer(call, &[]).unwrap().read().unwrap()
    }

    #[test]
    fn a_server_that_keeps_none_has_no_such_add_on() {
        let accounts = Accounts::default();
        assert!(accounts.answer(Call::List {}, &[]).is_err());
        assert!(accounts.chosen(Harness::Claude).is_none());
        assert!(accounts.limit_reached(Harness::Claude, "own", None).is_none());
    }

    #[test]
    fn the_ticked_switch_hands_over_and_the_list_says_who_waits() {
        let (accounts, _dir, work) = kept("server-accounts");
        assert!(
            accounts.limit_reached(Harness::Claude, "own", None).is_none(),
            "not ticked"
        );
        assert!(list(&accounts, Call::SetAutomatic { on: true }).automatic);
        assert_eq!(
            accounts.limit_reached(Harness::Claude, "own", None).as_deref(),
            Some("Work")
        );
        let claude = list(&accounts, Call::List {}).agents.remove(0);
        assert_eq!(
            (claude.agent.as_str(), claude.active.as_str()),
            ("claude", work.as_str())
        );
        assert!(claude.accounts[0].own && claude.accounts[0].waits_until.is_some());
        assert_eq!(claude.accounts[1].waits_until, None);
        assert_eq!(
            accounts.chosen(Harness::Claude).map(|c| c.account.id.clone()),
            Some(work)
        );
    }

    #[test]
    fn an_account_is_chosen_named_and_forgotten() {
        let (accounts, _dir, work) = kept("server-accounts-change");
        let agent = || "claude".to_owned();
        let named = Call::Rename {
            agent: agent(),
            account: work.clone(),
            name: "Firma".into(),
        };
        assert_eq!(list(&accounts, named).agents[0].accounts[1].name, "Firma");
        let chosen = Call::Activate {
            agent: agent(),
            account: work.clone(),
        };
        assert_eq!(list(&accounts, chosen).agents[0].active, work);
        let forgotten = Call::Remove {
            agent: agent(),
            account: work,
        };
        let left = list(&accounts, forgotten).agents.remove(0);
        assert_eq!((left.accounts.len(), left.active.as_str()), (1, "own"));
        let unknown = Call::Activate {
            agent: "gemini".into(),
            account: "own".into(),
        };
        assert!(accounts.answer(unknown, &[]).is_err());
    }
}
