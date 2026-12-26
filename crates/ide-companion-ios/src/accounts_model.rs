//! What the accounts screen lists (E238): a section per agent of each Mac that offers accounts, with a switch the user
//! made shown before the Mac's next snapshot confirms it.

use ide_companion::{AccountShown, Accounts, Action};
use splat_i18n::t;

/// The accounts of one agent on one Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    /// The Mac's name as the workspace list heads its section.
    pub(crate) mac: String,
    /// What a command about its accounts names.
    pub(crate) target: String,
    pub(crate) agent: String,
    pub(crate) name: String,
    pub(crate) accounts: Vec<AccountShown>,
}

/// A switch sent to a Mac that its snapshot does not show yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Switch {
    target: String,
    agent: String,
    account: String,
}

/// The screen's sections, as the Macs list them with the switches still on their way laid over.
#[derive(Debug, Default)]
pub(crate) struct Model {
    listed: Vec<Section>,
    pending: Vec<Switch>,
    sections: Vec<Section>,
    macs: usize,
    /// The Macs that did not get the question for their usage.
    unasked: Vec<String>,
}

impl Model {
    /// The sections of the accounts `offered`, each with the name of its Mac.
    pub(crate) fn new(offered: &[(String, Accounts)]) -> Model {
        let mut model = Model::default();
        model.update(offered);
        model
    }

    /// Takes the Macs' newest listing; a switch it shows, or whose account is gone, is no longer pending.
    pub(crate) fn update(&mut self, offered: &[(String, Accounts)]) {
        self.macs = offered.len();
        self.listed = (offered.iter())
            .flat_map(|(mac, accounts)| {
                accounts.agents.iter().map(|agent| Section {
                    mac: mac.clone(),
                    target: accounts.target.clone(),
                    agent: agent.agent.clone(),
                    name: agent.name.clone(),
                    accounts: agent.accounts.clone(),
                })
            })
            .collect();
        let listed = &self.listed;
        self.pending.retain(|switch| {
            let section = listed
                .iter()
                .find(|s| s.target == switch.target && s.agent == switch.agent);
            let account = section.and_then(|s| s.accounts.iter().find(|a| a.id == switch.account));
            account.is_some_and(|account| !account.active)
        });
        self.lay_over();
    }

    pub(crate) fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The agent's name, followed by its Mac's where more than one offers accounts.
    pub(crate) fn header(&self, section: usize) -> Option<String> {
        let section = self.sections.get(section)?;
        Some(if self.macs > 1 {
            format!("{} · {}", section.name, section.mac)
        } else {
            section.name.clone()
        })
    }

    /// Has row `row` of section `section` become its agent's active account at once, and gives the command that
    /// switches it on the Mac; none for the account that is active already.
    pub(crate) fn choose(&mut self, section: usize, row: usize) -> Option<Action> {
        let section = self.sections.get(section)?;
        let account = section.accounts.get(row).filter(|account| !account.active)?;
        let switch = Switch {
            target: section.target.clone(),
            agent: section.agent.clone(),
            account: account.id.clone(),
        };
        self.pending
            .retain(|s| !(s.target == switch.target && s.agent == switch.agent));
        self.pending.push(switch.clone());
        self.lay_over();
        Some(Action::UseAccount {
            target: switch.target,
            agent: switch.agent,
            account: switch.account,
        })
    }

    /// Takes back the switch `action` made, which the Mac did not get.
    pub(crate) fn failed(&mut self, action: &Action) {
        let Action::UseAccount { target, agent, account } = action else {
            return;
        };
        self.pending
            .retain(|s| !(&s.target == target && &s.agent == agent && &s.account == account));
        self.lay_over();
    }

    /// The Macs whose usage the screen asks for as it appears.
    pub(crate) fn targets(&self) -> Vec<String> {
        let mut targets: Vec<String> = self.listed.iter().map(|s| s.target.clone()).collect();
        targets.dedup();
        targets
    }

    /// Asking the Mac `target` for its usage did not go out.
    pub(crate) fn not_asked(&mut self, target: String) {
        if !self.unasked.contains(&target) {
            self.unasked.push(target);
        }
    }

    /// What the row of `account` in `section` says below its name: how much of each window of its plan is used, with
    /// the shares as `percent` writes them, or why there is none.
    pub(crate) fn usage(&self, section: &Section, account: &AccountShown, percent: impl Fn(u8) -> String) -> String {
        if account.key {
            return t("API-Schlüssel, Abrechnung nach Tokens").to_owned();
        }
        if !account.usage.is_empty() {
            return (account.usage.iter())
                .map(|usage| format!("{} {}", window_name(&usage.window), percent(usage.percent)))
                .collect::<Vec<_>>()
                .join(" · ");
        }
        if self.unasked.contains(&section.target) {
            t("Verbrauch nicht gelesen").to_owned()
        } else {
            t("Verbrauch wird gelesen …").to_owned()
        }
    }

    fn lay_over(&mut self) {
        self.sections = self.listed.clone();
        for switch in &self.pending {
            let found = (self.sections.iter_mut()).find(|s| s.target == switch.target && s.agent == switch.agent);
            if let Some(section) = found {
                for account in &mut section.accounts {
                    account.active = account.id == switch.account;
                }
            }
        }
    }
}

/// A plan's window as the Mac's account menu names it.
fn window_name(window: &str) -> String {
    match window {
        "five_hour" => t("5-Stundenlimit").to_owned(),
        "seven_day" => t("Wochenlimit").to_owned(),
        other => other.replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{AgentAccounts, UsageShown};

    use super::*;

    fn account(id: &str, active: bool) -> AccountShown {
        AccountShown {
            id: id.into(),
            name: id.into(),
            active,
            key: false,
            usage: vec![UsageShown {
                window: "five_hour".into(),
                percent: 12,
            }],
        }
    }

    fn offered(mac: &str, active: &str) -> (String, Accounts) {
        let accounts = Accounts {
            target: format!("{mac}-accounts"),
            agents: vec![AgentAccounts {
                agent: "claude".into(),
                name: "Claude".into(),
                accounts: vec![account("own", active == "own"), account("work", active == "work")],
            }],
        };
        (mac.into(), accounts)
    }

    fn active(model: &Model, section: usize) -> Vec<&str> {
        (model.sections()[section].accounts.iter())
            .filter(|a| a.active)
            .map(|a| a.id.as_str())
            .collect()
    }

    #[test]
    fn a_switch_shows_at_once_and_stays_until_the_mac_confirms_it() {
        let mut model = Model::new(&[offered("m", "own")]);
        assert_eq!(model.header(0).as_deref(), Some("Claude"));
        assert!(model.choose(0, 0).is_none(), "the active account");
        let action = model.choose(0, 1).unwrap();
        assert_eq!(action.target(), "m-accounts");
        assert_eq!(active(&model, 0), ["work"]);
        model.update(&[offered("m", "own")]);
        assert_eq!(active(&model, 0), ["work"], "a snapshot from before the switch");
        model.update(&[offered("m", "work")]);
        model.update(&[offered("m", "own")]);
        assert_eq!(active(&model, 0), ["own"], "switched back on the Mac since");
    }

    #[test]
    fn a_switch_the_mac_did_not_get_is_taken_back() {
        let mut model = Model::new(&[offered("m", "own")]);
        let action = model.choose(0, 1).unwrap();
        model.failed(&action);
        assert_eq!(active(&model, 0), ["own"]);
    }

    #[test]
    fn several_macs_name_their_sections_and_are_each_asked_once() {
        let model = Model::new(&[offered("a", "own"), offered("b", "work")]);
        assert_eq!(model.header(1).as_deref(), Some("Claude · b"));
        assert_eq!(model.targets(), ["a-accounts", "b-accounts"]);
        assert_eq!(model.header(2), None);
    }

    #[test]
    fn a_row_says_how_much_is_used_or_why_that_is_not_known() {
        let mut offers = offered("m", "own");
        let accounts = &mut offers.1.agents[0].accounts;
        accounts[0].usage.push(UsageShown {
            window: "seven_day_opus".into(),
            percent: 3,
        });
        accounts[1].usage.clear();
        let mut model = Model::new(&[offers]);
        let says = |model: &Model, row: usize| {
            let section = &model.sections()[0];
            model.usage(section, &section.accounts[row], |percent| format!("{percent} %"))
        };
        let shown = format!("{} 12 % · seven day opus 3 %", t("5-Stundenlimit"));
        assert_eq!(says(&model, 0), shown, "a window of a newer Mac goes by its own name");
        assert_eq!(says(&model, 1), t("Verbrauch wird gelesen …"));
        model.not_asked("m-accounts".into());
        model.not_asked("m-accounts".into());
        assert_eq!(says(&model, 1), t("Verbrauch nicht gelesen"));
        assert_eq!(says(&model, 0), shown, "what is known stays");
        let key = AccountShown {
            key: true,
            ..account("api", false)
        };
        let section = &model.sections()[0];
        assert_eq!(
            model.usage(section, &key, |_| String::new()),
            t("API-Schlüssel, Abrechnung nach Tokens")
        );
    }
}
