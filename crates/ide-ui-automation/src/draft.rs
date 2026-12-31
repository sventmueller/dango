//! An automation as its tab edits it: what every kind of work and schedule keeps while the user switches between them,
//! what is missing before the server takes it, and one that begins with a template.

use ide_automations::templates::{Filled, Template, Unfilled};
use ide_automations::wire::PromptAgent;
pub use ide_automations::words::Every;
use ide_automations::{
    Automation, Connected, Distant, LONGEST_RUN, LOOKS_APART, MOST_ISSUES, Moment, Schedule, Source, Step, Weekday,
    Work,
};
use ide_core::explain::Explained;
use splat_i18n::{t, tf};

/// The kinds of work the tab offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Any thread's work, with the connected services it may use without a question.
    Prompt,
    /// A prompt to a model of the server that only reads; kept for those that have it and no longer offered.
    Connected,
    Script,
    Order,
    Issues,
    /// An order at another server this one is connected with.
    Distant,
}

impl Kind {
    /// The kinds a server offers, those that make orders only where it has a Software Factory.
    pub fn offered(orders: bool) -> &'static [Kind] {
        if orders {
            &[Kind::Prompt, Kind::Script, Kind::Order, Kind::Issues, Kind::Distant]
        } else {
            &[Kind::Prompt, Kind::Script, Kind::Distant]
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Kind::Prompt => t("Prompt an einen Agenten"),
            Kind::Connected => t("Prompt an ein Modell, das nur liest"),
            Kind::Script => t("Skript"),
            Kind::Order => t("Auftrag der Software Factory"),
            Kind::Issues => t("Freigegebene Issues umsetzen"),
            Kind::Distant => t("Auftrag auf einem anderen Server"),
        }
    }

    /// What the tab says under the text of this work.
    pub fn note(self) -> &'static str {
        match self {
            Kind::Prompt => t(
                "Geht in einem neuen Tab des Arbeitsbereichs an den Agenten. Er arbeitet wie in jedem Thread: mit seiner Anmeldung auf dem Server, dessen Programmen und Daten und den Konnektoren des Projekts. Hat er etwas zu melden, steht es im Panel unter „Wartet auf dich“.",
            ),
            Kind::Connected => t(
                "Ein Modell des Servers liest den Arbeitsbereich und deine Quellen und ändert nichts. Hinaus geht nur, was du unten als Schritt einrichtest.",
            ),
            Kind::Script => t(
                "Läuft im Ordner des Arbeitsbereichs mit der Umgebung der Login-Shell. Ohne eine erste Zeile wie #!/usr/bin/env python3 führt es sh aus.",
            ),
            Kind::Order => t(
                "Das Ziel des Auftrags. Er arbeitet in einem eigenen Worktree und wartet am Ende auf deine Abnahme. Solange er offen ist, entsteht kein weiterer.",
            ),
            Kind::Issues => t(
                "Nimmt Issues, die ein Maintainer zur Umsetzung freigegeben hat, die älteste Freigabe zuerst. Jedes wird ein Einzelauftrag, der am Ende auf deine Abnahme wartet.",
            ),
            Kind::Distant => t(
                "Das Ziel des Auftrags. Der andere Server führt ihn in abgeschotteter Umgebung und ohne verbundene Dienste aus und fragt dich dort, ausser du hast ihm Aufträge von Automationen erlaubt. Hier steht nur, wie weit er ist.",
            ),
        }
    }

    /// Whether the user chooses connected services for it.
    pub fn has_services(self) -> bool {
        matches!(self, Kind::Prompt | Kind::Connected)
    }

    /// Whether the user writes a text for it.
    pub fn has_text(self) -> bool {
        self != Kind::Issues
    }
}

/// An automation as its tab shows it, with what every kind of work and schedule keeps while the user switches
/// between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub on: bool,
    pub name: String,
    pub workspace: String,
    pub kind: Kind,
    pub agent: String,
    pub mode: Option<String>,
    pub again_at_limit: bool,
    pub text: String,
    /// What an order's result must meet, one per line.
    pub criteria: String,
    /// An order goes the full way with planner and reviewer.
    pub full: bool,
    /// The most issues one run takes.
    pub issues: u32,
    /// Where an order at another server goes, its text left empty; none until the user picks a project.
    pub target: Option<Distant>,
    /// The agent that works with connected services; the app's own without it.
    pub limited: Option<String>,
    /// The server's model that works with connected services; empty until the user picks one.
    pub model: String,
    pub sources: Vec<Source>,
    pub steps: Vec<Step>,
    pub templated: Option<Templated>,
    pub every: Every,
    /// The minutes between two runs, as typed.
    pub minutes: String,
    pub at: Moment,
    pub days: Vec<Weekday>,
    pub day: u8,
    /// The single time, in seconds since 1970.
    pub time: u64,
    /// The minutes a run may take, as typed; empty for the most.
    pub most: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Target,
    Model,
    Text,
    Uses,
    Every,
    Minutes,
    Days,
    Time,
    Duration,
}

fn said(field: Field, why: &str) -> (Field, Explained) {
    (field, Explained(why.to_owned()))
}

/// The template an automation began with, until it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Templated {
    pub template: &'static Template,
    /// The template's place each of the draft's sources stands in; none for one the user added beside them.
    placed: Vec<Option<usize>>,
}

impl Templated {
    /// The places without a source yet.
    pub fn open(&self) -> Vec<usize> {
        let places = 0..self.template.places.len();
        places.filter(|place| !self.placed.contains(&Some(*place))).collect()
    }
}

impl Draft {
    /// A new automation under `id` in `workspace`, whose prompts go to `agent`; `time` is offered for a single run.
    pub fn new(id: String, workspace: String, agent: String, time: u64) -> Draft {
        Draft {
            id,
            on: true,
            name: String::new(),
            workspace,
            kind: Kind::Prompt,
            agent,
            mode: None,
            again_at_limit: false,
            text: String::new(),
            criteria: String::new(),
            full: false,
            issues: 1,
            target: None,
            limited: None,
            model: String::new(),
            sources: Vec::new(),
            steps: Vec::new(),
            templated: None,
            every: Every::Day,
            minutes: "60".to_owned(),
            at: Moment::of(8, 0),
            days: Weekday::ALL.to_vec(),
            day: 1,
            time,
            most: String::new(),
        }
    }

    /// `automation` to edit, `agent` being the one of a script turned into a prompt and `time` the one offered for a
    /// single run; none for one of a newer version.
    pub fn of(automation: &Automation, agent: String, time: u64) -> Option<Draft> {
        let mut draft = Draft {
            on: automation.on,
            name: automation.name.clone(),
            text: automation.work.text().to_owned(),
            most: automation
                .most_minutes
                .map(|minutes| minutes.to_string())
                .unwrap_or_default(),
            ..Draft::new(automation.id.clone(), automation.workspace.clone(), agent, time)
        };
        match &automation.work {
            Work::Script { again_at_limit, .. } => {
                draft.kind = Kind::Script;
                draft.again_at_limit = *again_at_limit;
            }
            Work::Order { criteria, full, .. } => {
                draft.kind = Kind::Order;
                draft.criteria.clone_from(criteria);
                draft.full = *full;
            }
            Work::Issues { most } => {
                draft.kind = Kind::Issues;
                draft.issues = (*most).clamp(1, MOST_ISSUES);
            }
            Work::Prompt { agent, mode, .. } => {
                draft.agent.clone_from(agent);
                draft.mode.clone_from(mode);
            }
            Work::Session(session) => {
                draft.agent = session.agent.clone().unwrap_or_default();
                draft.mode.clone_from(&session.mode);
                draft.sources.clone_from(&session.sources);
                draft.steps.clone_from(&session.steps);
            }
            Work::Connected(connected) => {
                draft.kind = Kind::Connected;
                draft.limited.clone_from(&connected.agent);
                draft.model.clone_from(&connected.model);
                draft.sources.clone_from(&connected.sources);
                draft.steps.clone_from(&connected.steps);
            }
            Work::Distant(distant) => {
                draft.kind = Kind::Distant;
                draft.target = Some(Distant {
                    text: String::new(),
                    ..distant.clone()
                });
            }
            // The central workspace has views of its own for these.
            Work::Reminder { .. } | Work::Brief(_) | Work::Unknown => return None,
        }
        draft.follow(&automation.schedule).then_some(draft)
    }

    /// A new automation from `template` in `workspace` for `agent`, whose places and steps are left to the user.
    pub fn from_template(
        template: &'static Template,
        (id, workspace): (String, String),
        agent: String,
        time: u64,
    ) -> Option<Draft> {
        let any = |place: usize| {
            let source = Source {
                connection: "-".into(),
                action: "-".into(),
                arguments: serde_json::Map::new(),
                news: false,
            };
            (place, source)
        };
        // The template makes nothing without sources, so it gets some that are taken out again.
        let made = template.fill(Filled {
            id,
            workspace,
            agent,
            mode: None,
            sources: (0..template.places.len()).map(any).collect(),
            steps: Vec::new(),
        });
        let made = made.ok()?;
        Some(Draft {
            sources: Vec::new(),
            templated: Some(Templated {
                template,
                placed: Vec::new(),
            }),
            ..Draft::of(&made, String::new(), time)?
        })
    }

    /// Takes in when it is due; false for a schedule of a newer version.
    fn follow(&mut self, schedule: &Schedule) -> bool {
        match schedule {
            Schedule::Minutes { count } => {
                self.every = Every::Minutes;
                self.minutes = count.to_string();
            }
            Schedule::Day { at, days } => {
                self.every = Every::Day;
                self.at = *at;
                if !days.is_empty() {
                    self.days.clone_from(days);
                }
            }
            Schedule::Month { day, at } => {
                self.every = Every::Month;
                self.day = *day;
                self.at = *at;
            }
            Schedule::Once { time } => {
                self.every = Every::Once;
                self.time = *time;
            }
            Schedule::Unknown => return false,
        }
        true
    }

    /// Whether it runs only where one of its sources has something new.
    pub fn watches(&self) -> bool {
        self.kind.has_services() && self.sources.iter().any(|source| source.news)
    }

    /// Puts `source` in place of the one at `at`, or adds it, for the template's `place` where the user filled one.
    pub fn put_source(&mut self, at: Option<usize>, place: Option<usize>, source: Source) {
        let watched = self.watches();
        match at.and_then(|at| self.sources.get_mut(at)) {
            Some(old) => *old = source,
            None => {
                self.sources.push(source);
                if let Some(templated) = &mut self.templated {
                    templated.placed.push(place);
                }
            }
        }
        self.schedule_as_template(watched);
    }

    pub fn remove_source(&mut self, at: usize) {
        if at >= self.sources.len() {
            return;
        }
        let watched = self.watches();
        self.sources.remove(at);
        if let Some(templated) = &mut self.templated {
            templated.placed.remove(at);
        }
        self.schedule_as_template(watched);
    }

    /// Has a template look for news often, and run at its time of day again once nothing is left to look for.
    fn schedule_as_template(&mut self, watched: bool) {
        let watches = self.watches();
        if let Some(templated) = self.templated.as_ref().filter(|_| watched != watches) {
            let schedule = templated.template.schedule(watches);
            self.follow(&schedule);
        }
    }

    /// The automation the tab's values make, or what is missing.
    pub fn automation(&self) -> Result<Automation, Explained> {
        self.checked().map_err(|(_, message)| message)
    }

    pub(crate) fn checked(&self) -> Result<Automation, (Field, Explained)> {
        if self.name.trim().is_empty() {
            return Err(said(Field::Name, t("Die Automation braucht einen Namen.")));
        }
        if self.kind == Kind::Distant && self.target.is_none() {
            return Err(said(Field::Target, t("Wähle das Projekt auf dem anderen Server.")));
        }
        if self.kind.has_text() && self.text.trim().is_empty() {
            return Err(said(Field::Text, t("Es fehlt noch, was laufen soll.")));
        }
        if self.kind.has_services() {
            self.check_services()?;
        }
        let schedule = match self.every {
            Every::Minutes => Schedule::Minutes {
                count: (self.minutes.trim().parse())
                    .map_err(|_| said(Field::Minutes, t("Der Abstand ist eine ganze Zahl von Minuten.")))?,
            },
            Every::Day if self.days.is_empty() => {
                return Err(said(Field::Days, t("Wähle mindestens einen Wochentag.")));
            }
            Every::Day => Schedule::Day {
                at: self.at,
                days: if self.days.len() == Weekday::ALL.len() {
                    Vec::new()
                } else {
                    self.days.clone()
                },
            },
            Every::Month => Schedule::Month {
                day: self.day,
                at: self.at,
            },
            Every::Once => Schedule::Once { time: self.time },
        };
        if self.watches() {
            match schedule {
                Schedule::Minutes { count } if count < LOOKS_APART => {
                    let why = tf(
                        "Nach Neuem sieht der Server höchstens alle {} Minuten.",
                        &[&LOOKS_APART.to_string()],
                    );
                    return Err((Field::Minutes, Explained(why)));
                }
                Schedule::Once { .. } => {
                    let why = t("Der erste Blick merkt sich nur, was schon da ist. Wähle deshalb eine Wiederholung.");
                    return Err(said(Field::Every, why));
                }
                _ => {}
            }
        }
        if !schedule.is_valid() {
            return Err(if self.every == Every::Minutes {
                said(Field::Minutes, t("Gib einen Abstand von 1 bis 44640 Minuten ein."))
            } else {
                said(Field::Time, t("Diesen Zeitplan gibt es nicht."))
            });
        }
        let most_minutes = self.longest()?;
        let text = self.text.clone();
        let work = match self.kind {
            Kind::Prompt if self.uses_services() => Work::Session(self.services()),
            Kind::Prompt => Work::Prompt {
                agent: self.agent.clone(),
                text,
                mode: self.mode.clone().filter(|_| self.has_modes()),
            },
            Kind::Connected => Work::Connected(self.services()),
            Kind::Script => Work::Script {
                text,
                again_at_limit: self.again_at_limit,
            },
            Kind::Order => Work::Order {
                text,
                criteria: self.criteria.trim().to_owned(),
                full: self.full,
            },
            Kind::Issues => Work::Issues { most: self.issues },
            Kind::Distant => Work::Distant(Distant {
                text,
                ..self.target.clone().unwrap_or_default()
            }),
        };
        Ok(Automation {
            id: self.id.clone(),
            name: self.name.trim().to_owned(),
            workspace: self.workspace.clone(),
            work,
            schedule,
            on: self.on,
            most_minutes,
        })
    }

    /// How long a run may take in minutes, where the user limits it.
    fn longest(&self) -> Result<Option<u32>, (Field, Explained)> {
        Ok(match self.most.trim() {
            _ if matches!(self.kind, Kind::Order | Kind::Issues | Kind::Distant) => None,
            "" => None,
            typed => Some(
                (typed.parse().ok())
                    .filter(|minutes| (1..=LONGEST_RUN).contains(minutes))
                    .ok_or_else(|| {
                        said(
                            Field::Duration,
                            t("Ein Lauf darf zwischen 1 Minute und 12 Stunden dauern."),
                        )
                    })?,
            ),
        })
    }

    fn uses_services(&self) -> bool {
        !self.sources.is_empty() || !self.steps.is_empty()
    }

    fn services(&self) -> Connected {
        let is_session = self.kind == Kind::Prompt;
        Connected {
            text: self.text.clone(),
            agent: if is_session {
                Some(self.agent.clone())
            } else {
                self.limited.clone()
            },
            mode: self.mode.clone().filter(|_| self.has_modes()),
            model: if is_session { String::new() } else { self.model.clone() },
            sources: self.sources.clone(),
            steps: self.steps.clone(),
        }
    }

    fn check_services(&self) -> Result<(), (Field, Explained)> {
        let is_session = self.kind == Kind::Prompt;
        if !is_session && self.model.trim().is_empty() {
            return Err(said(Field::Model, t("Wähle ein Modell.")));
        }
        if let Some(templated) = &self.templated {
            let places = templated.template.places.iter().enumerate();
            let open = templated.open();
            let mut missing = places.filter(|(place, one)| one.needed && open.contains(place));
            let why = match missing.next() {
                Some((_, place)) => Some(Unfilled::Missing(place)),
                None => self.sources.is_empty().then_some(Unfilled::Empty),
            };
            if let Some(why) = why {
                return Err((Field::Uses, Explained(why.to_string())));
            }
        }
        if !self.uses_services() {
            if is_session {
                return Ok(());
            }
            return Err(said(
                Field::Uses,
                t("Füge mindestens eine Quelle oder einen Schritt hinzu."),
            ));
        }
        let services = self.services();
        let fits = if is_session {
            services.is_session()
        } else {
            services.is_valid()
        };
        if fits {
            Ok(())
        } else {
            Err(said(Field::Uses, t("Eine Quelle oder ein Schritt ist unvollständig.")))
        }
    }

    /// Whether the tab knows the modes of the chosen agent before it runs.
    pub fn has_modes(&self) -> bool {
        self.kind == Kind::Prompt && self.agent == CLAUDE
    }
}

/// The one agent whose modes are known before it runs.
const CLAUDE: &str = "claude";

/// The entry that leaves the mode to what was picked last, with the name of the one that is now.
pub fn last_mode(agents: &[PromptAgent]) -> String {
    let last = agents.iter().find(|agent| agent.id == CLAUDE);
    let last = last.and_then(|agent| agent.mode.as_ref());
    let name = last.and_then(|last| modes().into_iter().find(|(id, _)| id == last));
    let title = t("Zuletzt gewählter");
    name.map_or_else(|| title.to_owned(), |(_, name)| format!("{title} ({name})"))
}

/// The modes a prompt to Claude can run in, id and name.
pub fn modes() -> Vec<(String, String)> {
    ide_session::modes::claude("", false)
        .into_iter()
        .map(|mode| (mode.id, mode.label))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn the_entry_for_the_last_mode_says_which_one_that_is() {
        let agent = |id: &str, mode: Option<&str>| PromptAgent {
            id: id.into(),
            name: id.into(),
            mode: mode.map(str::to_owned),
        };
        let (id, name) = modes().pop().expect("a mode");
        let known = [agent("codex", Some("plan")), agent(CLAUDE, Some(&id))];
        let plain = t("Zuletzt gewählter");
        assert_eq!(last_mode(&known), format!("{plain} ({name})"));
        assert_eq!(last_mode(&known[..1]), plain);
        assert_eq!(last_mode(&[agent(CLAUDE, None)]), plain);
        assert_eq!(last_mode(&[agent(CLAUDE, Some("newer"))]), plain);
    }

    pub(crate) fn draft() -> Draft {
        Draft {
            name: " Nightly ".into(),
            text: "make".into(),
            kind: Kind::Script,
            ..Draft::new("a-1".into(), "w".into(), "claude".into(), 77)
        }
    }

    fn target(server: &str) -> Distant {
        Distant {
            server: server.into(),
            project: "w-1".into(),
            server_name: server.into(),
            project_name: "site".into(),
            text: String::new(),
        }
    }

    #[test]
    fn an_order_elsewhere_needs_its_project() {
        let distant = Draft {
            kind: Kind::Distant,
            ..draft()
        };
        assert_eq!(distant.checked().map_err(|(field, _)| field), Err(Field::Target));
        assert!(
            Kind::offered(false).contains(&Kind::Distant),
            "it needs no factory here"
        );
    }

    #[test]
    fn a_draft_makes_the_automation_it_was_read_from() {
        let script = Draft {
            again_at_limit: true,
            days: vec![Weekday(2)],
            most: " 30 ".into(),
            ..draft()
        };
        let prompt = Draft {
            kind: Kind::Prompt,
            mode: Some("plan".into()),
            every: Every::Month,
            day: 31,
            ..draft()
        };
        let often = Draft {
            every: Every::Minutes,
            minutes: " 5 ".into(),
            on: false,
            ..draft()
        };
        let once = Draft {
            every: Every::Once,
            time: 99,
            ..draft()
        };
        let order = Draft {
            kind: Kind::Order,
            criteria: "It builds.".into(),
            full: true,
            ..draft()
        };
        let issues = Draft {
            kind: Kind::Issues,
            text: String::new(),
            issues: 3,
            ..draft()
        };
        let distant = Draft {
            kind: Kind::Distant,
            target: Some(target("evo")),
            ..draft()
        };
        let connected = connected();
        let session = Draft {
            kind: Kind::Prompt,
            mode: Some("plan".into()),
            ..connected.clone()
        };
        let drafts = [
            script,
            prompt,
            often,
            once,
            order,
            issues,
            distant,
            connected,
            session,
            draft(),
        ];
        for made in drafts.map(|draft| draft.automation().unwrap()) {
            assert_eq!(made.name, "Nightly");
            let again = Draft::of(&made, "claude".into(), 77).unwrap();
            assert_eq!(again.automation(), Ok(made));
        }
        let unknown = Automation {
            schedule: Schedule::Unknown,
            ..draft().automation().unwrap()
        };
        assert_eq!(Draft::of(&unknown, "claude".into(), 77), None);
    }

    fn connected() -> Draft {
        Draft {
            kind: Kind::Connected,
            limited: Some("codex".into()),
            model: "m".into(),
            sources: vec![Source {
                connection: "c".into(),
                action: "list".into(),
                arguments: serde_json::Map::new(),
                news: false,
            }],
            ..draft()
        }
    }

    #[test]
    fn work_with_services_needs_a_model_and_something_to_read_or_send() {
        let mut d = connected();
        d.most = "30".into();
        assert_eq!(d.checked().unwrap().most_minutes, Some(30));
        d.model = " ".into();
        assert_eq!(d.checked().unwrap_err().0, Field::Model);
        d = connected();
        d.sources.clear();
        assert_eq!(d.checked().unwrap_err().0, Field::Uses);
        d.steps = vec![Step {
            connection: "c".into(),
            action: "post".into(),
            arguments: serde_json::Map::new(),
            text: String::new(),
            always: false,
        }];
        assert_eq!(
            d.checked().unwrap_err().0,
            Field::Uses,
            "nobody said where the text goes"
        );
        d.kind = Kind::Script;
        assert!(d.checked().is_ok(), "another kind does not mind");
    }

    #[test]
    fn a_prompt_becomes_a_session_with_the_services_the_user_chose() {
        let mut d = Draft {
            kind: Kind::Prompt,
            mode: Some("plan".into()),
            ..connected()
        };
        let Work::Session(session) = d.automation().unwrap().work else {
            panic!("it uses services");
        };
        assert_eq!(
            (session.agent.as_deref(), session.mode.as_deref()),
            (Some("claude"), Some("plan"))
        );
        assert!(session.model.is_empty(), "the agent has its own sign-in");
        d.sources[0].action.clear();
        assert_eq!(d.checked().unwrap_err().0, Field::Uses);
        d.sources.clear();
        assert!(matches!(d.automation().unwrap().work, Work::Prompt { .. }));
    }

    #[test]
    fn validation_targets_only_visible_fields() {
        let mut d = draft();
        d.most = "0".into();
        assert_eq!(d.checked().unwrap_err().0, Field::Duration);
        d.kind = Kind::Order;
        assert_eq!(d.checked().unwrap().most_minutes, None);
        d.every = Every::Minutes;
        d.minutes = "0".into();
        assert_eq!(d.checked().unwrap_err().0, Field::Minutes);
        d.name.clear();
        assert_eq!(d.checked().unwrap_err().0, Field::Name);
    }

    #[test]
    fn a_draft_says_what_is_missing() {
        let missing = [
            Draft {
                name: " ".into(),
                ..draft()
            },
            Draft {
                text: "\n".into(),
                ..draft()
            },
            Draft {
                days: Vec::new(),
                ..draft()
            },
            Draft {
                every: Every::Minutes,
                minutes: "often".into(),
                ..draft()
            },
            Draft {
                every: Every::Minutes,
                minutes: "0".into(),
                ..draft()
            },
            Draft {
                most: "0".into(),
                ..draft()
            },
            Draft {
                most: "721".into(),
                ..draft()
            },
        ];
        let why = missing.iter().filter(|draft| draft.automation().is_err()).count();
        assert_eq!(why, missing.len());
        let elsewhere = Draft {
            kind: Kind::Prompt,
            agent: "codex".into(),
            mode: Some("plan".into()),
            ..draft()
        };
        assert!(matches!(
            elsewhere.automation().unwrap().work,
            Work::Prompt { mode: None, .. }
        ));
    }

    fn source(news: bool) -> Source {
        Source {
            news,
            ..connected().sources.remove(0)
        }
    }

    #[test]
    fn a_template_begins_off_and_open_and_is_whole_once_its_places_are_filled() {
        for template in &ide_automations::templates::ALL {
            let made = Draft::from_template(template, ("a-1".into(), "w".into()), "codex".into(), 77);
            let mut d = made.expect(template.id);
            assert!(!d.on && d.sources.is_empty() && d.kind == Kind::Prompt && d.agent == "codex");
            assert_eq!(d.name, template.name());
            assert_eq!(d.checked().unwrap_err().0, Field::Uses);
            for place in 0..template.places.len() {
                d.put_source(None, Some(place), source(false));
            }
            assert_eq!(d.templated.as_ref().unwrap().open(), Vec::<usize>::new());
            let whole = d.checked().unwrap();
            assert_eq!(whole.schedule, template.schedule(false), "{}", template.id);
            d.remove_source(0);
            assert_eq!(d.templated.as_ref().unwrap().open(), [0]);
        }
    }

    #[test]
    fn a_template_looks_often_only_while_it_waits_for_news() {
        let template = Template::find("sentry-errors").unwrap();
        let mut d = Draft::from_template(template, ("a-1".into(), "w".into()), "claude".into(), 77).unwrap();
        d.put_source(None, Some(0), source(true));
        assert_eq!(d.checked().unwrap().schedule, template.schedule(true));
        d.minutes = "30".into();
        d.put_source(Some(0), None, source(true));
        assert_eq!(d.minutes, "30", "what the user set stays");
        d.put_source(Some(0), None, source(false));
        assert_eq!(d.checked().unwrap().schedule, template.schedule(false));
    }

    #[test]
    fn work_that_waits_for_news_needs_a_schedule_to_look_by() {
        let mut d = connected();
        d.sources[0].news = true;
        assert!(d.checked().is_ok(), "a time of day");
        d.every = Every::Minutes;
        for (minutes, fits) in [("4", false), ("5", true)] {
            d.minutes = minutes.into();
            assert_eq!(d.checked().is_ok(), fits, "{minutes}");
        }
        d.every = Every::Once;
        assert_eq!(d.checked().unwrap_err().0, Field::Every);
        d.sources[0].news = false;
        assert!(d.checked().is_ok());
    }
}
