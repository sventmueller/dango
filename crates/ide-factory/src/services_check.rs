//! Which orders may read connected services (docs/phase-42.md, E617): only a single agent's whose text is the user's own.
//! One from another server (docs/phase-44.md, E645) works in the same closed environment and names none.

use crate::choices::{Flow, NewOrder};
use crate::event::OrderOptions;
use crate::routing::RankEntry;
use crate::services::{NoServices, OrderServices};
use crate::station::Role;

fn check(services: &OrderServices, flow: Flow, (foreign, elsewhere): (bool, bool)) -> Result<(), NoServices> {
    if elsewhere {
        return if !services.uses.is_empty() || foreign {
            Err(NoServices::Elsewhere)
        } else if flow != Flow::Single {
            Err(NoServices::NotSingle)
        } else if !services.names_a_worker() {
            Err(NoServices::Incomplete)
        } else {
            Ok(())
        };
    }
    if foreign {
        Err(NoServices::ForeignText)
    } else if flow != Flow::Single {
        Err(NoServices::NotSingle)
    } else if !services.is_complete() {
        Err(NoServices::Incomplete)
    } else {
        Ok(())
    }
}

impl NewOrder {
    /// Why it cannot have the services it names; `None` for one that names none, unless it came from another server,
    /// which has no other way to work.
    pub fn no_services(&self) -> Option<NoServices> {
        let foreign = self.issue.is_some() || self.automation.is_some() || self.rule_proposal;
        let Some(services) = self.services.as_deref() else {
            return self.elsewhere.is_some().then_some(NoServices::Incomplete);
        };
        check(services, self.flow, (foreign, self.elsewhere.is_some())).err()
    }
}

impl OrderOptions {
    /// The services the order may read, judged by what its log keeps of where it came from; `None` for one that names
    /// none and did not come from another server.
    pub fn may_read(&self) -> Option<Result<&OrderServices, NoServices>> {
        let Some(services) = self.services.as_deref() else {
            return self.elsewhere.is_some().then_some(Err(NoServices::Incomplete));
        };
        let foreign = self.issue.is_some() || self.automation.is_some() || self.rule_proposal || self.part.is_some();
        let checked = check(services, self.flow, (foreign, self.elsewhere.is_some()));
        if checked.is_ok() && services.agreed.is_empty() {
            return Some(Err(NoServices::NotAgreed));
        }
        Some(checked.map(|()| services))
    }

    /// The one entry that builds an order with services.
    pub(crate) fn limited_entry(&self, role: Role) -> Option<RankEntry> {
        let services = self.services.as_deref().filter(|_| role == Role::Builder)?;
        Some(services.entry())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::issue_origin::IssueOrigin;
    use crate::services::ServiceUse;

    fn services() -> OrderServices {
        OrderServices {
            agent: "claude".into(),
            model: "m".into(),
            uses: vec![ServiceUse {
                connection: "c1".into(),
                action: "list".into(),
            }],
            agreed: "mark".into(),
        }
    }

    fn options() -> OrderOptions {
        OrderOptions {
            flow: Flow::Single,
            services: Some(Box::new(services())),
            ..OrderOptions::default()
        }
    }

    fn issue() -> Box<IssueOrigin> {
        Box::new(IssueOrigin::freeze("https://x/issues/1", 1, None, "b"))
    }

    #[test]
    fn only_a_single_order_with_the_users_own_text_and_word_reads_services() {
        type Edit = fn(&mut OrderOptions);
        assert_eq!(options().may_read(), Some(Ok(&services())));
        let cases: [(Edit, NoServices); 7] = [
            (|o| o.issue = Some(issue()), NoServices::ForeignText),
            (|o| o.automation = Some("a-1".into()), NoServices::ForeignText),
            (|o| o.rule_proposal = true, NoServices::ForeignText),
            (|o| o.flow = Flow::Planned, NoServices::NotSingle),
            (|o| o.flow = Flow::Direct, NoServices::NotSingle),
            (|o| o.services.as_mut().unwrap().agreed.clear(), NoServices::NotAgreed),
            (|o| o.services.as_mut().unwrap().uses.clear(), NoServices::Incomplete),
        ];
        for (edit, why) in cases {
            let mut options = options();
            edit(&mut options);
            assert_eq!(options.may_read(), Some(Err(why)));
        }
        assert_eq!(OrderOptions::default().may_read(), None);
    }

    #[test]
    fn an_order_from_another_server_works_in_the_closed_environment_and_never_with_a_service() {
        let elsewhere = || {
            let mut options = options();
            options.elsewhere = Some(Box::new(crate::choices::Elsewhere {
                server: "ab12".into(),
                name: "evo-1".into(),
                id: "w1".into(),
            }));
            options.services.as_mut().unwrap().uses.clear();
            options
        };
        let closed = elsewhere();
        assert!(matches!(closed.may_read(), Some(Ok(services)) if services.uses.is_empty()));
        assert!(closed.limited_entry(Role::Builder).is_some());
        type Edit = fn(&mut OrderOptions);
        let cases: [(Edit, NoServices); 5] = [
            (
                |o| o.services.as_mut().unwrap().uses = services().uses,
                NoServices::Elsewhere,
            ),
            (|o| o.services = None, NoServices::Incomplete),
            (|o| o.services.as_mut().unwrap().model.clear(), NoServices::Incomplete),
            (|o| o.services.as_mut().unwrap().agreed.clear(), NoServices::NotAgreed),
            (|o| o.flow = Flow::Planned, NoServices::NotSingle),
        ];
        for (edit, why) in cases {
            let mut options = elsewhere();
            edit(&mut options);
            assert_eq!(options.may_read(), Some(Err(why)));
        }
        let sheet = NewOrder {
            flow: Flow::Single,
            elsewhere: elsewhere().elsewhere,
            ..NewOrder::default()
        };
        assert_eq!(
            sheet.no_services(),
            Some(NoServices::Incomplete),
            "never with an agent of the user's"
        );
    }

    #[test]
    fn a_release_opens_no_services_for_an_issue() {
        let released = issue().released(crate::release::IssueRelease::new(
            Some("maya"),
            7,
            crate::release::ReleaseHow::Click,
            "",
            "b",
        ));
        let order = NewOrder {
            flow: Flow::Single,
            services: Some(Box::new(services())),
            issue: Some(Box::new(released)),
            ..NewOrder::default()
        };
        assert_eq!(order.no_services(), Some(NoServices::ForeignText));
    }
}
