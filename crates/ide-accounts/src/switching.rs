//! Switching to another subscription once the one in use reached its limit: which accounts wait for their limit to
//! start over, and which one takes over.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_core::settings::Settings;
use ide_session::accounts::{Account, Harness, Kind};

use crate::{AUTOMATIC, WAITING};

/// How long an account waits whose agent did not say when its limit starts over.
const UNKNOWN_WAIT: Duration = Duration::from_secs(60 * 60);

/// How much of its plan an account used up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Used {
    /// All of it: the plan refuses requests.
    Plan,
    /// The share orders may use, so sessions of the user still run with it.
    OrdersShare,
}

impl Used {
    /// Under which key of [`WAITING`] `account` waits.
    fn key(self, account: &Account) -> String {
        match self {
            Used::Plan => account.usage_key(),
            Used::OrdersShare => format!("orders:{}", account.usage_key()),
        }
    }

    /// Whether `account` waits by `waiting` for work that stops at this much.
    fn waits(self, account: &Account, waiting: &BTreeMap<String, u64>) -> bool {
        waiting.contains_key(&Used::Plan.key(account)) || waiting.contains_key(&self.key(account))
    }
}

/// What became of a limit an account reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    /// New sessions run with this account from now on.
    To(Account),
    /// The user does not want the app to switch.
    Off,
    /// Every other subscription waits for its limit too, or there is none.
    NoneFree,
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// The subscription of `all` that takes over from `spent`: the next one in the menu's order, from the top again after
/// the last, that waits for no limit by `waiting`. An API key never takes over, as it bills by token.
fn next<'a>(all: &'a [Account], spent: &str, used: Used, waiting: &BTreeMap<String, u64>) -> Option<&'a Account> {
    let at = all.iter().position(|account| account.id == spent)?;
    let (before, from) = all.split_at(at);
    (from.iter().skip(1).chain(before))
        .filter(|account| account.kind == Kind::Login)
        .find(|account| !used.waits(account, waiting))
}

/// Account `spent` of `harness` used up as much as `used` says, which starts over at `resets`: it waits until then, and
/// where the user wants it another subscription becomes the one new sessions run with. One that already took over from
/// it, as for another tab, stays.
pub fn limit_reached(
    settings: &mut Settings,
    (harness, spent): (Harness, &str),
    used: Used,
    resets: Option<SystemTime>,
    now: SystemTime,
) -> std::io::Result<Switched> {
    if !settings.get(&crate::ENABLED) || !settings.get(&AUTOMATIC) {
        return Ok(Switched::Off);
    }
    let all = crate::all(settings, harness);
    let Some(account) = all
        .iter()
        .find(|account| account.id == spent && account.kind == Kind::Login)
    else {
        return Ok(Switched::NoneFree);
    };
    let until = resets.filter(|at| *at > now).unwrap_or(now + UNKNOWN_WAIT);
    let mut waiting = settings.get(&WAITING);
    waiting.retain(|_, until| *until > seconds(now));
    waiting.insert(used.key(account), seconds(until));
    settings.set(&WAITING, &waiting)?;
    let active = crate::active(settings, harness);
    if active.id != spent && active.kind == Kind::Login && !used.waits(&active, &waiting) {
        return Ok(Switched::To(active));
    }
    match next(&all, spent, used, &waiting) {
        Some(account) => {
            crate::activate(settings, harness, &account.id)?;
            Ok(Switched::To(account.clone()))
        }
        None => Ok(Switched::NoneFree),
    }
}

/// [`limit_reached`] now: the name of the account that takes over, with what could not be kept in the log.
pub fn taken_over(
    settings: &mut Settings,
    spent: (Harness, &str),
    used: Used,
    resets: Option<SystemTime>,
) -> Option<String> {
    match limit_reached(settings, spent, used, resets, SystemTime::now()) {
        Ok(Switched::To(account)) => Some(account.name),
        Ok(Switched::Off | Switched::NoneFree) => None,
        Err(why) => {
            ide_core::diag::report("switching to another account at a limit", why);
            None
        }
    }
}

/// [`taken_over`] for a limit as it crosses a socket: the agent by its [`Harness::id`], whether only the share of orders is
/// used up, and when it starts over in seconds since 1970.
pub fn taken_over_from(
    settings: &mut Settings,
    (agent, spent): (&str, &str),
    orders_share: bool,
    resets: Option<u64>,
) -> Option<String> {
    let harness = Harness::ALL.into_iter().find(|harness| harness.id() == agent)?;
    let used = if orders_share { Used::OrdersShare } else { Used::Plan };
    let resets = resets.and_then(|at| UNIX_EPOCH.checked_add(Duration::from_secs(at)));
    taken_over(settings, (harness, spent), used, resets)
}

/// Until when `account` waits for its plan's limit to start over, in seconds since 1970; none where it does not.
pub fn waits_until(settings: &Settings, account: &Account, now: SystemTime) -> Option<u64> {
    let until = settings.get(&WAITING).get(&account.usage_key()).copied()?;
    (until > seconds(now)).then_some(until)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, kind: Kind) -> Account {
        Account {
            id: id.into(),
            name: id.into(),
            kind,
            harness: Harness::Claude,
        }
    }

    fn id(found: Option<&Account>) -> Option<&str> {
        found.map(|account| account.id.as_str())
    }

    #[test]
    fn the_next_free_subscription_takes_over_and_never_an_api_key() {
        let all = [
            account("own", Kind::Login),
            account("key", Kind::ApiKey),
            account("work", Kind::Login),
        ];
        let next = |spent, used, waiting: &[&str]| {
            let waiting = waiting.iter().map(|key| ((*key).to_owned(), 20)).collect();
            id(super::next(&all, spent, used, &waiting)).map(str::to_owned)
        };
        assert_eq!(next("own", Used::Plan, &[]).as_deref(), Some("work"));
        assert_eq!(next("work", Used::Plan, &[]).as_deref(), Some("own"), "from the top");
        assert_eq!(next("own", Used::Plan, &["work"]), None, "a key bills by token");
        assert_eq!(next("own", Used::Plan, &["orders:work"]).as_deref(), Some("work"));
        assert_eq!(next("own", Used::OrdersShare, &["orders:work"]), None);
        assert_eq!(next("own", Used::OrdersShare, &["work"]), None);
        assert_eq!(next("gone", Used::Plan, &[]), None);
    }

    #[test]
    fn a_limit_switches_only_where_the_user_ticked_it_and_two_tabs_switch_once() {
        let dir = ide_core::testing::Scratch::new("accounts-switching");
        let mut settings = Settings::load(dir.path().join("settings.json"));
        let secrets = ide_secrets::Memory::default();
        let add = |settings: &mut Settings, name: &str| {
            crate::add(settings, &secrets, Harness::Claude, name, Kind::Login, None).unwrap()
        };
        let (work, third) = (add(&mut settings, "Work"), add(&mut settings, "Third"));
        settings.set(&crate::ENABLED, &true).unwrap();
        let now = UNIX_EPOCH + Duration::from_secs(1_000);
        let resets = Some(now + Duration::from_secs(500));
        let own = ide_session::accounts::OWN;
        let reached = |settings: &mut Settings, id: &str, now| {
            limit_reached(settings, (Harness::Claude, id), Used::Plan, resets, now).unwrap()
        };
        assert_eq!(reached(&mut settings, own, now), Switched::Off);
        settings.set(&AUTOMATIC, &true).unwrap();
        assert_eq!(reached(&mut settings, own, now), Switched::To(work.clone()));
        assert_eq!(
            reached(&mut settings, own, now),
            Switched::To(work.clone()),
            "another tab"
        );
        assert_eq!(crate::active(&settings, Harness::Claude), work);
        assert_eq!(reached(&mut settings, &work.id, now), Switched::To(third.clone()));
        assert_eq!(reached(&mut settings, &third.id, now), Switched::NoneFree);
        assert_eq!(waits_until(&settings, &third, now), Some(1_500));
        let later = now + Duration::from_secs(600);
        assert_eq!(waits_until(&settings, &third, later), None);
        assert!(matches!(reached(&mut settings, &third.id, later), Switched::To(a) if a.is_own()));
    }
}
