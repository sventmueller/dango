//! The commands that switch the agents' accounts and read their usage (E238).

use std::rc::Rc;

use ide_session::accounts::Kind;
use splat_i18n::t;

use crate::answer::Answer;
use crate::host::accounts_host;
use crate::publishing::changed;
use crate::state::State;

/// Makes account `account` of agent `agent` the one its new sessions run with, refused for one the app no longer has.
pub(super) fn use_account(cx: &Rc<State>, agent: &str, account: &str, answer: Answer) {
    let known = (accounts_host().accounts().into_iter())
        .find(|kept| kept.harness.id() == agent)
        .filter(|kept| kept.all.iter().any(|a| a.id == account));
    let Some(kept) = known else {
        return answer.refuse(t("Das Konto gibt es auf dem Mac nicht mehr."));
    };
    accounts_host().use_account(kept.harness, account);
    changed(cx);
    answer.done(Ok(()));
}

/// Reads the usage of every login whose report is old; each answer renews the snapshot through the app.
pub(super) fn read_usage(answer: Answer) {
    for kept in accounts_host().accounts() {
        for account in kept.all.iter().filter(|a| a.kind == Kind::Login) {
            accounts_host().read_usage(account);
        }
    }
    answer.done(Ok(()));
}
