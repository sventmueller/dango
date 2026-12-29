//! Whether the arguments of a call are what an action's JSON Schema asks for, checked before anything is sent. What
//! this does not know of a schema it lets pass, as the service checks for itself.

use std::cell::Cell;
use std::fmt;

use serde_json::Value;

/// How deep a schema is followed, which also ends one that refers to itself.
const DEEPEST: usize = 32;
/// How many steps one check takes at most, as alternatives that refer to each other double with every level.
const STEPS: usize = 500_000;

/// What is wrong with the arguments at one place, in English for the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misfit {
    pub place: String,
    pub wrong: Wrong,
}

/// How a value misses what its schema asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    TooDeep,
    /// Nobody can tell within a sensible time.
    TooMuch,
    NotAllowed,
    NoneOfTheForms,
    /// The types it may have.
    Type(String),
    /// The only value it may have.
    Fixed(String),
    /// The values it may have.
    NotListed(String),
    /// The bounds it breaks.
    Bounds(String),
    /// The field it lacks.
    Lacks(String),
    Unknown,
}

impl Wrong {
    fn at(self, place: &str) -> Misfit {
        Misfit {
            place: place.to_owned(),
            wrong: self,
        }
    }
}

impl fmt::Display for Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let place = &self.place;
        match &self.wrong {
            Wrong::TooDeep => write!(f, "{place} is nested too deeply"),
            Wrong::TooMuch => write!(
                f,
                "{place} cannot be checked, as the action describes them in too many ways"
            ),
            Wrong::NotAllowed => write!(f, "{place} is not allowed"),
            Wrong::NoneOfTheForms => write!(f, "{place} fits none of the forms the action takes"),
            Wrong::Type(types) => write!(f, "{place} has to be of type {types}"),
            Wrong::Fixed(only) => write!(f, "{place} has to be {only}"),
            Wrong::NotListed(allowed) => write!(f, "{place} has to be one of {allowed}"),
            Wrong::Bounds(bounds) => write!(f, "{place} breaks {bounds}"),
            Wrong::Lacks(name) => write!(f, "{place} lacks `{name}`"),
            Wrong::Unknown => write!(f, "{place} is no argument of this action"),
        }
    }
}

impl std::error::Error for Misfit {}

/// Checks `value` against `schema`.
pub fn check(schema: &Value, value: &Value) -> Result<(), Misfit> {
    let budget = Budget(Cell::new(STEPS));
    let checked = at((schema, &budget), schema, value, "arguments", 0);
    // An alternative that was given up counts as one that does not fit, so the end alone tells.
    if budget.0.get() == 0 {
        return Err(Wrong::TooMuch.at("arguments"));
    }
    checked
}

/// The steps a check has left.
struct Budget(Cell<usize>);

impl Budget {
    fn spend(&self, steps: usize, path: &str) -> Result<(), Misfit> {
        self.0.set(self.0.get().saturating_sub(steps));
        if self.0.get() == 0 {
            return Err(Wrong::TooMuch.at(path));
        }
        Ok(())
    }
}

fn at(whole: (&Value, &Budget), schema: &Value, value: &Value, path: &str, depth: usize) -> Result<(), Misfit> {
    let (root, budget) = whole;
    let listed = |name: &str| schema.get(name).and_then(Value::as_array).map_or(0, Vec::len);
    let fields = value.as_object().map_or(0, serde_json::Map::len);
    budget.spend(1 + listed("required") + listed("enum") + fields, path)?;
    if depth > DEEPEST {
        return Err(Wrong::TooDeep.at(path));
    }
    if schema == &Value::Bool(false) {
        return Err(Wrong::NotAllowed.at(path));
    }
    if let Some(name) = schema.get("$ref").and_then(Value::as_str) {
        // Only what stands in the schema itself is followed, never an address.
        let inner = name.strip_prefix('#').and_then(|pointer| root.pointer(pointer));
        return inner.map_or(Ok(()), |inner| at(whole, inner, value, path, depth + 1));
    }
    kind(schema, value, path)?;
    fixed(schema, value, path)?;
    size(schema, value, path)?;
    let inner = |schema: &Value, value: &Value, path: &str| at(whole, schema, value, path, depth + 1);
    if let Some(fields) = value.as_object() {
        object(schema, fields, path, &inner)?;
    }
    if let (Some(items), Some(schema)) = (value.as_array(), schema.get("items")) {
        for (index, item) in items.iter().enumerate() {
            inner(schema, item, &format!("{path}[{index}]"))?;
        }
    }
    for all in list(schema, "allOf") {
        inner(all, value, path)?;
    }
    for either in ["anyOf", "oneOf"] {
        let mut found = list(schema, either).map(|schema| inner(schema, value, path)).peekable();
        if found.peek().is_some() && !found.any(|checked| checked.is_ok()) {
            return Err(Wrong::NoneOfTheForms.at(path));
        }
    }
    Ok(())
}

fn list<'a>(schema: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    schema.get(name).and_then(Value::as_array).into_iter().flatten()
}

fn kind(schema: &Value, value: &Value, path: &str) -> Result<(), Misfit> {
    let fits = |kind: &str| match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.as_f64().is_some_and(|number| number.fract() == 0.0),
        _ => true,
    };
    let wanted: Vec<&str> = match schema.get("type") {
        Some(Value::String(kind)) => vec![kind],
        Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).collect(),
        _ => return Ok(()),
    };
    if wanted.iter().any(|kind| fits(kind)) {
        Ok(())
    } else {
        Err(Wrong::Type(wanted.join(" or ")).at(path))
    }
}

fn fixed(schema: &Value, value: &Value, path: &str) -> Result<(), Misfit> {
    if schema.get("const").is_some_and(|only| only != value) {
        return Err(Wrong::Fixed(schema["const"].to_string()).at(path));
    }
    match schema.get("enum").and_then(Value::as_array) {
        Some(allowed) if !allowed.contains(value) => {
            let allowed: Vec<String> = allowed.iter().take(30).map(Value::to_string).collect();
            Err(Wrong::NotListed(allowed.join(", ")).at(path))
        }
        _ => Ok(()),
    }
}

fn size(schema: &Value, value: &Value, path: &str) -> Result<(), Misfit> {
    let (names, size) = match value {
        Value::String(text) => (("minLength", "maxLength"), text.chars().count() as f64),
        Value::Array(items) => (("minItems", "maxItems"), items.len() as f64),
        Value::Number(number) => (("minimum", "maximum"), number.as_f64().unwrap_or_default()),
        _ => return Ok(()),
    };
    let limit = |name: &str| schema.get(name).and_then(Value::as_f64);
    if limit(names.0).is_some_and(|least| size < least) || limit(names.1).is_some_and(|most| size > most) {
        let bound = |name: &str| limit(name).map(|limit| format!("{name} {limit}"));
        let bounds: Vec<String> = [names.0, names.1].into_iter().filter_map(bound).collect();
        return Err(Wrong::Bounds(bounds.join(", ")).at(path));
    }
    Ok(())
}

fn object(
    schema: &Value,
    fields: &serde_json::Map<String, Value>,
    path: &str,
    inner: &dyn Fn(&Value, &Value, &str) -> Result<(), Misfit>,
) -> Result<(), Misfit> {
    for name in list(schema, "required").filter_map(Value::as_str) {
        if !fields.contains_key(name) {
            return Err(Wrong::Lacks(name.to_owned()).at(path));
        }
    }
    let known = schema.get("properties").and_then(Value::as_object);
    let more = schema.get("additionalProperties");
    let patterns = schema.get("patternProperties").is_some();
    for (name, value) in fields {
        let path = format!("{path}.{name}");
        match (known.and_then(|known| known.get(name)), more) {
            (Some(schema), _) => inner(schema, value, &path)?,
            (None, Some(Value::Bool(false))) if !patterns => {
                return Err(Wrong::Unknown.at(&path));
            }
            (None, Some(schema @ Value::Object(_))) if !patterns => inner(schema, value, &path)?,
            (None, _) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn arguments_are_checked_as_deep_as_the_schema_goes() {
        let schema = json!({
            "type": "object",
            "required": ["query"],
            "additionalProperties": false,
            "properties": {
                "query": {"type": "string", "minLength": 1},
                "limit": {"type": ["integer", "null"], "maximum": 100},
                "state": {"enum": ["open", "closed"]},
                "labels": {"type": "array", "items": {"$ref": "#/$defs/label"}},
                "who": {"anyOf": [{"type": "string"}, {"type": "object", "required": ["id"]}]},
            },
            "$defs": {"label": {"type": "string"}},
        });
        for good in [
            json!({"query": "x"}),
            json!({"query": "x", "limit": 5.0, "state": "open", "labels": ["a"], "who": {"id": 1}}),
            json!({"query": "x", "limit": null}),
        ] {
            assert_eq!(check(&schema, &good), Ok(()), "{good}");
        }
        for (wrong, place) in [
            (json!([]), "arguments has to be"),
            (json!({}), "lacks `query`"),
            (json!({"query": ""}), "arguments.query breaks minLength 1"),
            (json!({"query": "x", "limit": 101}), "arguments.limit breaks"),
            (json!({"query": "x", "state": "new"}), "one of \"open\", \"closed\""),
            (json!({"query": "x", "labels": ["a", 1]}), "arguments.labels[1]"),
            (json!({"query": "x", "who": {}}), "arguments.who fits none"),
            (json!({"query": "x", "extra": 1}), "arguments.extra is no argument"),
        ] {
            let why = check(&schema, &wrong).unwrap_err().to_string();
            assert!(why.contains(place), "{why}");
        }
    }

    #[test]
    fn a_schema_that_branches_into_itself_is_given_up() {
        let again = json!({"$ref": "#/$defs/loop"});
        let defs = json!({"loop": {"anyOf": [again, again, again]}});
        let schema = json!({"$ref": "#/$defs/loop", "$defs": defs});
        assert_eq!(check(&schema, &json!({})).unwrap_err().wrong, Wrong::TooMuch);
        let lax = json!({"anyOf": [again, {"type": "object"}], "$defs": defs});
        assert_eq!(check(&lax, &json!({})).unwrap_err().wrong, Wrong::TooMuch);

        let row = json!({"id": 1, "name": "x"});
        let rows =
            json!({"items": {"type": "object", "properties": {"id": {"type": "integer"}, "name": {"type": "string"}}}});
        assert_eq!(check(&rows, &Value::Array(vec![row; 10_000])), Ok(()));
    }

    #[test]
    fn a_schema_that_refers_to_itself_ends() {
        let schema = json!({"$ref": "#"});
        assert!(check(&schema, &json!({})).is_err());
        assert_eq!(check(&json!({"$ref": "https://a.example/s"}), &json!(1)), Ok(()));
    }
}
