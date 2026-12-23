//! The agent accounts this Mac offers the iPhone (E238), and the commands that switch them and read their usage.

use ide_companion::{AccountShown, Accounts, AgentAccounts, UsageShown};
use ide_session::accounts::{Account, Kind};
use splat_i18n::t;

use crate::Answer;
use crate::host::{KeptAccounts, accounts_host};

/// The accounts as the snapshot carries them, their commands named by `prefix`; none while the app offers none.
pub(crate) fn shown(prefix: &str) -> Option<Accounts> {
    let kept = accounts_host().accounts();
    if kept.is_empty() {
        return None;
    }
    let agents = ide_ui_agent::state();
    let usage = |account: &Account| usage_of(account, |key| ide_ui_agent::account_usage(&agents, key));
    Some(view(prefix, &kept, usage))
}

fn view(prefix: &str, kept: &[KeptAccounts], usage: impl Fn(&Account) -> Vec<UsageShown>) -> Accounts {
    Accounts {
        target: Accounts::target_of(prefix),
        agents: (kept.iter())
            .map(|agent| AgentAccounts {
                agent: agent.harness.id().to_owned(),
                name: agent.name.clone(),
                accounts: (agent.all.iter())
                    .map(|account| AccountShown {
                        id: account.id.clone(),
                        name: account.name.clone(),
                        active: account.id == agent.active,
                        key: account.kind == Kind::ApiKey,
                        usage: usage(account),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The plan's windows of a login as `read` reports them; an API key has none.
fn usage_of(
    account: &Account,
    read: impl FnOnce(&str) -> Option<(std::time::SystemTime, Vec<ide_ui_agent::UsageWindowShare>)>,
) -> Vec<UsageShown> {
    if account.kind == Kind::ApiKey {
        return Vec::new();
    }
    let windows = read(&account.usage_key())
        .map(|(_, windows)| windows)
        .unwrap_or_default();
    (windows.into_iter())
        .map(|window| UsageShown {
            percent: percent(window.used),
            window: window.name,
        })
        .collect()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0 to 100 before the cast"
)]
fn percent(share: f64) -> u8 {
    (share * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Makes account `account` of agent `agent` the one its new sessions run with, refused for one the app no longer has.
pub(crate) fn use_account(agent: &str, account: &str, answer: Answer) {
    let known = (accounts_host().accounts().into_iter())
        .find(|kept| kept.harness.id() == agent)
        .filter(|kept| kept.all.iter().any(|a| a.id == account));
    let Some(kept) = known else {
        return answer.refuse(t("Das Konto gibt es auf dem Mac nicht mehr."));
    };
    accounts_host().use_account(kept.harness, account);
    crate::changed();
    answer.done(Ok(()));
}

/// Reads the usage of every login whose report is old; each answer renews the snapshot through the app.
pub(crate) fn read_usage(answer: Answer) {
    for kept in accounts_host().accounts() {
        for account in kept.all.iter().filter(|a| a.kind == Kind::Login) {
            accounts_host().read_usage(account);
        }
    }
    answer.done(Ok(()));
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use ide_session::accounts::{Harness, OWN};
    use ide_ui_agent::UsageWindowShare;

    use super::*;

    fn account(id: &str, kind: Kind) -> Account {
        Account {
            id: id.into(),
            name: id.to_uppercase(),
            kind,
            harness: Harness::Claude,
        }
    }

    #[test]
    fn the_view_marks_the_active_account_and_carries_the_usage_of_logins() {
        let kept = [KeptAccounts {
            harness: Harness::Claude,
            name: "Claude".into(),
            all: vec![account(OWN, Kind::Login), account("work", Kind::ApiKey)],
            active: "work".into(),
        }];
        let view = view("mac", &kept, |account| {
            usage_of(account, |_| {
                let window = |name: &str, used| UsageWindowShare {
                    name: name.into(),
                    used,
                    resets: None,
                };
                Some((
                    SystemTime::now(),
                    vec![window("five_hour", 0.234), window("seven_day", 1.5)],
                ))
            })
        });
        assert_eq!(view.target, Accounts::target_of("mac"));
        let agent = &view.agents[0];
        assert_eq!((agent.agent.as_str(), agent.name.as_str()), ("claude", "Claude"));
        let (own, work) = (&agent.accounts[0], &agent.accounts[1]);
        assert!(!own.active && work.active);
        assert!(!own.key && work.key);
        let percents: Vec<(&str, u8)> = own.usage.iter().map(|u| (u.window.as_str(), u.percent)).collect();
        assert_eq!(percents, vec![("five_hour", 23), ("seven_day", 100)]);
        assert!(work.usage.is_empty(), "an API key has no plan windows");
    }

    #[test]
    fn a_login_whose_usage_is_unread_has_no_windows() {
        assert!(usage_of(&account(OWN, Kind::Login), |_| None).is_empty());
    }
}
