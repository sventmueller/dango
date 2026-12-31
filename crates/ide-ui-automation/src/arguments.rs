//! The arguments of a service's action as the user fixes them: a plain field for a text, a number, one of a few
//! values or a list of texts, and JSON for everything else, read from the action's JSON schema.

use std::collections::BTreeMap;

use ide_connectors::recipe::Wording;
use ide_core::explain::Explained;
use serde_json::{Map, Number, Value};
use splat_i18n::{t, tf};

/// What an argument takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    Text,
    /// A statement such as one in SQL, over several lines; only the user writes it unless it is `open` to the agent.
    Statement {
        open: bool,
    },
    Number {
        whole: bool,
    },
    /// One of these values.
    Choice(Vec<Value>),
    /// Texts, only these where there are any here.
    List(Vec<String>),
    /// Anything else, one of these types of JSON where the schema names them.
    Json(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    pub about: String,
    pub required: bool,
    pub shape: Shape,
}

/// What the user put into the field of an argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Text(String),
    /// The value at this place of a [`Shape::Choice`]; none for none of them.
    Picked(Option<usize>),
    /// The entries of a [`Shape::List`].
    Entries(Vec<String>),
}

/// The types `schema` allows beside null.
fn types(schema: &Value) -> Vec<String> {
    let named = |value: &Value| value.as_str().filter(|name| *name != "null").map(str::to_owned);
    match schema.get("type") {
        Some(Value::Array(types)) => types.iter().filter_map(named).collect(),
        Some(one) => named(one).into_iter().collect(),
        None => Vec::new(),
    }
}

fn shape(schema: &Value) -> Shape {
    let scalar = |value: &&Value| value.is_string() || value.is_number() || value.is_boolean();
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let known: Vec<Value> = values.iter().filter(scalar).cloned().collect();
        let nulls = values.iter().filter(|value| value.is_null()).count();
        if !known.is_empty() && known.len() + nulls == values.len() {
            return Shape::Choice(known);
        }
    }
    for either in ["anyOf", "oneOf"] {
        let Some(ways) = schema.get(either).and_then(Value::as_array) else {
            continue;
        };
        let is_null = |way: &&Value| way.get("type").and_then(Value::as_str) == Some("null");
        let mut ways = ways.iter().filter(|way| !is_null(way));
        return match (ways.next(), ways.next()) {
            (Some(only), None) => shape(only),
            _ => Shape::Json(Vec::new()),
        };
    }
    let types = types(schema);
    match types.as_slice() {
        [one] => match one.as_str() {
            "string" => Shape::Text,
            "integer" => Shape::Number { whole: true },
            "number" => Shape::Number { whole: false },
            "boolean" => Shape::Choice(vec![Value::Bool(true), Value::Bool(false)]),
            "array" => list(schema).unwrap_or(Shape::Json(types)),
            _ => Shape::Json(types),
        },
        _ => Shape::Json(types),
    }
}

/// The shape of an array whose entries `schema` says to be texts.
fn list(schema: &Value) -> Option<Shape> {
    match shape(schema.get("items")?) {
        Shape::Text => Some(Shape::List(Vec::new())),
        Shape::Choice(values) => {
            let known: Option<Vec<String>> = values.iter().map(|value| value.as_str().map(str::to_owned)).collect();
            known.map(Shape::List)
        }
        _ => None,
    }
}

/// The entries of `value`, an array of texts that a list of entries shows as they are.
fn entries(value: &Value) -> Option<Vec<String>> {
    let entry = |value: &Value| {
        let text = value.as_str()?;
        (!text.is_empty() && text.trim() == text).then(|| text.to_owned())
    };
    let entries: Option<Vec<String>> = value.as_array()?.iter().map(entry).collect();
    entries.filter(|entries| !entries.is_empty())
}

fn fits(shape: &Shape, value: &Value) -> bool {
    match shape {
        // An empty text cannot be told from an empty field.
        Shape::Text | Shape::Statement { .. } => value.as_str().is_some_and(|text| !text.is_empty()),
        Shape::Number { whole } => value.is_i64() || value.is_u64() || (!whole && value.is_number()),
        Shape::Choice(values) => values.contains(value),
        Shape::List(known) => {
            entries(value).is_some_and(|entries| known.is_empty() || entries.iter().all(|entry| known.contains(entry)))
        }
        Shape::Json(types) => types.is_empty() || types.iter().any(|name| is_of(value, name)),
    }
}

fn is_of(value: &Value, name: &str) -> bool {
    match name {
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    }
}

/// The arguments an action with `schema` takes, the required ones first; what `kept` holds beyond them stays to be
/// seen, as nothing the user fixed may vanish unnoticed. `statement` names the one that holds a statement, and whether
/// the agent may write it.
pub fn arguments(schema: &Value, kept: &Map<String, Value>, statement: Option<(&str, bool)>) -> Vec<Argument> {
    let required = |name: &str| {
        let names = schema.get("required").and_then(Value::as_array);
        names.is_some_and(|names| names.iter().any(|one| one.as_str() == Some(name)))
    };
    let known = schema.get("properties").and_then(Value::as_object);
    let mut all: Vec<Argument> = known
        .into_iter()
        .flatten()
        .map(|(name, schema)| {
            let open = statement.filter(|(one, _)| one == name).map(|(_, open)| open);
            let own = open.map_or_else(|| shape(schema), |open| Shape::Statement { open });
            let is_odd = kept.get(name).is_some_and(|value| !fits(&own, value));
            let about = match schema.get("description").and_then(Value::as_str) {
                _ if open == Some(true) => t("Bleibt sie leer, schreibt der Agent sie selbst."),
                _ if open.is_some() => t("Der Agent kann sie nicht ändern."),
                about => about.unwrap_or_default().trim(),
            };
            Argument {
                name: name.clone(),
                about: about.to_owned(),
                required: open == Some(false) || required(name),
                shape: if is_odd { Shape::Json(Vec::new()) } else { own },
            }
        })
        .collect();
    all.sort_by_key(|argument| !argument.required);
    let gone = kept
        .keys()
        .filter(|name| known.is_none_or(|known| !known.contains_key(*name)));
    all.extend(gone.map(|name| Argument {
        name: name.clone(),
        about: t("Diese Angabe kennt der Dienst nicht.").to_owned(),
        required: false,
        shape: Shape::Json(Vec::new()),
    }));
    all
}

/// `value` as the user reads it.
pub fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => t("Ja").to_owned(),
        Value::Bool(false) => t("Nein").to_owned(),
        // An entry with a comma of its own would read as two.
        other => match entries(other).filter(|entries| !entries.iter().any(|entry| entry.contains(','))) {
            Some(entries) => entries.join(", "),
            None => other.to_string(),
        },
    }
}

/// How JSON of one of `types` looks.
fn example(types: &[String]) -> &'static str {
    match types.first().map(String::as_str) {
        Some("array") => r#"["a", "b"]"#,
        Some("object") => r#"{"a": "b"}"#,
        Some("integer" | "number") => "5",
        Some("boolean") => "true",
        _ => r#""a""#,
    }
}

/// What the user calls an argument that holds a statement.
pub fn statement_title() -> &'static str {
    t("SQL-Anweisung")
}

/// Why an action that takes a statement does not go without one.
pub fn unstated_words() -> &'static str {
    t("Leg die SQL-Anweisung fest. In einer Automation darf der Agent sie nicht selbst schreiben.")
}

impl Argument {
    pub fn title(&self) -> &str {
        match self.shape {
            Shape::Statement { .. } => statement_title(),
            _ => &self.name,
        }
    }

    /// Whether the action goes without it neither here nor in a run; `whole` where nobody adds what is missing.
    pub fn is_needed(&self, whole: bool) -> bool {
        self.shape == Shape::Statement { open: false } || (whole && self.required)
    }

    /// What is said where it is needed and missing.
    pub fn missing(&self) -> String {
        match self.shape {
            Shape::Statement { open: false } => unstated_words().to_owned(),
            _ => tf("„{}“ fehlt noch.", &[self.title()]),
        }
    }

    /// How the field of the argument stands where `value` is fixed.
    pub fn typed(&self, value: Option<&Value>) -> Typed {
        match &self.shape {
            Shape::Choice(values) => Typed::Picked(value.and_then(|value| values.iter().position(|one| one == value))),
            Shape::List(_) => Typed::Entries(value.and_then(entries).unwrap_or_default()),
            Shape::Text | Shape::Statement { .. } => {
                Typed::Text(value.and_then(Value::as_str).unwrap_or_default().to_owned())
            }
            Shape::Number { .. } | Shape::Json(_) => Typed::Text(value.map(Value::to_string).unwrap_or_default()),
        }
    }

    /// The value the user fixed; none where they left the argument open.
    fn read(&self, typed: &Typed) -> Result<Option<Value>, Explained> {
        let text = match (typed, &self.shape) {
            (Typed::Picked(at), Shape::Choice(values)) => return Ok(at.and_then(|at| values.get(at).cloned())),
            (Typed::Entries(typed), Shape::List(known)) => return self.list(typed, known),
            (Typed::Picked(_) | Typed::Entries(_), _) => return Ok(None),
            (Typed::Text(text), _) => text,
        };
        if text.trim().is_empty() {
            return Ok(None);
        }
        match &self.shape {
            Shape::Text | Shape::Statement { .. } | Shape::Choice(_) | Shape::List(_) => {
                Ok(Some(Value::String(text.clone())))
            }
            Shape::Number { whole } => number(text.trim(), *whole).map(Some).ok_or_else(|| {
                Explained(if *whole {
                    tf("„{}“ ist eine ganze Zahl.", &[&self.name])
                } else {
                    tf("„{}“ ist eine Zahl.", &[&self.name])
                })
            }),
            Shape::Json(types) => match serde_json::from_str::<Value>(text) {
                Ok(value) if fits(&self.shape, &value) => Ok(Some(value)),
                _ => Err(Explained(tf(
                    "„{}“ lässt sich so nicht lesen. Hier steht JSON, zum Beispiel: {}",
                    &[&self.name, example(types)],
                ))),
            },
        }
    }

    fn list(&self, typed: &[String], known: &[String]) -> Result<Option<Value>, Explained> {
        let entries = typed.iter().map(|entry| entry.trim()).filter(|entry| !entry.is_empty());
        let entries: Vec<&str> = entries.collect();
        let is_known = |entry: &&str| known.iter().any(|one| one == entry);
        if !known.is_empty() && !entries.iter().all(is_known) {
            return Err(Explained(tf(
                "„{}“ nimmt nur diese Einträge: {}",
                &[&self.name, &known.join(", ")],
            )));
        }
        Ok((!entries.is_empty()).then(|| entries.into()))
    }
}

fn number(text: &str, whole: bool) -> Option<Value> {
    if let Ok(number) = text.parse::<i64>() {
        return Some(number.into());
    }
    if whole {
        return None;
    }
    let number = text.replace(',', ".").parse().ok()?;
    Number::from_f64(number).map(Value::Number)
}

/// The values of `arguments` as typed, without `left_out`, which the run fills; `whole` where nobody adds what is
/// missing. Or the name of the first argument that is wrong, and why.
pub fn fixed(
    arguments: &[Argument],
    typed: &[Typed],
    left_out: Option<&str>,
    whole: bool,
) -> Result<Map<String, Value>, (String, Explained)> {
    let mut values = Map::new();
    for (argument, typed) in arguments.iter().zip(typed) {
        if left_out == Some(&argument.name) {
            continue;
        }
        let failed = |why| (argument.name.clone(), why);
        match argument.read(typed).map_err(failed)? {
            Some(value) => {
                values.insert(argument.name.clone(), value);
            }
            None if argument.is_needed(whole) => return Err(failed(Explained(argument.missing()))),
            None => {}
        }
    }
    Ok(values)
}

/// Whether the text of a run may go into the argument `name`, as `wordings` judges those of its action.
pub fn wording(wordings: &BTreeMap<String, Wording>, name: &str) -> Wording {
    wordings.get(name).copied().unwrap_or(Wording::Unjudged)
}

/// The arguments of a writing action that can take the text of a run, what a recipe marks as content first and then
/// those that take nothing else.
pub fn texts<'a>(arguments: &'a [Argument], wordings: &BTreeMap<String, Wording>) -> Vec<&'a str> {
    let is_among = |shape: &Shape| matches!(shape, Shape::Json(types) if types.iter().any(|one| one == "string"));
    let alone = arguments.iter().filter(|argument| argument.shape == Shape::Text);
    let among = arguments.iter().filter(|argument| is_among(&argument.shape));
    let mut names: Vec<&str> = alone.chain(among).map(|argument| argument.name.as_str()).collect();
    names.retain(|name| wording(wordings, name) != Wording::Target);
    names.sort_by_key(|name| wording(wordings, name) != Wording::Content);
    names
}

/// The one of `texts` a run's text most likely belongs in.
pub fn likely_text<'a>(arguments: &'a [Argument], wordings: &BTreeMap<String, Wording>) -> Option<&'a str> {
    const USUAL: [&str; 7] = [
        "body",
        "text",
        "message",
        "content",
        "comment",
        "description",
        "markdown",
    ];
    let mut texts = texts(arguments, wordings);
    let is_content = |name: &&str| wording(wordings, name) == Wording::Content;
    if texts.iter().any(is_content) {
        texts.retain(is_content);
    }
    let usual = USUAL
        .iter()
        .find_map(|usual| texts.iter().find(|name| **name == *usual));
    usual.or(texts.first()).copied()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "required": ["project", "body"],
            "properties": {
                "body": {"type": "string", "description": " What to say "},
                "kinds": {"type": "array", "items": {"enum": ["bug", "idea"]}},
                "labels": {"type": "array"},
                "limit": {"anyOf": [{"type": "integer"}, {"type": "null"}]},
                "project": {"type": ["string", "null"]},
                "state": {"enum": ["open", "closed", null]},
                "tags": {"type": ["array", "null"], "items": {"type": "string"}},
                "urgent": {"type": "boolean"},
                "weight": {"type": "number"},
                "who": {"oneOf": [{"type": "string"}, {"type": "integer"}]},
            },
        })
    }

    fn of(name: &str, kept: &Map<String, Value>) -> Argument {
        let all = arguments(&schema(), kept, None);
        all.into_iter().find(|argument| argument.name == name).expect("there")
    }

    fn text(words: &str) -> Typed {
        Typed::Text(words.into())
    }

    #[test]
    fn simple_arguments_get_a_field_of_their_own_and_the_required_ones_stand_first() {
        let all = arguments(&schema(), &Map::new(), None);
        let shapes: Vec<(&str, bool, &Shape)> = (all.iter())
            .map(|argument| (argument.name.as_str(), argument.required, &argument.shape))
            .collect();
        let choice = |values: &[Value]| Shape::Choice(values.to_vec());
        assert_eq!(
            shapes,
            [
                ("body", true, &Shape::Text),
                ("project", true, &Shape::Text),
                ("kinds", false, &Shape::List(vec!["bug".into(), "idea".into()])),
                ("labels", false, &Shape::Json(vec!["array".into()])),
                ("limit", false, &Shape::Number { whole: true }),
                ("state", false, &choice(&[json!("open"), json!("closed")])),
                ("tags", false, &Shape::List(Vec::new())),
                ("urgent", false, &choice(&[json!(true), json!(false)])),
                ("weight", false, &Shape::Number { whole: false }),
                ("who", false, &Shape::Json(Vec::new())),
            ]
        );
        assert_eq!(all[0].about, "What to say");
        assert!(arguments(&Value::Null, &Map::new(), None).is_empty());
    }

    #[test]
    fn what_was_fixed_comes_back_as_it_was_even_where_the_schema_changed() {
        let kept = json!({"project": "shop", "limit": "many", "urgent": false, "weight": 1.5, "gone": [1], "who": 7,
            "tags": ["a", "b, c"], "kinds": ["other"]});
        let kept = kept.as_object().expect("an object");
        let all = arguments(&schema(), kept, None);
        assert_eq!(of("limit", kept).shape, Shape::Json(Vec::new()));
        assert_eq!(of("kinds", kept).shape, Shape::Json(Vec::new()));
        assert_eq!(all.last().expect("some").name, "gone");
        let typed: Vec<Typed> = (all.iter())
            .map(|argument| argument.typed(kept.get(&argument.name)))
            .collect();
        assert_eq!(fixed(&all, &typed, Some("body"), true).as_ref(), Ok(kept));
    }

    #[test]
    fn what_is_missing_or_wrong_is_said_with_its_name() {
        let read = |name: &str, words: &str| {
            let argument = of(name, &Map::new());
            fixed(&[argument], &[text(words)], None, true)
        };
        assert_eq!(read("project", " ").unwrap_err().0, "project");
        assert!(read("limit", "1.5").unwrap_err().1.0.contains("ganze Zahl"));
        assert_eq!(read("weight", "1,5").expect("a number")["weight"], json!(1.5));
        for wrong in ["[1", "{}", "daily"] {
            let why = read("labels", wrong).unwrap_err().1.0;
            assert!(why.contains(r#"["a", "b"]"#) && !why.contains("line 1"), "{why}");
        }
        assert_eq!(read("labels", "[1]").expect("a list")["labels"], json!([1]));
        let project = [of("project", &Map::new())];
        assert_eq!(fixed(&project, &[text("")], None, false), Ok(Map::new()));
        assert_eq!(fixed(&project, &[text("")], Some("project"), true), Ok(Map::new()));
    }

    #[test]
    fn a_list_of_texts_is_typed_as_entries_and_takes_only_what_the_service_knows() {
        let read = |name: &str, typed: &[&str]| {
            let typed = typed.iter().map(|entry| (*entry).to_owned()).collect();
            fixed(&[of(name, &Map::new())], &[Typed::Entries(typed)], None, false)
        };
        assert_eq!(
            read("tags", &[" daily ", "", "b"]).expect("a list")["tags"],
            json!(["daily", "b"])
        );
        assert_eq!(read("tags", &[" "]), Ok(Map::new()));
        assert_eq!(read("kinds", &["bug"]).expect("a list")["kinds"], json!(["bug"]));
        assert!(read("kinds", &["bug", "x"]).unwrap_err().1.0.contains("bug, idea"));
        assert_eq!(plain(&json!(["a", "b"])), "a, b");
        assert_eq!(plain(&json!(["a, b"])), r#"["a, b"]"#);
        assert_eq!(plain(&json!([])), "[]");
    }

    #[test]
    fn the_text_of_a_run_goes_where_services_expect_one() {
        let all = arguments(&schema(), &Map::new(), None);
        let unjudged = BTreeMap::new();
        assert_eq!(texts(&all, &unjudged), ["body", "project"]);
        assert_eq!(likely_text(&all, &unjudged), Some("body"));
        assert_eq!(likely_text(&all[1..], &unjudged), Some("project"));
        assert_eq!(likely_text(&[], &unjudged), None);
    }

    #[test]
    fn a_field_that_names_a_target_is_not_offered_and_content_comes_first() {
        let all = arguments(&schema(), &Map::new(), None);
        let target = BTreeMap::from([("body".to_owned(), Wording::Target)]);
        assert_eq!(
            (texts(&all, &target), likely_text(&all, &target)),
            (vec!["project"], Some("project"))
        );
        let content = BTreeMap::from([("project".to_owned(), Wording::Content)]);
        assert_eq!(texts(&all, &content), ["project", "body"]);
        assert_eq!(likely_text(&all, &content), Some("project"));
    }

    #[test]
    fn a_statement_is_the_users_alone_and_the_text_of_a_run_goes_into_its_values() {
        let schema = json!({
            "required": ["sql"],
            "properties": {"sql": {"type": "string"}, "values": {"type": ["array", "string"]}},
        });
        let all = arguments(&schema, &Map::new(), Some(("sql", false)));
        assert_eq!(
            (&all[0].shape, all[0].required),
            (&Shape::Statement { open: false }, true)
        );
        assert_ne!(all[0].title(), "sql");
        assert_eq!(
            (texts(&all, &BTreeMap::new()), likely_text(&all, &BTreeMap::new())),
            (vec!["values"], Some("values"))
        );
        let read = |words: &str| fixed(&all, &[text(words), text("")], Some("values"), false);
        assert_eq!(
            read(" ").unwrap_err(),
            ("sql".into(), Explained(unstated_words().into()))
        );
        let words = "SELECT *\nFROM a";
        assert_eq!(read(words).expect("a statement")["sql"], json!(words));
        let kept = json!({"sql": 5});
        let odd = arguments(&schema, kept.as_object().expect("an object"), Some(("sql", false)));
        assert_eq!(odd[0].shape, Shape::Json(Vec::new()));
    }

    #[test]
    fn a_statement_open_to_the_agent_is_needed_only_where_nobody_adds_what_is_missing() {
        let schema = json!({"required": ["sql"], "properties": {"sql": {"type": "string"}}});
        let all = arguments(&schema, &Map::new(), Some(("sql", true)));
        assert!(!all[0].is_needed(false) && all[0].is_needed(true));
        assert_eq!(fixed(&all, &[text(" ")], None, false), Ok(Map::new()));
        assert!(all[0].missing().contains(statement_title()));
    }
}
