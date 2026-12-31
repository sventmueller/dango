//! The connectors in the user's words, and which of them the page shows.

use std::path::{Path, PathBuf};

use ide_connectors::own;
use ide_connectors::recipe::{Class, Cost, Topic};
use ide_connectors::rights::Setting;
use ide_connectors::wire::{
    ActionView, Ended, Held, Hold, Key, Kind, Listed, Offered, PermitServer, PermitView, State, Used,
};
use ide_core::explain::Explained;
use splat_i18n::{t, tf};

/// The topics the page can be narrowed to, those the services of this version have first.
pub(crate) const TOPICS: [Topic; 6] = [
    Topic::Code,
    Topic::Tickets,
    Topic::Operations,
    Topic::Data,
    Topic::Mail,
    Topic::Research,
];

pub(crate) fn topic(topic: Topic) -> &'static str {
    match topic {
        Topic::Code => t("Code"),
        Topic::Tickets => t("Tickets"),
        Topic::Operations => t("Betrieb"),
        Topic::Data => t("Daten"),
        Topic::Mail => t("Mail"),
        Topic::Research => t("Recherche"),
        Topic::Other => t("Sonstiges"),
    }
}

pub(crate) fn cost(cost: Cost) -> Option<&'static str> {
    Some(match cost {
        Cost::Free => t("kostenlos"),
        Cost::Account => t("Konto nötig"),
        Cost::Paid => t("kostenpflichtig"),
        Cost::Call => t("Kosten je Aufruf"),
        Cost::Unknown => return None,
    })
}

/// How a connection is, as one line with a symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) symbol: &'static str,
    pub(crate) mood: Mood,
    /// Short enough to stand beside the connection's name.
    pub(crate) text: String,
    /// What it takes a line of its own to say.
    pub(crate) why: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
    Good,
    Warning,
    Open,
}

pub(crate) fn status(listed: &Listed) -> Status {
    let (warning, pause) = ("exclamationmark.triangle.fill", "pause.circle.fill");
    let held = listed.hold.as_ref().map(|hold| hold.kind);
    let (symbol, mood, text, why) = match &listed.state {
        _ if held == Some(Held::Blocked) => ("nosign", Mood::Warning, t("Gesperrt"), None),
        _ if matches!(held, Some(Held::All | Held::Unknown)) => (pause, Mood::Warning, t("Pausiert"), None),
        State::Connected if held == Some(Held::Writing) => (pause, Mood::Warning, t("Schreiben pausiert"), None),
        State::Connected => ("checkmark.circle.fill", Mood::Good, t("Verbunden"), None),
        State::SignIn => (warning, Mood::Warning, t("Anmeldung abgelaufen"), None),
        State::Trouble(why) => (warning, Mood::Warning, t("Nicht erreichbar"), Some(why.clone())),
        State::Unknown => ("questionmark.circle", Mood::Open, t("Unbekannt"), None),
    };
    Status {
        symbol,
        mood,
        text: text.to_owned(),
        why,
    }
}

pub(crate) fn is_blocked(listed: &Listed) -> bool {
    (listed.hold.as_ref()).is_some_and(|hold| hold.kind == Held::Blocked)
}

/// Whether the user can let the connection go on although the block list is old.
pub(crate) fn can_lift(listed: &Listed) -> bool {
    (listed.hold.as_ref()).is_some_and(|hold| matches!(hold.kind, Held::Writing | Held::All))
}

/// Which projects a connection is for.
pub(crate) fn reach(projects: Option<&[PathBuf]>) -> String {
    match projects {
        None => t("alle Projekte").to_owned(),
        Some([]) => t("in keinem Projekt").to_owned(),
        Some(projects) => {
            let names: Vec<_> = projects.iter().map(|project| project_name(project)).collect();
            tf("nur {}", &[&names.join(", ")])
        }
    }
}

pub(crate) fn project_name(project: &Path) -> String {
    let name = project.file_name().unwrap_or(project.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Whether it is one of the app's own connections, whose actions nobody has to judge.
pub(crate) fn is_own(listed: &Listed) -> bool {
    matches!(listed.kind, Kind::Mail | Kind::Feed | Kind::Database)
}

/// Why the user should not take it for checked; none where there is nothing to say.
pub(crate) fn unchecked(listed: &Listed) -> Option<&'static str> {
    if is_own(listed) || listed.checked {
        None
    } else if listed.recipe.is_some() {
        Some(untried())
    } else {
        Some(t(
            "Niemand hat diesen Dienst geprüft. Jede Aktion gilt als Änderung, bis du sie auf „Lesen“ stellst.",
        ))
    }
}

/// What is to be said of a service whose recipe nobody checked.
pub(crate) fn untried() -> &'static str {
    t(
        "Dieser Dienst wurde noch nicht mit einem echten Konto geprüft. Was als Lesen gilt, folgt den Angaben des Anbieters.",
    )
}

/// Whether it is a database in a file, which takes no sign-in.
pub(crate) fn is_file(listed: &Listed) -> bool {
    listed.kind == Kind::Database && listed.address.starts_with('/')
}

/// The line under a connection's name.
pub(crate) fn connected(listed: &Listed) -> String {
    let status = status(listed);
    let status = match &status.why {
        Some(why) => tf("Nicht erreichbar: {}", &[why]),
        None => status.text,
    };
    let mut parts = vec![status, reach(listed.projects.as_deref())];
    if unchecked(listed).is_some() {
        parts.push(t("nicht geprüft").to_owned());
    }
    let mut lines = vec![parts.join(" · ")];
    lines.extend(listed.hold.as_ref().map(Hold::words));
    lines.join("\n")
}

pub(crate) fn offered(offered: &Offered) -> String {
    let unchecked = (!offered.checked).then(|| t("nicht geprüft"));
    let parts = [Some(topic(offered.topic)), cost(offered.cost), unchecked];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Whether the page shows a service named `name` at `address` while `words` are searched.
pub(crate) fn matches(words: &str, name: &str, address: &str) -> bool {
    let (name, address) = (name.to_lowercase(), address.to_lowercase());
    let mut words = words.split_whitespace().map(str::to_lowercase);
    words.all(|word| name.contains(&word) || address.contains(&word))
}

/// What the user can set of an action, in the order of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Once for a project.
    Read,
    Ask,
    Off,
}

impl Choice {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Choice::Read => t("Lesen"),
            Choice::Ask => t("Fragen"),
            Choice::Off => t("Aus"),
        }
    }

    /// Those `action` can have: what a recipe knows to change something never passes for reading.
    pub(crate) fn of(action: &ActionView) -> Vec<Choice> {
        let reads = action.class == Class::Read || !action.judged;
        let all = [reads.then_some(Choice::Read), Some(Choice::Ask), Some(Choice::Off)];
        all.into_iter().flatten().collect()
    }

    pub(crate) fn now(action: &ActionView) -> Choice {
        match action.setting {
            Setting::Off => Choice::Off,
            Setting::Asks => Choice::Ask,
            Setting::Reads => Choice::Read,
            Setting::Usual if action.class == Class::Read => Choice::Read,
            Setting::Usual => Choice::Ask,
        }
    }

    pub(crate) fn setting(self, action: &ActionView) -> Setting {
        match self {
            Choice::Read if action.class == Class::Read => Setting::Usual,
            Choice::Read => Setting::Reads,
            Choice::Ask => Setting::Asks,
            Choice::Off => Setting::Off,
        }
    }
}

pub(crate) fn action_detail(action: &ActionView) -> &'static str {
    match action.class {
        _ if !action.judged => t("Nicht geprüft, gilt als Änderung"),
        Class::Read => t("Liest nur"),
        Class::Write => t("Ändert oder sendet etwas"),
        Class::Delete => t("Löscht, bezahlt oder gibt etwas frei"),
    }
}

pub(crate) fn permit(kind: &Kind, permit: &PermitView) -> String {
    let project = project_name(&permit.project);
    if let Some(automation) = &permit.automation {
        return match &permit.action {
            Some(action) => tf(
                "Automation „{}“ in {}: {}",
                &[automation, &project, own::title(kind, action, None)],
            ),
            None => tf("{}: Aktion hat sich geändert, fragt wieder", &[automation]),
        };
    }
    match &permit.target {
        None => tf("Lesen in {}", &[&project]),
        Some(target) => tf("Lesen in {}, Text geht an {}", &[&project, target]),
    }
}

/// What the agents of the other server `server` may do without a question, as `permit` says.
pub(crate) fn permit_elsewhere(kind: &Kind, permit: &PermitView, server: &PermitServer) -> String {
    let project = project_name(&permit.project);
    match &permit.action {
        Some(action) => format!("{}: {} · {project}", server.name, own::title(kind, action, None)),
        None => tf("{}: Aktion hat sich geändert, fragt wieder", &[&server.name]),
    }
}

/// The two texts of a use's row: what was done, and when and how it ended.
pub(crate) fn used(kind: &Kind, used: &Used, when: &str) -> (String, String) {
    let action = own::title(kind, &used.action, None);
    let mut what = vec![action.to_owned(), project_name(&used.project), used.by.clone()];
    if let Some(target) = &used.target {
        what.push(tf("an {}", &[target]));
    }
    let ended = match used.ended {
        Ended::Done => t("Erledigt"),
        Ended::Failed => t("Fehlgeschlagen"),
        Ended::Unclear => t("Ausgang unklar"),
        Ended::Declined => t("Abgelehnt"),
        Ended::Unknown => t("Unbekannt"),
    };
    (what.join(" · "), format!("{when} · {ended}"))
}

/// `value` as the header `header` takes it: the key alone goes as a bearer token, as services expect it there.
pub(crate) fn key(header: &str, value: &str) -> Key {
    let (header, value) = (header.trim(), value.trim());
    let is_bare = header.eq_ignore_ascii_case("authorization") && !value.contains(' ');
    Key {
        header: header.to_owned(),
        value: if is_bare {
            format!("Bearer {value}")
        } else {
            value.to_owned()
        },
    }
}

/// What a service costs, as a sentence of the sheet that connects it; none where nobody knows.
pub(crate) fn price(cost: Cost, name: &str) -> Option<String> {
    Some(match cost {
        Cost::Free => t("Der Dienst ist kostenlos.").to_owned(),
        Cost::Account => tf("Du brauchst ein Konto bei {}.", &[name]),
        Cost::Paid => t("Der Dienst ist kostenpflichtig.").to_owned(),
        Cost::Call => t("Jeder Aufruf kostet Geld.").to_owned(),
        Cost::Unknown => return None,
    })
}

/// The variables in `text`, one `NAME=value` per line, or the line that is none.
pub(crate) fn variables(text: &str) -> Result<std::collections::BTreeMap<String, String>, Explained> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines
        .map(|line| match line.split_once('=') {
            Some((name, value)) if !name.trim().is_empty() => Ok((name.trim().to_owned(), value.trim().to_owned())),
            // Not the line itself, which may be a secret.
            _ => Err(Explained(
                t("Schreib jede Variable als NAME=Wert in eine eigene Zeile.").to_owned(),
            )),
        })
        .collect()
}

/// `line` as a program and its arguments, with quotes around those that hold spaces; none where a quote stays open.
pub(crate) fn command(line: &str) -> Option<(String, Vec<String>)> {
    let (mut words, mut word, mut quote) = (Vec::new(), None::<String>, None::<char>);
    for letter in line.chars() {
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) => word.get_or_insert_default().push(letter),
            None if letter == '"' || letter == '\'' => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            None if letter.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    let mut words = words.into_iter();
    let program = words.next().filter(|program| !program.is_empty())?;
    quote.is_none().then(|| (program, words.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(class: Class, judged: bool, setting: Setting) -> ActionView {
        ActionView {
            name: "post".into(),
            title: None,
            description: String::new(),
            class,
            judged,
            setting,
            schema: serde_json::Value::Null,
            foreign: false,
            trigger: None,
            wordless: false,
            wordings: std::collections::BTreeMap::new(),
        }
    }

    #[test]
    fn what_changes_something_is_never_offered_as_reading() {
        let writes = action(Class::Write, true, Setting::Usual);
        assert_eq!(Choice::of(&writes), [Choice::Ask, Choice::Off]);
        assert_eq!(Choice::now(&writes), Choice::Ask);
        let unknown = action(Class::Write, false, Setting::Reads);
        assert_eq!(Choice::of(&unknown).len(), 3);
        assert_eq!(Choice::now(&unknown), Choice::Read);
        let reads = action(Class::Read, true, Setting::Asks);
        assert_eq!(Choice::Read.setting(&reads), Setting::Usual);
        assert_eq!(Choice::Read.setting(&unknown), Setting::Reads);
        for choice in Choice::of(&unknown) {
            let set = action(Class::Write, false, choice.setting(&unknown));
            assert_eq!(Choice::now(&set), choice, "it shows what was picked");
        }
    }

    #[test]
    fn a_bare_key_goes_as_a_bearer_token_only_where_one_is_expected() {
        assert_eq!(key("Authorization ", " s ").value, "Bearer s");
        assert_eq!(key("authorization", "Basic s").value, "Basic s");
        assert_eq!(key("X-Api-Key", "s").value, "s");
    }

    #[test]
    fn a_command_line_keeps_what_stands_in_quotes_together() {
        let words = |line| command(line).map(|(program, args)| (program, args.join("|")));
        let read = |program: &str, args: &str| Some((program.to_owned(), args.to_owned()));
        assert_eq!(words("npx -y 'a b' \"\""), read("npx", "-y|a b|"));
        assert_eq!(words("run --name=\"a b\""), read("run", "--name=a b"));
        assert_eq!((words("  "), words("run 'a")), (None, None));
    }

    #[test]
    fn variables_stand_on_lines_of_their_own_and_a_wrong_one_is_not_repeated() {
        let read = variables("A = 1\n\nB=x=y\n").unwrap();
        assert_eq!((read["A"].as_str(), read["B"].as_str()), ("1", "x=y"));
        assert!(!variables("hunter2").unwrap_err().0.contains("hunter2"));
    }

    #[test]
    fn an_offered_service_nobody_checked_says_so() {
        let mut one = Offered {
            id: "notes".into(),
            name: "Notes".into(),
            address: "https://notes.example".into(),
            topic: Topic::Code,
            sign_in: ide_connectors::recipe::SignIn::None,
            cost: Cost::Free,
            checked: false,
        };
        assert_eq!(offered(&one), "Code · kostenlos · nicht geprüft");
        one.checked = true;
        assert_eq!(offered(&one), "Code · kostenlos");
    }

    #[test]
    fn a_search_takes_every_word_from_name_or_address() {
        assert!(matches("sen dev", "Sentry", "https://mcp.sentry.dev"));
        assert!(!matches("sen lin", "Sentry", "https://mcp.sentry.dev") && matches("", "a", "b"));
        assert_eq!(project_name(Path::new("/home/me/shop")), "shop");
    }

    #[test]
    fn a_connection_the_block_list_holds_says_so_before_anything_else() {
        let listed = |state: State, kind: Option<Held>| Listed {
            id: "a".into(),
            name: "Notes".into(),
            address: "https://notes.example".into(),
            kind: Kind::Mcp,
            recipe: Some("notes".into()),
            checked: true,
            state,
            hold: kind.map(|kind| Hold {
                kind,
                why: "Known leak".into(),
                since: None,
            }),
            projects: None,
        };
        let down = || State::Trouble("no route".into());
        for (state, kind, short, lifts) in [
            (State::Connected, None, "Verbunden", false),
            (State::Connected, Some(Held::Released), "Verbunden", false),
            (State::Connected, Some(Held::Writing), "Schreiben pausiert", true),
            (State::SignIn, Some(Held::Writing), "Anmeldung abgelaufen", true),
            (down(), Some(Held::All), "Pausiert", true),
            (down(), Some(Held::Blocked), "Gesperrt", false),
        ] {
            let listed = listed(state, kind);
            assert_eq!(
                (status(&listed).text.as_str(), can_lift(&listed)),
                (short, lifts),
                "{kind:?}"
            );
            assert_eq!(connected(&listed).lines().count(), 1 + usize::from(kind.is_some()));
        }
        let unchecked = Listed {
            checked: false,
            ..listed(State::Connected, None)
        };
        let by_nobody = Listed {
            recipe: None,
            ..unchecked.clone()
        };
        let feed = Listed {
            kind: Kind::Feed,
            ..by_nobody.clone()
        };
        assert!(connected(&unchecked).contains("nicht geprüft") && connected(&by_nobody).contains("nicht geprüft"));
        assert_ne!(super::unchecked(&unchecked), super::unchecked(&by_nobody));
        assert_eq!(super::unchecked(&feed), None);
        assert_eq!(super::unchecked(&listed(State::Connected, None)), None);
        let blocked = listed(down(), Some(Held::Blocked));
        assert!(connected(&blocked).ends_with("Known leak") && !connected(&blocked).contains("no route"));
    }
}
