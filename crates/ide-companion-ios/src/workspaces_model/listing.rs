//! The sections and rows of the first screen: what needs the user and what works, then a section per machine.

use ide_companion::{
    Activity, Attention, CAN_CREATE, CAN_REMOVE, CAN_TRUST, Detail, Device, Host, Kind, Snapshots, Source, Status,
    Workspace, activity, attention, working,
};
use splat_i18n::t;

use crate::remote_model::Answer;
use crate::words;

/// A machine's section.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Group {
    name: String,
    device: Device,
    host: Host,
    workspaces: Vec<Workspace>,
}

/// The first screen's sections in their order.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    /// What needs the user, then what works, each while there is any.
    leads: Vec<(&'static str, Vec<Attention>)>,
    groups: Vec<Group>,
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Row {
    Lead(Box<Attention>),
    Workspace(Box<Workspace>),
    /// Makes a workspace on the server with this target.
    Create(String),
}

/// What the context menu of a workspace offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    Trust,
    Remove,
}

/// Why nothing answers for a section, as far as the ways to its server know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Quiet {
    /// Its server does not answer, for this reason.
    pub(crate) silent: Option<&'static str>,
    /// Its server only lists what it has and takes nothing from the iPhone, for this reason.
    pub(crate) only_listed: Option<&'static str>,
}

/// What a server answered when it was to take a workspace off its list.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    Done,
    /// This still runs in it, so the user decides whether it ends.
    Busy(Vec<String>),
    Refused(String),
}

impl Listing {
    /// The sections of the machines of `shown`.
    pub(crate) fn of(shown: &Snapshots) -> Listing {
        let leads = [(t("Braucht dich"), attention(shown)), (t("Arbeitet"), working(shown))];
        let groups = (shown.groups().into_iter().zip(shown.devices()).zip(shown.hosts()))
            .map(|(((name, workspaces), device), host)| Group {
                name,
                device,
                host,
                workspaces,
            })
            .collect();
        Listing {
            leads: leads.into_iter().filter(|(_, items)| !items.is_empty()).collect(),
            groups,
        }
    }

    /// No machine is known, so the screen shows how to pair one.
    pub(crate) fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub(crate) fn sections(&self) -> usize {
        self.leads.len() + self.groups.len()
    }

    fn group(&self, section: usize) -> Option<&Group> {
        self.groups.get(section.checked_sub(self.leads.len())?)
    }

    pub(crate) fn title(&self, section: usize) -> Option<&str> {
        match self.leads.get(section) {
            Some((title, _)) => Some(title),
            None => self.group(section).map(|group| group.name.as_str()),
        }
    }

    pub(crate) fn rows(&self, section: usize) -> usize {
        match self.leads.get(section) {
            Some((_, items)) => items.len(),
            None => (self.group(section)).map_or(0, |group| {
                group.workspaces.len() + usize::from(group.host.can(CAN_CREATE))
            }),
        }
    }

    pub(crate) fn row(&self, section: usize, row: usize) -> Option<Row> {
        if let Some((_, items)) = self.leads.get(section) {
            return items.get(row).cloned().map(|item| Row::Lead(Box::new(item)));
        }
        let group = self.group(section)?;
        if let Some(workspace) = group.workspaces.get(row) {
            return Some(Row::Workspace(Box::new(workspace.clone())));
        }
        (row == group.workspaces.len() && group.host.can(CAN_CREATE))
            .then(|| group.host.target())
            .flatten()
            .map(Row::Create)
    }

    /// The kind of machine of `section`, the prefix of its ids and the id of its first workspace, by which the ways to
    /// it are asked whether it answers.
    pub(crate) fn machine(&self, section: usize) -> Option<(Device, Option<&str>, Option<&str>)> {
        let group = self.group(section)?;
        let first = group.workspaces.first().map(|workspace| workspace.id.as_str());
        Some((group.device, group.host.prefix.as_deref(), first))
    }

    /// Below a machine's section: that it does not answer, else that it takes nothing, else that it has no workspace.
    pub(crate) fn footer(&self, section: usize, quiet: Quiet) -> Option<&'static str> {
        let group = self.group(section)?;
        let said = match group.device {
            Device::Linux => quiet.silent.or(quiet.only_listed),
            Device::Mac => quiet.silent,
        };
        said.or_else(|| group.workspaces.is_empty().then(|| t("Noch kein Arbeitsbereich")))
    }

    /// What the context menu of row `row` offers: a workspace a server keeps itself is trusted and removed there.
    pub(crate) fn offers(&self, section: usize, row: usize) -> Vec<Offer> {
        let shown = (self.group(section)).and_then(|group| Some((group, group.workspaces.get(row)?)));
        let Some((group, workspace)) = shown.filter(|(_, workspace)| workspace.remote.is_none()) else {
            return Vec::new();
        };
        let trust = (!workspace.runs() && group.host.can(CAN_TRUST)).then_some(Offer::Trust);
        let remove = group.host.can(CAN_REMOVE).then_some(Offer::Remove);
        trust.into_iter().chain(remove).collect()
    }

    fn of_workspace(&self, id: &str) -> Option<(&Group, &Workspace)> {
        (self.groups.iter()).find_map(|group| Some((group, group.workspaces.iter().find(|w| w.id == id)?)))
    }

    /// Whether the server of workspace `id` trusts its folder when the iPhone asks, as the menu offers.
    pub(crate) fn can_trust(&self, id: &str) -> bool {
        self.of_workspace(id).is_some_and(|(group, workspace)| {
            !workspace.runs() && workspace.remote.is_none() && group.host.can(CAN_TRUST)
        })
    }

    /// Whether the server of workspace `id` says it can `what`, one of [`ide_companion::SERVER_CAN`].
    pub(crate) fn server_can(&self, id: &str, what: &str) -> bool {
        self.of_workspace(id).is_some_and(|(group, _)| group.host.can(what))
    }
}

impl Removal {
    pub(crate) fn of(done: Answer) -> Removal {
        match done {
            Ok(Some(Detail::Busy(running))) => Removal::Busy(running),
            Ok(_) => Removal::Done,
            Err(why) => Removal::Refused(why.into_reason()),
        }
    }
}

/// Where `workspace` lies, with its server's name before the path of one on another machine.
pub(crate) fn place(workspace: &Workspace) -> String {
    match &workspace.remote {
        Some(server) => format!("{server}: {}", workspace.path),
        None => workspace.path.clone(),
    }
}

/// How many of a workspace's agents are at work and how many wait for the user, as its row says it; `None` for none.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Busy {
    pub(crate) working: Option<String>,
    pub(crate) waiting: Option<String>,
}

impl Busy {
    pub(crate) fn of(source: &dyn Source, workspace: &str) -> Busy {
        let Activity { working, waiting } = activity(source, workspace);
        Busy {
            working: words::working(working),
            waiting: words::waiting(waiting),
        }
    }
}

/// The agent sessions of `shown` that wait for nothing, whose notifications go.
pub(crate) fn no_longer_waiting(shown: &Snapshots) -> Vec<String> {
    (shown.workspaces().iter())
        .flat_map(|workspace| shown.sessions(&workspace.id))
        .filter(|session| session.kind == Kind::Agent && session.status != Status::Waiting)
        .map(|session| session.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use ide_companion::deliver::Failure;
    use ide_companion::{Demo, SERVER_CAN};
    use splat_i18n::tf;

    use super::super::samples::{machine, session, shown, workspace};
    use super::*;

    fn listing(can: &[&str], device: Device, workspaces: Vec<Workspace>) -> Listing {
        let mut machine = machine("a", 1.0, workspaces, Vec::new());
        machine.snapshot.device = device;
        machine.snapshot.can = can.iter().map(|&can| can.to_owned()).collect();
        Listing::of(&shown(&[machine]))
    }

    #[test]
    fn what_needs_the_user_comes_first_and_each_machine_ends_with_the_way_to_a_new_workspace() {
        let list = Listing::of(&Demo.snapshots());
        assert_eq!(list.sections(), 5, "two leads and three machines");
        assert_eq!(list.title(0), Some(t("Braucht dich")));
        assert!(matches!(list.row(0, 0), Some(Row::Lead(item)) if item.status() == Status::Waiting));
        assert_eq!(list.title(2), Some("MacBook Pro"));
        assert_eq!(list.rows(2), 3);
        assert!(matches!(list.row(2, 1), Some(Row::Workspace(_))));
        assert!(matches!(list.row(2, 2), Some(Row::Create(target)) if ide_companion::is_server_target(&target)));
        assert_eq!(
            (list.row(2, 3), list.row(9, 0), list.title(9), list.rows(9)),
            (None, None, None, 0)
        );
    }

    #[test]
    fn a_list_without_machines_is_empty_and_one_without_workspaces_says_so() {
        assert!(Listing::of(&Snapshots::default()).is_empty());
        let list = listing(&[], Device::Linux, Vec::new());
        assert!(!list.is_empty());
        assert_eq!(
            (list.sections(), list.rows(0), list.row(0, 0)),
            (1, 0, None),
            "it cannot make one"
        );
        assert_eq!(list.footer(0, Quiet::default()), Some(t("Noch kein Arbeitsbereich")));
    }

    #[test]
    fn a_footer_says_that_a_server_is_silent_before_anything_else() {
        let quiet = Quiet {
            silent: Some("silent"),
            only_listed: Some("listed"),
        };
        let listed = Quiet { silent: None, ..quiet };
        let linux = listing(&[], Device::Linux, vec![workspace("a-1")]);
        assert_eq!(linux.footer(0, quiet), Some("silent"));
        assert_eq!(linux.footer(0, listed), Some("listed"));
        assert_eq!(linux.footer(0, Quiet::default()), None);
        assert_eq!(linux.machine(0), Some((Device::Linux, Some("a"), Some("a-1"))));
        let mac = listing(&[], Device::Mac, Vec::new());
        assert_eq!(mac.footer(0, quiet), Some("silent"));
        assert_eq!(mac.footer(0, listed), Some(t("Noch kein Arbeitsbereich")));
        assert_eq!(mac.footer(1, quiet), None);
    }

    #[test]
    fn a_menu_offers_what_the_server_says_it_can_for_a_workspace_of_its_own() {
        let untrusted = Workspace {
            trusted: false,
            runs_untrusted: false,
            ..workspace("a-1")
        };
        let remote = Workspace {
            remote: Some("box".into()),
            ..untrusted.clone()
        };
        let own = listing(
            &SERVER_CAN,
            Device::Mac,
            vec![untrusted.clone(), workspace("a-2"), remote],
        );
        assert_eq!(own.offers(0, 0), [Offer::Trust, Offer::Remove]);
        assert_eq!(own.offers(0, 1), [Offer::Remove], "it is trusted already");
        assert_eq!(own.offers(0, 2), [], "its own server keeps it");
        assert_eq!(own.offers(0, 3), [], "the row that makes one");
        assert!(own.can_trust("a-1") && !own.can_trust("a-2") && !own.can_trust("gone"));
        assert!(own.server_can("a-2", CAN_CREATE) && !own.server_can("gone", CAN_CREATE));
        let old = listing(&[], Device::Mac, vec![untrusted]);
        assert_eq!(old.offers(0, 0), [], "an older server says nothing of what it can");
        assert!(!old.can_trust("a-1"));
    }

    #[test]
    fn a_removal_asks_again_only_while_something_runs() {
        assert_eq!(Removal::of(Ok(None)), Removal::Done);
        let busy = Removal::of(Ok(Some(Detail::Busy(vec!["zsh".into()]))));
        assert_eq!(busy, Removal::Busy(vec!["zsh".into()]));
        assert_eq!(
            Removal::of(Err(Failure::Refused("no".into()))),
            Removal::Refused("no".into())
        );
    }

    #[test]
    fn a_row_counts_the_agents_at_work_and_those_that_wait() {
        let sessions = vec![
            session("a-1", "a-1-1", Status::Waiting),
            session("a-1", "a-1-2", Status::Waiting),
            session("a-1", "a-1-3", Status::Running),
        ];
        let shown = shown(&[machine("a", 1.0, vec![workspace("a-1"), workspace("a-2")], sessions)]);
        let busy = Busy::of(&shown, "a-1");
        assert_eq!(busy.working, Some(words::lowercase_first(t("Arbeitet"))));
        assert_eq!(busy.waiting, Some(tf("{} warten", &["2"])));
        let idle = Busy {
            working: None,
            waiting: None,
        };
        assert_eq!(Busy::of(&shown, "a-2"), idle);
        assert_eq!(no_longer_waiting(&shown), ["a-1-3"]);
    }

    #[test]
    fn a_workspace_on_another_machine_names_it_before_its_path() {
        let mut shown = workspace("a-1");
        shown.path = "/opt/app".into();
        assert_eq!(place(&shown), "/opt/app");
        shown.remote = Some("box".into());
        assert_eq!(place(&shown), "box: /opt/app");
    }
}
