//! The connected services an automation uses (docs/phase-42.md, E615, E616, E618, E665), as its tab lists them and the
//! user agrees to them.

use std::collections::BTreeMap;
use std::path::Path;

use ide_agent::{ProviderKind, Wire};
use ide_automations::{Automation, Connected, LIMITED_AGENTS, Run, Source, Step, Work};
use ide_connectors::own;
use ide_connectors::recipe::{Class, Wording};
use ide_connectors::rights::Setting;
use ide_connectors::wire::{ActionView, Kind as Service, Listed, ServerModel, State};
use ide_core::explain::Explained;
use serde_json::{Map, Value};
use splat_i18n::{t, tf};

use crate::arguments::{arguments, plain, statement_title, wording};
use crate::draft::{Draft, Kind, modes};
use crate::model::{self, Words};

/// How much of a long text a line shows.
const SHORT: usize = 120;

/// What a server has connected, as far as an automation needs it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Services {
    pub connections: Vec<Listed>,
    pub models: Vec<ServerModel>,
    /// The actions of the connections that were looked at, by the connection's id.
    pub actions: BTreeMap<String, Vec<ActionView>>,
}

/// Who calls the sources of an automation, and what the agent sees of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// The agent of a session, which sees them whole.
    Session,
    /// The app's own agent, which sees no more than a summary of what strangers wrote.
    Limited,
    /// The server, before another agent runs.
    Beforehand,
}

/// What an automation does with an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Reads it during the run.
    Source,
    /// Sends the text of the run there afterwards.
    Step,
}

/// A source or a step on its way through the sheet that sets it up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Use {
    pub connection: String,
    pub action: String,
    pub arguments: Map<String, Value>,
    /// The argument that takes the text of the run; empty for a source.
    pub text: String,
    pub always: bool,
    /// The automation runs only once this source has something new.
    pub news: bool,
}

impl From<&Source> for Use {
    fn from(source: &Source) -> Use {
        Use {
            connection: source.connection.clone(),
            action: source.action.clone(),
            arguments: source.arguments.clone(),
            news: source.news,
            ..Use::default()
        }
    }
}

impl From<&Step> for Use {
    fn from(step: &Step) -> Use {
        Use {
            connection: step.connection.clone(),
            action: step.action.clone(),
            arguments: step.arguments.clone(),
            text: step.text.clone(),
            always: step.always,
            news: false,
        }
    }
}

impl Use {
    pub fn source(self) -> Source {
        Source {
            connection: self.connection,
            action: self.action,
            arguments: self.arguments,
            news: self.news,
        }
    }

    pub fn step(self) -> Step {
        Step {
            connection: self.connection,
            action: self.action,
            arguments: self.arguments,
            text: self.text,
            always: self.always,
        }
    }
}

/// What a line about a use warns of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    None,
    /// Strangers can write there.
    Foreign,
    /// It will not work as it is.
    Trouble,
}

/// A source or step as the tab lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseLine {
    pub notice: Notice,
    pub title: String,
    pub detail: String,
}

/// What a source strangers can write to means for the run.
pub fn foreign_words(reading: Reading) -> &'static str {
    match reading {
        Reading::Session => t(
            "Hier können Fremde schreiben. Ihre Texte könnten den Agenten zu etwas verleiten; wie viel er darf, bestimmt der Modus.",
        ),
        Reading::Limited | Reading::Beforehand => {
            t("Hier können Fremde schreiben. Der Agent sieht deshalb von jedem Eintrag nur eine Zusammenfassung.")
        }
    }
}

/// The agents that can work with connected services, the app's own first and without an id, and `kept` where a newer
/// version set it.
pub fn limited_agents(kept: Option<&str>) -> Vec<Option<String>> {
    let kept = kept.filter(|kept| !LIMITED_AGENTS.contains(kept));
    let others = LIMITED_AGENTS.into_iter().chain(kept);
    std::iter::once(None)
        .chain(others.map(|id| Some(id.to_owned())))
        .collect()
}

pub fn limited_name(agent: Option<&str>) -> &str {
    match agent {
        None => t("Eigener Agent"),
        Some("claude") => "Claude",
        Some("codex") => "Codex",
        Some("opencode") => "OpenCode",
        Some(id) => id,
    }
}

/// What the agent of a session can do.
pub fn session_words() -> &'static str {
    t(
        "Er arbeitet mit seiner Anmeldung und deinen Rechten auf dem Server. Was er hier nicht ohne Rückfrage darf, fragt er dich.",
    )
}

/// What the choice of an agent besides the app's own means for the sources.
pub fn beforehand_words() -> &'static str {
    t("Die Quellen werden vor dem Lauf gelesen, nur mit den Angaben, die du festlegst.")
}

/// Whether `agent` speaks the protocol of the model `model`, which the server asks for as well; one nobody knows may.
pub fn fits(agent: Option<&str>, model: &ServerModel) -> bool {
    let wire = ProviderKind::from_id(&model.kind).map(ProviderKind::wire);
    match (spoken(agent), wire) {
        (Some(spoken), Some(wire)) => spoken == wire,
        _ => true,
    }
}

/// The one protocol `agent` speaks; none where it is not bound to one.
fn spoken(agent: Option<&str>) -> Option<Wire> {
    match agent? {
        "claude" => Some(Wire::Anthropic),
        "codex" | "opencode" => Some(Wire::OpenAiChat),
        _ => None,
    }
}

/// Which models `agent` works with, where it does not work with every one.
pub fn fits_words(agent: Option<&str>) -> Option<String> {
    let protocol = match spoken(agent)? {
        Wire::Anthropic => "Anthropic",
        Wire::OpenAiChat | Wire::Gemini => "OpenAI",
    };
    Some(tf(
        "{} arbeitet nur mit Modellen, die über die Schnittstelle von {} antworten.",
        &[limited_name(agent), protocol],
    ))
}

/// What it means that a source starts the run.
pub fn news_words() -> &'static str {
    t("Startet den Lauf, sobald es hier etwas Neues gibt.")
}

/// What the schedule means for an automation that waits for something new.
pub fn looks_words() -> &'static str {
    t("So oft sieht der Server nach, ob es etwas Neues gibt. Einen Agenten startet er nur dann.")
}

/// What it means that a source names its latest entries alone.
pub fn gaps_words() -> &'static str {
    t("Diese Quelle nennt nur ihre neuesten Einträge. Kommen zwischen zwei Blicken viele dazu, können welche fehlen.")
}

/// Whether nobody but the user says what `action` is called with as a source.
pub fn is_whole(action: &ActionView, reading: Reading, news: bool) -> bool {
    match reading {
        Reading::Session => news,
        Reading::Limited => news || action.foreign,
        Reading::Beforehand => true,
    }
}

/// How the user reads `action` of `connection`, or its name where neither is known.
pub fn action_title<'a>(connection: Option<&Listed>, name: &'a str, action: Option<&'a ActionView>) -> &'a str {
    let kind = connection.map_or(&Service::Unknown, |listed| &listed.kind);
    own::title(kind, name, action.and_then(|action| action.title.as_deref()))
}

fn reads(action: &ActionView) -> bool {
    action.class == Class::Read || action.setting == Setting::Reads
}

impl Reading {
    pub fn of(draft: &Draft) -> Reading {
        match (draft.kind, &draft.limited) {
            (Kind::Connected, Some(_)) => Reading::Beforehand,
            (Kind::Connected, None) => Reading::Limited,
            _ => Reading::Session,
        }
    }
}

impl Purpose {
    /// Whether `action` can serve it: what deletes, pays or releases something is no step of an automation.
    pub fn takes(self, action: &ActionView) -> bool {
        action.setting != Setting::Off
            && match self {
                Purpose::Source => reads(action),
                Purpose::Step => !reads(action) && action.class != Class::Delete,
            }
    }

    /// Whether the agent may write the statement of its action, as it does in any session.
    pub fn leaves_statements(self, reading: Reading) -> bool {
        self == Purpose::Source && reading == Reading::Session
    }
}

impl Services {
    pub fn connection(&self, id: &str) -> Option<&Listed> {
        self.connections.iter().find(|listed| listed.id == id)
    }

    pub fn action(&self, connection: &str, name: &str) -> Option<&ActionView> {
        self.actions.get(connection)?.iter().find(|action| action.name == name)
    }

    /// `runs` with the actions of their steps as the user reads them.
    pub fn titled(&self, mut runs: Vec<Run>) -> Vec<Run> {
        for step in runs.iter_mut().flat_map(|run| &mut run.steps) {
            let connection = self.connections.iter().find(|listed| listed.name == step.connection);
            let action = connection.and_then(|listed| self.action(&listed.id, &step.action));
            step.action = action_title(connection, &step.action, action).to_owned();
        }
        runs
    }

    /// The connections an automation in `project` can use, and the one it uses already.
    pub fn offered(&self, project: Option<&Path>, used: &str) -> Vec<&Listed> {
        let is_for = |listed: &Listed| match (&listed.projects, project) {
            (Some(projects), Some(project)) => projects.iter().any(|one| one == project),
            _ => true,
        };
        let connections = self.connections.iter();
        connections
            .filter(|listed| listed.id == used || is_for(listed))
            .collect()
    }

    pub fn model(&self, id: &str) -> Option<&ServerModel> {
        self.models.iter().find(|model| model.id == id)
    }

    /// Keeps the actions `before` knew of the connections that this answer says nothing about.
    pub fn keep(&mut self, before: Services) {
        for (id, actions) in before.actions {
            if self.connection(&id).is_some() {
                self.actions.entry(id).or_insert(actions);
            }
        }
    }

    /// Why `used` will not work; none where it does or nobody knows yet.
    fn trouble(&self, purpose: Purpose, used: &Use, reading: Reading) -> Option<String> {
        let Some(listed) = self.connection(&used.connection) else {
            return Some(t("Diese Verbindung gibt es auf dem Server nicht mehr.").to_owned());
        };
        let actions = self.actions.get(&used.connection)?;
        let action = actions.iter().find(|action| action.name == used.action);
        match action {
            None => Some(t("Der Dienst bietet diese Aktion nicht mehr an.").to_owned()),
            Some(action) if !purpose.takes(action) => {
                Some(t("Diese Aktion ist in den Einstellungen dafür nicht freigegeben.").to_owned())
            }
            Some(_) if listed.state == State::SignIn => Some(t("Anmeldung abgelaufen").to_owned()),
            Some(_) => self.unfixed(purpose, used, reading),
        }
    }

    /// What `used` cannot do without and has not, where no agent adds it.
    fn unfixed(&self, purpose: Purpose, used: &Use, reading: Reading) -> Option<String> {
        let action = self.action(&used.connection, &used.action)?;
        if purpose == Purpose::Step && wording(&action.wordings, &used.text) == Wording::Target {
            let title = action_title(self.connection(&used.connection), &used.action, Some(action));
            return Some(tf(
                "In „{}“ schreibt der Agent bei „{}“ keinen Text. Das legst du in der Automation selbst fest.",
                &[&used.text, title],
            ));
        }
        let whole = purpose == Purpose::Source && is_whole(action, reading, used.news);
        let is_open = purpose.leaves_statements(reading);
        let known = arguments(
            &action.schema,
            &used.arguments,
            self.statement(used).map(|name| (name, is_open)),
        );
        let is_missing = |name: &String| !used.arguments.contains_key(name);
        let mut open = (known.iter()).filter(|argument| argument.is_needed(whole) && is_missing(&argument.name));
        open.next().map(|argument| argument.missing())
    }

    /// The argument of `used` that holds a statement.
    fn statement(&self, used: &Use) -> Option<&'static str> {
        own::statement(&self.connection(&used.connection)?.kind, &used.action)
    }

    /// Why `draft` could not run with its sources and steps as they are.
    pub fn refuses(&self, draft: &Draft) -> Option<Explained> {
        if !draft.kind.has_services() {
            return None;
        }
        let reading = Reading::of(draft);
        let sources = draft.sources.iter().map(|source| (Purpose::Source, Use::from(source)));
        let steps = draft.steps.iter().map(|step| (Purpose::Step, Use::from(step)));
        sources.chain(steps).find_map(|(purpose, used)| {
            let why = self.unfixed(purpose, &used, reading)?;
            let title = self.line(purpose, &used, reading).title;
            Some(Explained(format!("{title}: {why}")))
        })
    }

    /// `used` as a line that shortens long texts, to be read beside others.
    pub fn brief(&self, purpose: Purpose, used: &Use, reading: Reading) -> UseLine {
        let mut used = used.clone();
        for value in used.arguments.values_mut() {
            if let Value::String(text) = value {
                *text = short(text);
            }
        }
        self.line(purpose, &used, reading)
    }

    /// `used` as a line; what is open is trouble where `reading` has no agent add it.
    pub fn line(&self, purpose: Purpose, used: &Use, reading: Reading) -> UseLine {
        let connection = self.connection(&used.connection);
        let action = self.action(&used.connection, &used.action);
        let title = format!(
            "{} · {}",
            connection.map_or(t("Unbekannte Verbindung"), |listed| listed.name.as_str()),
            action_title(connection, &used.action, action)
        );
        let mut detail: Vec<String> = (used.arguments.iter())
            .map(|(name, value)| {
                let is_statement = self.statement(used) == Some(name);
                let name = if is_statement { statement_title() } else { name };
                format!("{name}: {}", plain(value))
            })
            .collect();
        if purpose == Purpose::Step {
            detail.push(tf("Der Text des Laufs geht in „{}“.", &[&used.text]));
            if action.is_some_and(|action| wording(&action.wordings, &used.text) == Wording::Unjudged) {
                detail.push(tf(
                    "Was „{}“ bei diesem Dienst bewirkt, ist nicht geprüft. Über dieses Feld entscheidet der Text des Agenten, auch wenn es ein Ziel oder einen Empfänger nennt.",
                    &[&used.text],
                ));
            }
            detail.push(when(used.always).to_owned());
        }
        if used.news {
            detail.push(news_words().to_owned());
            let gaps = action
                .and_then(|action| action.trigger.as_ref())
                .is_some_and(|trigger| trigger.gaps);
            detail.extend(gaps.then(|| gaps_words().to_owned()));
        }
        let trouble = self.trouble(purpose, used, reading);
        let is_foreign = purpose == Purpose::Source && action.is_some_and(|action| action.foreign);
        if is_foreign {
            detail.push(foreign_words(reading).to_owned());
        }
        let notice = match (&trouble, is_foreign) {
            (Some(_), _) => Notice::Trouble,
            (None, true) => Notice::Foreign,
            (None, false) => Notice::None,
        };
        detail.extend(trouble);
        UseLine {
            notice,
            title,
            detail: detail.join("\n"),
        }
    }
}

/// The start of `text` on one line.
fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(SHORT) {
        Some((end, _)) => format!("{} …", text.get(..end).unwrap_or_default().trim_end()),
        None => text,
    }
}

/// When a step is carried out.
pub fn when(always: bool) -> &'static str {
    if always {
        t("Auch wenn der Lauf nichts gefunden hat")
    } else {
        t("Nur wenn der Lauf etwas gefunden hat")
    }
}

/// Everything the user agrees to with `automation`, nothing of it shortened; `offset` is how far the server's time is
/// ahead of UTC, in minutes.
pub fn whole(automation: &Automation, services: &Services, offset: i32, words: &Words) -> String {
    let mut parts = Vec::new();
    let mut part = |title: &str, lines: Vec<String>| parts.push(format!("{title}\n{}", lines.join("\n")));
    part(t("Anweisungen"), vec![automation.work.text().to_owned()]);
    if let Some(services_of) = automation.work.services() {
        let Connected {
            agent,
            mode,
            model,
            sources,
            steps,
            ..
        } = services_of;
        let reading = match (&automation.work, agent) {
            (Work::Session(_), _) => Reading::Session,
            (_, None) => Reading::Limited,
            (_, Some(_)) => Reading::Beforehand,
        };
        let mut works = vec![limited_name(agent.as_deref()).to_owned()];
        if reading == Reading::Session {
            let last = || t("Zuletzt gewählter").to_owned();
            let mode = mode.clone().map_or_else(last, |mode| {
                let known = modes().into_iter().find(|(id, _)| *id == mode);
                known.map_or(mode, |(_, name)| name)
            });
            works.push(format!("{}: {mode}", t("Modus")));
            works.push(session_words().to_owned());
        } else {
            works.extend(agent.as_ref().map(|_| beforehand_words().to_owned()));
        }
        part(t("Agent"), works);
        if reading != Reading::Session {
            let model = match services.model(model) {
                Some(model) => format!("{} · {} · {}", model.name, model.model, model.address),
                None => t("Dieses Modell ist auf dem Server nicht mehr eingerichtet.").to_owned(),
            };
            part(t("Modell"), vec![model]);
        }
        let lines = |purpose, uses: Vec<Use>| -> Vec<String> {
            let line = |used: &Use| {
                let UseLine { title, detail, .. } = services.line(purpose, used, reading);
                // The names the services give themselves can mislead, so the action's own stands beside them.
                let title = format!("{title} ({})", used.action);
                if detail.is_empty() {
                    title
                } else {
                    format!("{title}\n{detail}")
                }
            };
            uses.iter().map(line).collect()
        };
        if !sources.is_empty() {
            part(
                t("Quellen"),
                lines(Purpose::Source, sources.iter().map(Use::from).collect()),
            );
        }
        if !steps.is_empty() {
            let steps = steps.iter().map(Use::from).collect();
            part(t("Schritte nach dem Lauf"), lines(Purpose::Step, steps));
        }
    }
    let schedule = model::schedule(&automation.schedule, words);
    let mut when = vec![format!("{schedule} ({})", model::zone(offset))];
    if automation.watches() {
        when.push(looks_words().to_owned());
    }
    if !automation.on {
        when.push(t("Aus").to_owned());
    }
    when.extend((automation.most_minutes).map(|most| format!("{}: {most}", t("Höchstdauer in Minuten"))));
    part(t("Zeitplan"), when);
    parts.join("\n\n")
}

#[cfg(test)]
pub(crate) mod tests {
    use ide_automations::Schedule;
    use ide_connectors::wire::Kind;
    use serde_json::json;

    use super::*;

    pub(crate) fn listed(id: &str) -> Listed {
        Listed {
            id: id.into(),
            name: format!("Name {id}"),
            address: "https://x.example".into(),
            kind: Kind::Mcp,
            recipe: None,
            checked: false,
            state: State::Connected,
            projects: None,
            hold: None,
        }
    }

    fn action(name: &str, class: Class, setting: Setting, foreign: bool) -> ActionView {
        ActionView {
            name: name.into(),
            title: Some(format!("Title {name}")),
            description: String::new(),
            class,
            judged: true,
            setting,
            schema: Value::Null,
            foreign,
            trigger: None,
            wordless: false,
            wordings: std::collections::BTreeMap::new(),
        }
    }

    fn services() -> Services {
        let actions = vec![
            action("read", Class::Read, Setting::Usual, true),
            action("post", Class::Write, Setting::Usual, false),
            action("off", Class::Read, Setting::Off, false),
        ];
        Services {
            connections: vec![listed("c")],
            models: vec![ServerModel {
                id: "m".into(),
                name: "Mine".into(),
                kind: "ollama".into(),
                address: "http://localhost:11434/v1".into(),
                model: "small".into(),
            }],
            actions: BTreeMap::from([("c".to_owned(), actions)]),
        }
    }

    fn used(action: &str) -> Use {
        Use {
            connection: "c".into(),
            action: action.into(),
            arguments: Map::from_iter([("project".to_owned(), json!("shop"))]),
            text: "body".into(),
            always: false,
            news: false,
        }
    }

    #[test]
    fn only_what_reads_is_a_source_and_only_what_writes_a_step() {
        let takes = |class, setting| {
            let action = action("a", class, setting, false);
            (Purpose::Source.takes(&action), Purpose::Step.takes(&action))
        };
        assert_eq!(takes(Class::Read, Setting::Usual), (true, false));
        assert_eq!(takes(Class::Write, Setting::Reads), (true, false));
        assert_eq!(takes(Class::Write, Setting::Asks), (false, true));
        assert_eq!(takes(Class::Delete, Setting::Asks), (false, false));
        assert_eq!(takes(Class::Read, Setting::Off), (false, false));
    }

    #[test]
    fn a_source_strangers_write_to_says_so_and_one_that_is_gone_says_that() {
        let services = services();
        let line = services.line(Purpose::Source, &used("read"), Reading::Limited);
        assert_eq!(
            (line.notice, line.title.as_str()),
            (Notice::Foreign, "Name c · Title read")
        );
        assert!(line.detail.starts_with("project: shop\n") && line.detail.contains("Fremde"));
        let step = services.line(Purpose::Step, &used("post"), Reading::Limited);
        assert_eq!(step.notice, Notice::None);
        assert!(step.detail.contains("„body“") && step.detail.contains("Nur wenn"));
        for gone in ["off", "never"] {
            assert_eq!(
                services.line(Purpose::Source, &used(gone), Reading::Limited).notice,
                Notice::Trouble,
                "{gone}"
            );
        }
        let nothing = Services::default().line(Purpose::Source, &used("read"), Reading::Limited);
        assert_eq!(nothing.notice, Notice::Trouble);
        let unread = Services {
            actions: BTreeMap::new(),
            ..services
        };
        assert_eq!(
            unread.line(Purpose::Source, &used("read"), Reading::Limited).notice,
            Notice::None
        );
    }

    #[test]
    fn a_step_says_where_the_agents_text_decides_and_leaves_targets_to_the_user() {
        let mut services = services();
        let says = "entscheidet der Text des Agenten";
        let line = services.line(Purpose::Step, &used("post"), Reading::Limited);
        assert!(line.detail.contains(says), "{}", line.detail);
        let mut judge = |wording| {
            services.actions.get_mut("c").unwrap()[1].wordings = BTreeMap::from([("body".to_owned(), wording)]);
            let draft = Draft {
                kind: crate::draft::Kind::Connected,
                steps: vec![used("post").step()],
                ..Draft::new("a".into(), "w".into(), "claude".into(), 1)
            };
            let line = services.line(Purpose::Step, &used("post"), Reading::Limited);
            (
                line.notice,
                line.detail.contains(says),
                services.refuses(&draft).is_some(),
            )
        };
        assert_eq!(judge(Wording::Content), (Notice::None, false, false));
        assert_eq!(judge(Wording::Target), (Notice::Trouble, false, true));
    }

    #[test]
    fn a_source_read_beforehand_needs_all_that_is_required() {
        let mut services = services();
        let actions = services.actions.get_mut("c").unwrap();
        actions[0].schema = json!({"properties": {"team": {"type": "string"}}, "required": ["team"]});
        actions[0].foreign = false;
        let mut source = used("read");
        assert_eq!(
            services.line(Purpose::Source, &source, Reading::Limited).notice,
            Notice::None
        );
        let line = services.line(Purpose::Source, &source, Reading::Beforehand);
        assert!(line.notice == Notice::Trouble && line.detail.contains("„team“"));
        let mut draft = Draft {
            kind: crate::draft::Kind::Connected,
            sources: vec![source.clone().source()],
            ..Draft::new("a".into(), "w".into(), "claude".into(), 1)
        };
        assert_eq!(services.refuses(&draft), None, "the app's own agent adds it");
        draft.sources[0].news = true;
        assert!(
            services.refuses(&draft).is_some(),
            "the server looks for news without an agent"
        );
        draft.sources[0].news = false;
        draft.limited = Some("codex".into());
        assert!(services.refuses(&draft).unwrap().0.contains("„team“"));
        draft.kind = crate::draft::Kind::Prompt;
        assert_eq!(services.refuses(&draft), None, "the agent of a session adds it");
        draft.kind = crate::draft::Kind::Connected;
        source.arguments.insert("team".into(), json!("a"));
        assert_eq!(
            services.line(Purpose::Source, &source, Reading::Beforehand).notice,
            Notice::None
        );
        draft.sources = vec![source.source()];
        assert_eq!(services.refuses(&draft), None);
    }

    #[test]
    fn a_source_that_starts_the_run_says_so_and_what_may_be_missed() {
        let mut services = services();
        let mut source = used("read");
        source.news = true;
        assert!(
            !services
                .line(Purpose::Source, &source, Reading::Limited)
                .detail
                .contains(gaps_words())
        );
        services.actions.get_mut("c").unwrap()[0].trigger = Some(ide_connectors::news::Trigger {
            id: "id".into(),
            gaps: true,
        });
        let line = services.line(Purpose::Source, &source, Reading::Limited);
        assert!(line.detail.contains(news_words()) && line.detail.contains(gaps_words()));
    }

    #[test]
    fn an_agent_fits_the_models_whose_protocol_it_speaks() {
        let model = |kind: ProviderKind| ServerModel {
            kind: kind.id().into(),
            ..services().models.remove(0)
        };
        for (agent, anthropic, ollama, gemini) in [
            (None, true, true, true),
            (Some("claude"), true, false, false),
            (Some("codex"), false, true, false),
            (Some("opencode"), false, true, false),
            (Some("newer"), true, true, true),
        ] {
            let does = [ProviderKind::Anthropic, ProviderKind::Ollama, ProviderKind::Gemini];
            let does = does.map(|kind| fits(agent, &model(kind)));
            assert_eq!(does, [anthropic, ollama, gemini], "{agent:?}");
        }
    }

    #[test]
    fn the_actions_of_the_apps_own_connections_have_words_of_their_own() {
        let feed = Listed {
            kind: Kind::Feed,
            ..listed("feed")
        };
        let services = Services {
            connections: vec![feed.clone()],
            ..Services::default()
        };
        let read = own::title(&Kind::Feed, "read_feed", None);
        assert_ne!(read, "read_feed");
        assert_eq!(action_title(Some(&feed), "read_feed", None), read);
        assert_eq!(action_title(None, "read_feed", None), "read_feed");
        let source = Use {
            connection: "feed".into(),
            action: "read_feed".into(),
            ..Use::default()
        };
        assert!(
            services
                .line(Purpose::Source, &source, Reading::Limited)
                .title
                .ends_with(read)
        );
    }

    #[test]
    fn a_database_is_asked_only_what_the_user_wrote() {
        let mut services = services();
        services.connections[0].kind = Kind::Database;
        let mut query = action("query", Class::Read, Setting::Usual, false);
        query.schema = json!({"properties": {"sql": {"type": "string"}}, "required": ["sql"]});
        let mut execute = query.clone();
        (execute.name, execute.class) = ("execute".into(), Class::Write);
        services.actions.insert("c".into(), vec![query, execute]);
        let with = |action: &str, sql: Option<&str>| Use {
            arguments: sql.map(|sql| ("sql".to_owned(), json!(sql))).into_iter().collect(),
            ..used(action)
        };
        let mut draft = Draft {
            kind: crate::draft::Kind::Connected,
            sources: vec![with("query", None).source()],
            ..Draft::new("a".into(), "w".into(), "claude".into(), 1)
        };
        let unstated = crate::arguments::unstated_words();
        assert!(services.refuses(&draft).unwrap().0.ends_with(unstated));
        let long = format!("SELECT a\n  FROM b WHERE {}", "c AND ".repeat(40));
        let source = with("query", Some(&long));
        draft.sources = vec![source.clone().source()];
        assert_eq!(services.refuses(&draft), None);
        draft.steps = vec![with("execute", None).step()];
        assert!(services.refuses(&draft).unwrap().0.ends_with(unstated));
        let step = (with("execute", None), Reading::Session);
        assert_eq!(
            services.trouble(Purpose::Step, &step.0, step.1).as_deref(),
            Some(unstated)
        );
        let open = with("query", None);
        assert_eq!(services.trouble(Purpose::Source, &open, Reading::Session), None);
        assert!(
            services
                .line(Purpose::Source, &source, Reading::Limited)
                .detail
                .contains(&long)
        );
        let brief = services.brief(Purpose::Source, &source, Reading::Limited).detail;
        assert!(
            brief.contains("SELECT a FROM b") && brief.contains('…') && !brief.contains(long.trim()),
            "{brief}"
        );
    }

    #[test]
    fn what_was_known_of_a_connection_stays_until_the_server_says_more() {
        let before = services();
        let mut newer = services();
        newer.actions.clear();
        newer.keep(before.clone());
        assert_eq!(newer, before);
        for actions in newer.actions.values_mut() {
            actions.clear();
        }
        let latest = newer.clone();
        newer.keep(before.clone());
        assert_eq!(newer, latest);
        let mut gone = Services::default();
        gone.keep(before);
        assert!(gone.actions.is_empty());
    }

    #[test]
    fn the_own_agent_is_offered_first_and_one_of_a_newer_version_stays() {
        let names = |kept| {
            let agents = limited_agents(kept);
            let names = agents.iter().map(|agent| limited_name(agent.as_deref()).to_owned());
            names.collect::<Vec<_>>()
        };
        assert_eq!(names(None), ["Eigener Agent", "Claude", "Codex", "OpenCode"]);
        assert_eq!(names(Some("codex")).len(), 4);
        assert_eq!(names(Some("newer")).last().map(String::as_str), Some("newer"));
    }

    #[test]
    fn connections_of_other_projects_are_offered_only_where_they_are_used() {
        let mut services = services();
        services.connections[0].projects = Some(vec!["/a".into()]);
        let offered = |project: &str, used| services.offered(Some(Path::new(project)), used).len();
        assert_eq!((offered("/a", ""), offered("/b", ""), offered("/b", "c")), (1, 0, 1));
    }

    #[test]
    fn the_user_agrees_to_everything_the_automation_does() {
        let automation = Automation {
            id: "a".into(),
            name: "Digest".into(),
            workspace: "w".into(),
            work: Work::Connected(Connected {
                text: "Sum up.".into(),
                agent: Some("codex".into()),
                mode: None,
                model: "m".into(),
                sources: vec![used("read").source()],
                steps: vec![used("post").step()],
            }),
            schedule: Schedule::Minutes { count: 5 },
            on: true,
            most_minutes: None,
        };
        let words = Words {
            time: &|seconds| format!("t{seconds}"),
            days: &[],
        };
        let session = Automation {
            work: Work::Session(Connected {
                agent: Some("claude".into()),
                mode: Some("plan".into()),
                model: String::new(),
                ..automation.work.services().unwrap().clone()
            }),
            ..automation.clone()
        };
        let told = super::whole(&session, &services(), 60, &words);
        assert!(told.contains(session_words()) && told.contains(foreign_words(Reading::Session)));
        assert!(told.contains("Claude") && !told.contains(t("Modell")), "{told}");
        let whole = super::whole(&automation, &services(), 60, &words);
        for part in [
            "Sum up.",
            "Codex",
            "small · http://localhost:11434/v1",
            "Title read (read)",
            "Title post (post)",
            "project: shop",
            "Alle 5 Minuten (UTC+01:00)",
        ] {
            assert!(whole.contains(part), "{part} in {whole}");
        }
    }
}
