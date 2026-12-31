//! Who may use what, and when the user is asked (docs/phase-42.md, E611, E612, E646). The server decides by the role of
//! the caller and the origin of what stands in its context, never by the agent's own mode.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::recipe::{Class, Field};

/// How many permits are kept, the oldest leaving first.
const MOST: usize = 2000;

/// What a caller is to the server; each has exactly one role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The agent of a thread.
    Thread,
    /// An agent the app did not start.
    Outside,
    /// The agent of an automation, which has the rights of a thread; [`beforehand`] is for the steps the server does
    /// itself.
    Automation,
    /// It sums up strangers' content and has no tool at all.
    Reader,
    /// An order without planner and reviewer.
    Order,
    /// The agent above all projects of the user.
    Central,
    /// Any agent of another server of the user's, which nothing here tells from the others there.
    Server,
    #[serde(other)]
    Unknown,
}

/// Whose content something holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks {
    /// The user's own from a connected service.
    pub private: bool,
    /// Text that strangers can write.
    pub foreign: bool,
}

impl Marks {
    /// What counts where nobody knows.
    pub const BOTH: Marks = Marks {
        private: true,
        foreign: true,
    };

    #[must_use]
    pub fn with(self, other: Marks) -> Marks {
        Marks {
            private: self.private || other.private,
            foreign: self.foreign || other.foreign,
        }
    }

    pub fn is_none(self) -> bool {
        self == Marks::default()
    }
}

/// How the user set an action of a connection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    /// As the table says.
    #[default]
    Usual,
    /// It only reads, though no recipe says so.
    Reads,
    /// Asked for every time.
    Asks,
    /// Off, as is what a newer version names otherwise.
    #[serde(other)]
    Off,
}

/// Whether the user is asked before a use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// It is refused, for a reason in English as the agent reads it.
    Refused(&'static str),
    Never,
    /// Unless the user allowed it before.
    Once(Scope),
    EveryTime,
}

/// How far a permit reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Every reading action of the connection whose text stays in the user's account.
    Connection,
    /// Also text that goes to this target.
    Target(String),
}

/// One use of an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub class: Class,
    pub reach: Field,
    /// Who gets what stands in the arguments: a host an argument names, else the service.
    pub target: String,
    pub setting: Setting,
    /// What stands in the caller's context.
    pub context: Marks,
}

pub fn ask(role: Role, used: &Use) -> Ask {
    match role {
        Role::Thread | Role::Outside | Role::Automation => {}
        Role::Order => return Ask::Refused("Only what the user chose beforehand is open here."),
        Role::Reader | Role::Server | Role::Unknown => return Ask::Refused("You may not use connectors."),
        Role::Central => return ask_central(used),
    }
    let class = if used.setting == Setting::Reads {
        Class::Read
    } else {
        used.class
    };
    match (used.setting, class, used.reach) {
        (Setting::Off, ..) => {
            Ask::Refused("This action is switched off; the user can switch it on in the settings under Connectors.")
        }
        (Setting::Asks, ..) | (_, Class::Write | Class::Delete, _) => Ask::EveryTime,
        (_, Class::Read, Field::Plain | Field::Own | Field::Statement) => Ask::Once(Scope::Connection),
        (_, Class::Read, Field::Text | Field::Others | Field::Address) if used.context.private => Ask::EveryTime,
        (_, Class::Read, Field::Text | Field::Others | Field::Address) => Ask::Once(Scope::Target(used.target.clone())),
    }
}

/// Whether the user may allow one automation for good what they are asked every time otherwise. Deleting, paying and
/// giving rights away stays theirs, as does an action they want to be asked for.
pub fn lasts_in_automation(used: &Use) -> bool {
    match (used.setting, used.class) {
        (Setting::Off | Setting::Asks, _) => false,
        (Setting::Reads, _) => true,
        (Setting::Usual, class) => class != Class::Delete,
    }
}

/// The same for the central agent, which has more before it than any other and so neither writes nor deletes. A search
/// that strangers may see is asked for with its whole text, unless the user said that text themself.
fn ask_central(used: &Use) -> Ask {
    let class = if used.setting == Setting::Reads {
        Class::Read
    } else {
        used.class
    };
    match (used.setting, class, used.reach) {
        (Setting::Off, ..) => {
            Ask::Refused("This action is switched off; the user can switch it on in the settings under Connectors.")
        }
        (_, Class::Delete, _) => Ask::Refused("You never delete, pay or give rights away; only the user does that."),
        (_, Class::Write, _) => Ask::Refused(
            "You only read from connected services; you cannot write, send or create anything there. Write a draft with `write_mail` or `write_entry`; the user reads it and sends it or not.",
        ),
        (Setting::Asks, ..) | (_, Class::Read, Field::Text | Field::Others | Field::Address) => Ask::EveryTime,
        (_, Class::Read, Field::Plain | Field::Own | Field::Statement) => Ask::Never,
    }
}

/// Whether the user is asked before another server has `used` done here (docs/phase-44.md). `lasts` says that the
/// action may be allowed for good at all; what is allowed holds for that action alone.
pub fn elsewhere(used: &Use, lasts: bool) -> Ask {
    let class = if used.setting == Setting::Reads {
        Class::Read
    } else {
        used.class
    };
    match (used.setting, class, used.reach) {
        (Setting::Off, ..) => Ask::Refused("The user switched this action off on that server."),
        (Setting::Usual | Setting::Reads, Class::Read, Field::Plain) if lasts => Ask::Once(Scope::Connection),
        _ => Ask::EveryTime,
    }
}

/// Whether the central agent may prepare `used` for the user, who alone carries it out.
pub fn as_draft(used: &Use) -> Result<(), &'static str> {
    match (used.setting, used.class) {
        (Setting::Off, _) => {
            Err("This action is switched off; the user can switch it on in the settings under Connectors.")
        }
        (Setting::Reads, _) | (_, Class::Read) => Err("This action only reads; use `use_connector`."),
        (_, Class::Delete) => Err("Nothing that deletes, pays or gives rights away becomes a draft."),
        (_, Class::Write) => Ok(()),
    }
}

/// Which part of an automation uses an action the user chose for it beforehand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Its agent reads.
    Source {
        /// Whether content of the user's from another connection stands in its context.
        carries: bool,
        /// Whether the agent rather than the user named the host to ask or wrote the statement to carry out.
        roams: bool,
    },
    /// A fixed step after it.
    Step,
}

/// Whether an automation may do `used` as `part` of what the user agreed to. Nobody is asked, so all else is refused.
pub fn beforehand(part: Part, used: &Use) -> Result<(), &'static str> {
    let class = if used.setting == Setting::Reads {
        Class::Read
    } else {
        used.class
    };
    match (part, class, used.reach) {
        _ if used.setting == Setting::Off => {
            Err("This action is switched off; the user can switch it on in the settings under Connectors.")
        }
        (_, Class::Delete, _) => Err("No automation deletes, pays or gives rights away."),
        (Part::Step, Class::Write, _) | (Part::Source { .. }, Class::Read, Field::Plain) => Ok(()),
        (Part::Step, Class::Read, _) => Err("This action only reads, so it is no step."),
        (Part::Source { .. }, Class::Write, _) => Err("Agents of automations only read."),
        (Part::Source { roams: true, .. }, Class::Read, Field::Statement) => {
            Err("The user has to fix the statement for the database, in the automation.")
        }
        (Part::Source { carries: false, .. }, Class::Read, Field::Own | Field::Statement) => Ok(()),
        (Part::Source { roams: true, .. }, Class::Read, _) => {
            Err("The user has to fix the address this action asks, in the automation.")
        }
        (Part::Source { .. }, Class::Read, Field::Own | Field::Statement) => {
            Err("Content of another service was read before, which could leave in this text.")
        }
        (Part::Source { carries, .. }, Class::Read, _) if carries || used.context.private => {
            Err("Content of the user's was read before, which could leave in this text.")
        }
        (Part::Source { .. }, Class::Read, _) => Ok(()),
    }
}

/// Whether a single order may do `used`, an action the user chose for it beforehand. It works on code others will see,
/// so nothing it writes itself may reach a service.
pub fn in_order(used: &Use) -> Result<(), &'static str> {
    let class = if used.setting == Setting::Reads {
        Class::Read
    } else {
        used.class
    };
    match (used.setting, class, used.reach) {
        (Setting::Off, ..) => {
            Err("This action is switched off; the user can switch it on in the settings under Connectors.")
        }
        (Setting::Asks, ..) => Err("The user is asked before each use of this action, which no order can wait for."),
        (_, Class::Write | Class::Delete, _) => {
            Err("Orders only read from connected services; they never change, send or delete anything there.")
        }
        (_, Class::Read, Field::Own | Field::Text | Field::Others | Field::Statement) => Err(
            "Orders may not send free text to a service, and one of these arguments is free text. Use only identifiers, numbers and fixed choices.",
        ),
        (_, Class::Read, Field::Address) => {
            Err("Orders may not choose the address a service asks, and one of these arguments names one.")
        }
        (_, Class::Read, Field::Plain) => Ok(()),
    }
}

/// What the user allowed for good, which holds only while nothing of it changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permit {
    pub role: Role,
    pub project: PathBuf,
    /// The server that carries it out; none for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub connection: String,
    /// The mark of the connection's account and address.
    pub account: String,
    pub scope: Scope,
    /// The marks of the actions it holds for.
    pub actions: Vec<String>,
    /// The one automation it holds for; none for every agent of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<Automated>,
}

/// An automation as it was when the user allowed it something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Automated {
    pub id: String,
    pub name: String,
    /// The mark of all it does, so a permit ends with any change.
    pub mark: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Permits(Vec<Permit>);

impl Permits {
    /// Whether a permit covers all of `wanted`.
    pub fn allow(&self, wanted: &Permit) -> bool {
        self.0.iter().any(|given| {
            let same = Permit {
                actions: wanted.actions.clone(),
                ..given.clone()
            };
            same == *wanted && wanted.actions.iter().all(|action| given.actions.contains(action))
        })
    }

    pub fn give(&mut self, permit: Permit) {
        if !self.allow(&permit) {
            self.0.push(permit);
            self.0.drain(..self.0.len().saturating_sub(MOST));
        }
    }

    /// Takes back what the automation `id` may do, but for what it was allowed as it is with `mark`.
    pub fn take_from_automation(&mut self, id: &str, mark: Option<&str>) {
        self.0.retain(|permit| {
            (permit.automation.as_ref()).is_none_or(|one| one.id != id || Some(one.mark.as_str()) == mark)
        });
    }

    /// Whether the automation `id` was allowed anything.
    pub fn has_automation(&self, id: &str) -> bool {
        (self.0.iter()).any(|permit| permit.automation.as_ref().is_some_and(|one| one.id == id))
    }

    pub fn take_back(&mut self, connection: &str, project: Option<&Path>) {
        let keeps = |permit: &Permit| {
            permit.connection != connection || project.is_some_and(|project| permit.project != project)
        };
        self.0.retain(keeps);
    }

    /// Takes back what `server` may do, with one connection or with all, by the marks of `actions` or altogether.
    pub fn take_from(&mut self, server: &str, connection: Option<&str>, actions: Option<&[String]>) {
        self.0.retain(|permit| {
            permit.server.as_deref() != Some(server)
                || connection.is_some_and(|connection| permit.connection != connection)
                || actions.is_some_and(|actions| !permit.actions.iter().any(|action| actions.contains(action)))
        });
    }

    pub fn of<'a>(&'a self, connection: &'a str) -> impl Iterator<Item = &'a Permit> {
        self.0.iter().filter(move |permit| permit.connection == connection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(class: Class, reach: Field) -> Use {
        Use {
            class,
            reach,
            target: "https://a.example".into(),
            setting: Setting::Usual,
            context: Marks::default(),
        }
    }

    #[test]
    fn a_thread_is_asked_as_the_table_says() {
        let thread = |used: &Use| ask(Role::Thread, used);
        for reach in [Field::Plain, Field::Own, Field::Statement] {
            assert_eq!(thread(&used(Class::Read, reach)), Ask::Once(Scope::Connection));
        }
        let mut search = used(Class::Read, Field::Others);
        assert_eq!(thread(&search), Ask::Once(Scope::Target("https://a.example".into())));
        search.context.foreign = true;
        assert!(matches!(thread(&search), Ask::Once(_)));
        search.context.private = true;
        assert_eq!(
            thread(&search),
            Ask::EveryTime,
            "the user's content could leave in a search"
        );
        for class in [Class::Write, Class::Delete] {
            assert_eq!(thread(&used(class, Field::Plain)), Ask::EveryTime);
        }
    }

    #[test]
    fn a_setting_narrows_and_only_reads_widens() {
        let set = |setting| Use {
            setting,
            ..used(Class::Write, Field::Own)
        };
        assert_eq!(ask(Role::Thread, &set(Setting::Reads)), Ask::Once(Scope::Connection));
        assert_eq!(ask(Role::Thread, &set(Setting::Asks)), Ask::EveryTime);
        assert!(matches!(ask(Role::Thread, &set(Setting::Off)), Ask::Refused(_)));
    }

    #[test]
    fn only_what_writes_and_is_not_switched_off_becomes_a_draft() {
        let of = |setting, class| {
            let used = used(class, Field::Others);
            as_draft(&Use { setting, ..used }).is_ok()
        };
        assert!(of(Setting::Usual, Class::Write) && of(Setting::Asks, Class::Write));
        assert!(!of(Setting::Off, Class::Write) && !of(Setting::Reads, Class::Write));
        assert!(!of(Setting::Usual, Class::Read) && !of(Setting::Asks, Class::Delete));
    }

    #[test]
    fn an_automation_does_what_was_chosen_and_carries_nothing_from_one_service_to_another() {
        let source = |carries| Part::Source { carries, roams: false };
        for reach in [Field::Plain, Field::Own, Field::Statement, Field::Others] {
            assert_eq!(beforehand(source(false), &used(Class::Read, reach)), Ok(()));
            let carried = beforehand(source(true), &used(Class::Read, reach));
            assert_eq!(carried.is_ok(), reach == Field::Plain, "{reach:?}");
        }
        let mut search = used(Class::Read, Field::Others);
        search.context.private = true;
        assert!(beforehand(source(false), &search).is_err());
        let roams = Part::Source {
            carries: false,
            roams: true,
        };
        for reach in [Field::Address, Field::Statement] {
            assert!(beforehand(roams, &used(Class::Read, reach)).is_err(), "{reach:?}");
        }
        assert!(beforehand(source(false), &used(Class::Write, Field::Plain)).is_err());
        assert_eq!(beforehand(Part::Step, &used(Class::Write, Field::Others)), Ok(()));
        for part in [Part::Step, source(false)] {
            assert!(beforehand(part, &used(Class::Delete, Field::Plain)).is_err());
            let off = Use {
                setting: Setting::Off,
                ..used(Class::Read, Field::Plain)
            };
            assert!(beforehand(part, &off).is_err());
        }
    }

    #[test]
    fn an_order_reads_without_a_word_of_its_own_and_nothing_else() {
        let set = |setting, class| Use {
            setting,
            ..used(class, Field::Plain)
        };
        assert_eq!(in_order(&used(Class::Read, Field::Plain)), Ok(()));
        assert_eq!(in_order(&set(Setting::Reads, Class::Write)), Ok(()));
        for (refused, why) in [
            (used(Class::Read, Field::Own), "free text"),
            (used(Class::Read, Field::Others), "free text"),
            (used(Class::Read, Field::Address), "address"),
            (used(Class::Write, Field::Plain), "only read"),
            (used(Class::Delete, Field::Plain), "only read"),
            (set(Setting::Off, Class::Read), "switched off"),
            (set(Setting::Asks, Class::Read), "asked"),
        ] {
            let told = in_order(&refused).unwrap_err();
            assert!(told.contains(why), "{refused:?}: {told}");
        }
        let still_text = Use {
            setting: Setting::Reads,
            ..used(Class::Write, Field::Others)
        };
        assert!(in_order(&still_text).is_err(), "a setting opens no text");
    }

    #[test]
    fn the_central_agent_reads_the_users_own_unasked_and_writes_nowhere() {
        let central = |used: &Use| ask(Role::Central, used);
        for reach in [Field::Plain, Field::Own, Field::Statement] {
            assert_eq!(central(&used(Class::Read, reach)), Ask::Never, "{reach:?}");
        }
        for reach in [Field::Others, Field::Address] {
            assert_eq!(central(&used(Class::Read, reach)), Ask::EveryTime, "{reach:?}");
        }
        let set = |setting, class| Use {
            setting,
            ..used(class, Field::Plain)
        };
        assert_eq!(central(&set(Setting::Asks, Class::Read)), Ask::EveryTime);
        assert_eq!(central(&set(Setting::Reads, Class::Write)), Ask::Never);
        for refused in [
            used(Class::Write, Field::Plain),
            used(Class::Delete, Field::Plain),
            set(Setting::Asks, Class::Write),
            set(Setting::Off, Class::Read),
        ] {
            assert!(matches!(central(&refused), Ask::Refused(_)), "{refused:?}");
        }
    }

    fn automated(id: &str, mark: &str) -> Automated {
        Automated {
            id: id.into(),
            name: id.to_uppercase(),
            mark: mark.into(),
        }
    }

    #[test]
    fn the_agent_of_an_automation_is_asked_like_a_thread() {
        for class in [Class::Read, Class::Write, Class::Delete] {
            for reach in [Field::Plain, Field::Own, Field::Text, Field::Address] {
                for private in [false, true] {
                    let mut one = used(class, reach);
                    one.context.private = private;
                    assert_eq!(ask(Role::Automation, &one), ask(Role::Thread, &one), "{one:?}");
                }
            }
        }
    }

    #[test]
    fn an_automation_may_do_for_good_what_neither_deletes_nor_is_to_be_asked_for() {
        let lasts = |class, setting| {
            lasts_in_automation(&Use {
                setting,
                ..used(class, Field::Plain)
            })
        };
        assert!(lasts(Class::Read, Setting::Usual) && lasts(Class::Write, Setting::Usual));
        assert!(!lasts(Class::Delete, Setting::Usual));
        for setting in [Setting::Asks, Setting::Off] {
            assert!(!lasts(Class::Read, setting) && !lasts(Class::Write, setting));
        }
    }

    #[test]
    fn a_permit_of_an_automation_ends_with_what_it_was_given_for() {
        let permit = |id: &str, mark: &str| Permit {
            role: Role::Automation,
            project: "/p".into(),
            server: None,
            connection: "c".into(),
            account: "me".into(),
            scope: Scope::Target("x".into()),
            actions: vec!["post".into()],
            automation: Some(automated(id, mark)),
        };
        let mut permits = Permits::default();
        permits.give(permit("a", "1"));
        permits.give(permit("b", "1"));
        assert!(permits.allow(&permit("a", "1")) && !permits.allow(&permit("a", "2")));
        permits.take_from_automation("a", Some("1"));
        assert!(permits.allow(&permit("a", "1")), "it is as it was");
        permits.take_from_automation("a", Some("2"));
        assert!(!permits.has_automation("a") && permits.allow(&permit("b", "1")));
        permits.take_from_automation("b", None);
        assert_eq!(permits, Permits::default());
    }

    #[test]
    fn every_other_role_and_one_unknown_get_nothing() {
        let unknown: Role = serde_json::from_str("\"brand_new\"").unwrap();
        for role in [Role::Order, Role::Reader, unknown] {
            assert!(
                matches!(ask(role, &used(Class::Read, Field::Plain)), Ask::Refused(_)),
                "{role:?}"
            );
        }
    }

    #[test]
    fn another_server_is_asked_for_all_but_reading_without_a_word() {
        let plain = used(Class::Read, Field::Plain);
        assert_eq!(elsewhere(&plain, true), Ask::Once(Scope::Connection));
        assert_eq!(elsewhere(&plain, false), Ask::EveryTime, "as for mail");
        for reach in [Field::Own, Field::Others, Field::Statement, Field::Address] {
            assert_eq!(elsewhere(&used(Class::Read, reach), true), Ask::EveryTime, "{reach:?}");
        }
        for class in [Class::Write, Class::Delete] {
            assert_eq!(elsewhere(&used(class, Field::Plain), true), Ask::EveryTime);
        }
        let set = |setting| Use {
            setting,
            ..plain.clone()
        };
        assert_eq!(elsewhere(&set(Setting::Asks), true), Ask::EveryTime);
        assert!(matches!(elsewhere(&set(Setting::Off), true), Ask::Refused(_)));
        assert!(
            matches!(ask(Role::Server, &plain), Ask::Refused(_)),
            "never as an agent of this server"
        );
    }

    #[test]
    fn what_a_server_may_do_is_taken_back_for_it_alone() {
        let permit = |server: Option<&str>, action: &str| Permit {
            role: if server.is_some() { Role::Server } else { Role::Thread },
            project: "/p".into(),
            server: server.map(str::to_owned),
            connection: "c".into(),
            account: "me".into(),
            scope: Scope::Connection,
            actions: vec![action.into()],
            automation: None,
        };
        let all = [
            permit(None, "a"),
            permit(Some("evo"), "a"),
            permit(Some("evo"), "b"),
            permit(Some("nas"), "a"),
        ];
        let mut permits = Permits::default();
        all.iter().cloned().for_each(|permit| permits.give(permit));
        permits.take_from("evo", Some("c"), Some(&["a".into()]));
        assert_eq!(
            all.each_ref().map(|permit| permits.allow(permit)),
            [true, false, true, true]
        );
        permits.take_from("evo", Some("other"), None);
        assert!(permits.allow(&all[2]));
        permits.take_from("evo", None, None);
        assert_eq!(
            all.each_ref().map(|permit| permits.allow(permit)),
            [true, false, false, true]
        );
    }

    #[test]
    fn a_permit_holds_for_what_it_names_and_nothing_that_changed() {
        let permit = |change: fn(&mut Permit)| {
            let mut permit = Permit {
                role: Role::Thread,
                project: "/p".into(),
                server: None,
                connection: "c".into(),
                account: "me".into(),
                scope: Scope::Connection,
                actions: vec!["a1".into()],
                automation: None,
            };
            change(&mut permit);
            permit
        };
        let mut permits = Permits::default();
        permits.give(permit(|permit| permit.actions.push("b1".into())));
        assert!(permits.allow(&permit(|_| {})));
        for change in [
            |permit: &mut Permit| permit.role = Role::Outside,
            |permit: &mut Permit| permit.project = "/q".into(),
            |permit: &mut Permit| permit.server = Some("evo".into()),
            |permit: &mut Permit| permit.account = "other".into(),
            |permit: &mut Permit| permit.scope = Scope::Target("x".into()),
            |permit: &mut Permit| permit.actions = vec!["a2".into()],
            |permit: &mut Permit| permit.automation = Some(automated("x", "m")),
        ] {
            assert!(!permits.allow(&permit(change)));
        }
        permits.take_back("c", Some(Path::new("/q")));
        assert!(permits.allow(&permit(|_| {})));
        permits.take_back("c", None);
        assert_eq!(permits, Permits::default());
    }
}
