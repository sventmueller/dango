//! The accounts a server on another machine keeps for the user, as their window words them (E575).

use ide_accounts::wire as accounts;
use splat_i18n::{t, tf};

/// What the server answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Accounts(accounts::AccountList),
    Added(accounts::Added),
}

/// What stands under the name of `account`, `active` being the one new sessions run with; `time` words seconds since
/// 1970.
pub fn account_detail(account: &accounts::ListedAccount, active: bool, time: &dyn Fn(u64) -> String) -> Option<String> {
    let waits = account
        .waits_until
        .map(|until| tf("Limit erreicht bis {}", &[&time(until)]));
    let active = active.then(|| t("Neue Sitzungen arbeiten damit").to_owned());
    let lines: Vec<String> = active.into_iter().chain(waits).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_says_whether_it_works_or_waits() {
        let time = |seconds| format!("t{seconds}");
        let mut account = accounts::ListedAccount::default();
        assert_eq!(account_detail(&account, false, &time), None);
        account.waits_until = Some(7);
        assert_eq!(
            account_detail(&account, true, &time).as_deref(),
            Some("Neue Sitzungen arbeiten damit\nLimit erreicht bis t7")
        );
    }
}
