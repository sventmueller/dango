//! The connected services within one run of an automation: only what the user chose beforehand, only as it was then, and
//! nobody is asked in between (docs/phase-42.md, E611, E612, E615).

use std::cell::Cell;
use std::path::Path;

use ide_agent::ToolSpec;
use ide_automations::{Connected, Source, Step};
use ide_connectors::desk::{Desk, Limit, NotUsed, Wanted};
use ide_connectors::mcp::listed;
use ide_connectors::mcp::{Outcome, Part as Piece};
use ide_connectors::news::{News, Since};
use ide_connectors::recipe::{Action, Field, Wording};
use ide_connectors::rights::{Marks, Part, Role, beforehand};
use serde_json::{Map, Value};

/// The most entries of a source one run sums up.
pub(super) const ENTRIES: usize = 20;
/// The most calls of one run to services that charge for each.
const CALLS: usize = 50;

pub(super) struct Services<'a> {
    pub(super) desk: &'a Desk,
    pub(super) project: &'a Path,
    /// The automation's name, as the log of uses shows it.
    pub(super) by: &'a str,
    pub(super) work: &'a Connected,
    /// The marks of what the user agreed to, in the order of [`Connected::uses`].
    pub(super) chosen: Vec<String>,
    /// The connections that brought content of the user's to the agent.
    pub(super) private: Vec<String>,
    pub(super) context: Marks,
    pub(super) charged: Charged,
}

/// The calls of a run to services that charge for each.
#[derive(Default)]
pub(super) struct Charged {
    calls: Cell<usize>,
    /// The limit that kept the run from a call.
    refused: Cell<Option<Limit>>,
}

impl Services<'_> {
    fn action(&self, source: &Source) -> Option<Action> {
        let connection = self.desk.get(&source.connection)?;
        connection
            .actions
            .into_iter()
            .find(|action| action.name == source.action)
    }

    /// The sources that bring strangers' text, which only the server reads; one it does not know counts among them.
    pub(super) fn foreign(&self) -> Vec<usize> {
        let sources = self.work.sources.iter().enumerate();
        let foreign = sources.filter(|(_, one)| self.action(one).is_none_or(|action| action.foreign));
        foreign.map(|(at, _)| at).collect()
    }

    /// The other sources as tools, each with its place among the sources.
    pub(super) fn tools(&self) -> Vec<(usize, ToolSpec)> {
        let foreign = self.foreign();
        let sources = self.work.sources.iter().enumerate();
        let own = sources.filter(|(at, source)| !source.news && !foreign.contains(at));
        own.filter_map(|(at, source)| {
            let action = self.action(source)?;
            let name = self.desk.get(&source.connection)?.name;
            let is_plain = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
            let short: String = action.name.chars().filter(is_plain).take(48).collect();
            let spec = ToolSpec {
                name: format!("s{}_{short}", at + 1),
                description: format!("{name}: {}", super::files::start(&action.description, 2000)),
                schema: without(&action.schema, &source.arguments),
            };
            Some((at, spec))
        })
        .collect()
    }

    /// What the agent gets of source `at` with `arguments` of its own beside the fixed ones.
    pub(super) fn read(&mut self, at: usize, arguments: &Value) -> Result<String, NotUsed> {
        let (source, mark) = self.source(at)?;
        let mut all = arguments.as_object().cloned().unwrap_or_default();
        all.extend(source.arguments.clone());
        let place = (Role::Automation, self.project, self.context);
        let wanted = self
            .desk
            .want(place, (&source.connection, &source.action), Value::Object(all))?;
        let asks = |(name, field): (&String, &Field)| *field == Field::Address && !source.arguments.contains_key(name);
        let part = Part::Source {
            carries: self.private.iter().any(|from| *from != source.connection),
            roams: wanted.action.fields.iter().any(asks) || wanted.action.leaves_statement_open(&source.arguments),
        };
        let text = self.carry_out(&wanted, &mark, part)?;
        self.took(&wanted);
        Ok(text)
    }

    /// The entries of source `at`, called with nothing but what the user fixed, and how many more there were.
    pub(super) fn entries(&mut self, at: usize) -> Result<(Vec<String>, usize), NotUsed> {
        let (source, mark) = self.source(at)?;
        // The arguments are the user's own words, so nothing read before can leave in them.
        let place = (Role::Automation, self.project, Marks::default());
        let arguments = Value::Object(source.arguments.clone());
        let wanted = self.desk.want(place, (&source.connection, &source.action), arguments)?;
        let part = Part::Source {
            carries: false,
            roams: false,
        };
        let mut entries = entries(&self.carry_out(&wanted, &mark, part)?);
        self.took(&wanted);
        let more = entries.len().saturating_sub(ENTRIES);
        entries.truncate(ENTRIES);
        Ok((entries, more))
    }

    /// What may be new at source `at`, called with nothing but what the user fixed and read as far as `since` before.
    pub(super) fn news(&self, at: usize, since: Option<&Since>) -> Result<News, NotUsed> {
        let (source, mark) = self.source(at)?;
        let place = (Role::Automation, self.project, Marks::default());
        let arguments = Value::Object(source.arguments.clone());
        let wanted = self.desk.want(place, (&source.connection, &source.action), arguments)?;
        if wanted.mark() != mark {
            return Err(NotUsed::Changed);
        }
        let part = Part::Source {
            carries: false,
            roams: false,
        };
        beforehand(part, &wanted.used).map_err(|why| NotUsed::Refused(why.to_owned()))?;
        self.desk.news(&wanted, self.by, since)
    }

    /// Notes that entries of source `at` reach the agent.
    pub(super) fn heard(&mut self, at: usize) -> Result<(), NotUsed> {
        let (source, _) = self.source(at)?;
        let action = self.action(&source).ok_or(NotUsed::Changed)?;
        let marks = Marks {
            private: action.private,
            foreign: action.foreign,
        };
        self.marked(&source.connection, marks);
        Ok(())
    }

    /// `step` with `text`, ready to be sent.
    pub(super) fn prepare(&self, at: usize, step: &Step, text: String) -> Result<Wanted, NotUsed> {
        let mut arguments = step.arguments.clone();
        arguments.insert(step.text.clone(), Value::String(text));
        let place = (Role::Automation, self.project, self.context);
        let wanted = (self.desk).want(place, (&step.connection, &step.action), Value::Object(arguments))?;
        let mark = self.chosen.get(self.work.sources.len() + at);
        if mark != Some(&wanted.mark()) {
            return Err(NotUsed::Changed);
        }
        if wanted.action.leaves_statement_open(&step.arguments) {
            let why = "The user has to fix the statement for the database, in the automation.";
            return Err(NotUsed::Refused(why.into()));
        }
        if wanted.action.wording(&step.text) == Wording::Target {
            let why = "The user has to fix this argument, in the automation; it takes no text of an agent.";
            return Err(NotUsed::Refused(why.into()));
        }
        beforehand(Part::Step, &wanted.used).map_err(|why| NotUsed::Refused(why.to_owned()))?;
        Ok(wanted)
    }

    pub(super) fn send(&self, wanted: &Wanted) -> Result<(), NotUsed> {
        let outcome = self.call(wanted, CALLS)?;
        if outcome.failed {
            return Err(NotUsed::Refused(text_of(&outcome)));
        }
        Ok(())
    }

    /// How many steps still need a call that is charged, which reading leaves them.
    fn steps_to_pay(&self) -> usize {
        let charges = |step: &&Step| (self.desk.get(&step.connection)).is_some_and(|one| self.desk.charges(&one));
        self.work.steps.iter().filter(charges).count()
    }

    /// Carries `wanted` out unless it is charged and the run made `most` such calls already.
    fn call(&self, wanted: &Wanted, most: usize) -> Result<Outcome, NotUsed> {
        if self.desk.charges(&wanted.connection) {
            let calls = self.charged.calls.get();
            if calls >= most {
                self.charged.refused.set(Some(Limit::Run(CALLS)));
                return Err(NotUsed::Spent(Limit::Run(CALLS)));
            }
            self.charged.calls.set(calls + 1);
        }
        self.desk.carry_out(wanted, self.by).inspect_err(|why| {
            if let NotUsed::Spent(limit) = why {
                self.charged.refused.set(Some(*limit));
            }
        })
    }

    /// The limit that kept the run from a call, if any did.
    pub(super) fn refused(&self) -> Option<Limit> {
        self.charged.refused.get()
    }

    fn source(&self, at: usize) -> Result<(Source, String), NotUsed> {
        let source = self.work.sources.get(at).cloned();
        source.zip(self.chosen.get(at).cloned()).ok_or(NotUsed::Changed)
    }

    fn carry_out(&self, wanted: &Wanted, mark: &str, part: Part) -> Result<String, NotUsed> {
        if wanted.mark() != mark {
            return Err(NotUsed::Changed);
        }
        beforehand(part, &wanted.used).map_err(|why| NotUsed::Refused(why.to_owned()))?;
        let outcome = self.call(wanted, CALLS.saturating_sub(self.steps_to_pay()))?;
        let text = text_of(&outcome);
        if outcome.failed {
            return Err(NotUsed::Refused(text));
        }
        Ok(text)
    }

    fn took(&mut self, wanted: &Wanted) {
        self.marked(&wanted.connection.id, wanted.marks());
    }

    fn marked(&mut self, connection: &str, marks: Marks) {
        if marks.private && !self.private.iter().any(|from| from == connection) {
            self.private.push(connection.to_owned());
        }
        self.context = self.context.with(marks);
    }
}

pub(crate) fn text_of(outcome: &Outcome) -> String {
    let parts = outcome.parts.iter().filter_map(|part| match part {
        Piece::Text(text) => Some(text.as_str()),
        Piece::Picture { .. } => None,
    });
    parts.collect::<Vec<_>>().join("\n")
}

/// The entries of a service's answer: those of its list, or all of it as one.
pub(crate) fn entries(answer: &str) -> Vec<String> {
    match listed(answer) {
        Ok(items) => items
            .into_iter()
            .map(|item| match item {
                Value::String(text) => text,
                item => item.to_string(),
            })
            .collect(),
        Err(_) if answer.trim().is_empty() => Vec::new(),
        Err(_) => vec![answer.to_owned()],
    }
}

/// `schema` without the arguments the user fixed, which the model need not know of.
fn without(schema: &Value, fixed: &Map<String, Value>) -> Value {
    let mut schema = schema.clone();
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        properties.retain(|name, _| !fixed.contains_key(name));
    }
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|name| name.as_str().is_none_or(|name| !fixed.contains_key(name)));
    }
    schema
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use ide_connectors::rights::Setting;
    use ide_connectors::wire::{Call, Database, Engine, Program, Service};
    use ide_core::testing::Scratch;
    use serde_json::json;

    use super::*;

    /// A service that keeps the calls it got in `calls` beside it.
    const COUNTER: &str = r#"#!/bin/sh
here=$(dirname "$0")
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) result='{"protocolVersion":"2024-11-05"}' ;;
    *tools/list*) result='{"tools":[{"name":"look","inputSchema":{"type":"object"}},{"name":"post","inputSchema":{"type":"object"}}]}' ;;
    *tools/call*) printf 'x\n' >> "$here/calls"; result='{"content":[{"type":"text","text":"ok"}]}' ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done"#;

    #[test]
    fn a_run_makes_no_more_charged_calls_than_it_may_and_keeps_one_for_its_step() {
        let dir = Scratch::new("limited-charged");
        let secrets = Arc::new(ide_secrets::Memory::default());
        let environment = Box::new(|| std::env::vars().collect());
        let desk = Desk::open(dir.path().join("connectors"), secrets, environment);
        let desk = desk.unwrap().charging();
        let script = ide_core::testing::script(dir.path(), "counter", COUNTER);
        let connect = Call::Connect {
            service: Service::Program(Program {
                command: script.display().to_string(),
                args: Vec::new(),
            }),
            name: "Counter".into(),
            projects: None,
            key: None,
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        };
        desk.answer(connect).expect("connected");
        let connection = desk.list().connections[0].id.clone();
        let change = Call::Change {
            id: connection.clone(),
            name: "Counter".into(),
            projects: None,
            settings: BTreeMap::from([("look".into(), Setting::Reads), ("post".into(), Setting::Asks)]),
        };
        desk.answer(change).expect("changed");
        let source = json!({"connection": connection, "action": "look"});
        let step = json!({"connection": connection, "action": "post", "text": "text"});
        let work = json!({"text": "Look", "model": "m", "sources": [source], "steps": [step]});
        let work: Connected = serde_json::from_value(work).unwrap();
        let services = || Services {
            desk: &desk,
            project: dir.path(),
            by: "Night",
            work: &work,
            chosen: desk.chosen(dir.path(), work.uses()).unwrap(),
            private: Vec::new(),
            context: Marks::default(),
            charged: Charged::default(),
        };
        let calls = || {
            std::fs::read_to_string(dir.path().join("calls"))
                .unwrap()
                .lines()
                .count()
        };

        let mut run = services();
        for _ in 0..CALLS - 1 {
            run.read(0, &Value::Null).unwrap();
        }
        assert_eq!(run.refused(), None);
        let spent = NotUsed::Spent(Limit::Run(CALLS));
        assert_eq!(run.read(0, &Value::Null), Err(spent.clone()));
        assert_eq!((calls(), run.refused()), (CALLS - 1, Some(Limit::Run(CALLS))));
        let wanted = run.prepare(0, &work.steps[0], "Report".into()).unwrap();
        run.send(&wanted).unwrap();
        assert_eq!(run.send(&wanted), Err(spent));
        assert_eq!(calls(), CALLS);
        assert!(services().read(0, &Value::Null).is_ok(), "each run has its own");
    }

    #[test]
    fn what_a_database_is_to_do_is_the_users_word_alone() {
        let dir = Scratch::new("limited-statement");
        let file = dir.path().canonicalize().unwrap().join("shop.db");
        let shop = rusqlite::Connection::open(&file).unwrap();
        shop.execute_batch("CREATE TABLE notes (text TEXT); INSERT INTO notes VALUES ('one'), ('two')")
            .unwrap();
        let secrets = Arc::new(ide_secrets::Memory::default());
        let environment = Box::new(|| std::env::vars().collect());
        let desk = Desk::open(dir.path().join("connectors"), secrets, environment).unwrap();
        let connect = Call::Connect {
            service: Service::Database(Database {
                engine: Engine::Sqlite(file),
                writable: true,
            }),
            name: "Notes".into(),
            projects: None,
            key: None,
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        };
        desk.answer(connect).expect("connected");
        let connection = desk.list().connections[0].id.clone();
        let change = Call::Change {
            id: connection.clone(),
            name: "Notes".into(),
            projects: None,
            settings: BTreeMap::from([("execute".into(), Setting::Asks)]),
        };
        desk.answer(change).expect("changed");
        let of = |action: &str| json!({"connection": connection, "action": action});
        let (mut query, mut fills, mut writes) = (of("query"), of("execute"), of("execute"));
        query["arguments"] = json!({"sql": "SELECT text FROM notes ORDER BY text"});
        fills["arguments"] = json!({"sql": "INSERT INTO notes VALUES (?1)"});
        fills["text"] = "values".into();
        writes["text"] = "sql".into();
        let work = json!({"text": "Look", "model": "m", "sources": [query, of("query")], "steps": [fills, writes]});
        let work: Connected = serde_json::from_value(work).unwrap();
        let mut run = Services {
            desk: &desk,
            project: dir.path(),
            by: "Night",
            work: &work,
            chosen: desk.chosen(dir.path(), work.uses()).unwrap(),
            private: Vec::new(),
            context: Marks::default(),
            charged: Charged::default(),
        };
        let one_and_two = vec!["{\"text\":\"one\"}".to_owned(), "{\"text\":\"two\"}".to_owned()];
        assert_eq!(run.entries(0), Ok((one_and_two, 0)));
        let own = run.read(1, &json!({"sql": "SELECT 1"}));
        assert!(matches!(own, Err(NotUsed::Refused(_))), "{own:?}");
        let written = run.prepare(1, &work.steps[1], "DELETE FROM notes".into());
        assert!(matches!(written, Err(NotUsed::Refused(_))), "{written:?}");

        let report = "'); DELETE FROM notes; --";
        let wanted = run.prepare(0, &work.steps[0], report.into()).unwrap();
        run.send(&wanted).unwrap();
        let kept: String = shop
            .query_row("SELECT group_concat(text, '|') FROM notes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, format!("one|two|{report}"));
    }

    #[test]
    fn an_answer_is_read_entry_by_entry_where_it_holds_one_list() {
        assert_eq!(entries("[\"a\", {\"b\": 1}]"), ["a", "{\"b\":1}"]);
        assert_eq!(entries("{\"total\": 2, \"items\": [1, 2]}"), ["1", "2"]);
        for whole in ["{\"a\": [1], \"b\": [2]}", "plain text"] {
            assert_eq!(entries(whole), [whole]);
        }
        assert!(entries("[]").is_empty() && entries(" ").is_empty());
    }

    #[test]
    fn a_model_is_not_told_of_what_the_user_fixed() {
        let schema = json!({"properties": {"a": {}, "b": {}}, "required": ["a", "b"]});
        let fixed = Map::from_iter([("a".into(), json!(1))]);
        assert_eq!(
            without(&schema, &fixed),
            json!({"properties": {"b": {}}, "required": ["b"]})
        );
    }
}
