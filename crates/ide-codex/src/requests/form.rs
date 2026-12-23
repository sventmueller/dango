//! An MCP server's form with fields the user has to fill in: asked through the question card, one question per
//! field, and answered as the form's content in the types its schema names.

use ide_agent_core::json::{Each, read};
use ide_thread::{Answer, QuestionItem, QuestionOption};
use serde_json::{Map, Number, Value};
use splat_i18n::t;

use super::params::{Elicitation, FieldSchema, Titled};

pub(super) use ide_thread::DECLINED_ANSWER as DECLINED;

/// One value a choice field offers.
#[derive(Debug, Clone, PartialEq)]
struct Choice {
    label: String,
    value: String,
}

/// The JSON type a field's answer turns into.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Text,
    Number,
    Integer,
    Boolean,
    /// One of the values, as a string.
    One(Vec<Choice>),
    /// Some of the values, as an array of strings.
    Many(Vec<Choice>),
}

/// One field of the form, and the question that asks for it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Field {
    key: String,
    /// The text of the question, by which its answer comes back.
    question: String,
    shape: Shape,
    required: bool,
    default: Option<Value>,
}

impl Field {
    /// Whether the user may leave the field to its default or out, which the option „Standard“ offers.
    fn skippable(&self) -> bool {
        !self.required || self.default.is_some()
    }

    /// The field's value for the user's `answer`, `None` when it does not fit the field's type.
    fn value(&self, answer: &str) -> Option<Value> {
        match &self.shape {
            Shape::Text => Some(Value::from(answer)),
            Shape::Number => number(answer).map(Value::Number),
            Shape::Integer => answer.parse::<i64>().ok().map(Value::from),
            Shape::Boolean => boolean(answer).map(Value::Bool),
            Shape::One(choices) => choose(choices, answer).map(Value::from),
            Shape::Many(choices) => chosen(choices, answer).map(|v| v.into_iter().map(Value::from).collect()),
        }
    }

    fn item(&self) -> QuestionItem {
        let labels = |choices: &[Choice]| choices.iter().map(|c| c.label.clone()).collect::<Vec<_>>();
        let mut options: Vec<QuestionOption> = match &self.shape {
            Shape::One(choices) | Shape::Many(choices) => labels(choices),
            Shape::Boolean => vec![t("Ja").to_string(), t("Nein").to_string()],
            Shape::Text | Shape::Number | Shape::Integer => Vec::new(),
        }
        .into_iter()
        .map(|label| QuestionOption {
            label,
            description: None,
        })
        .collect();
        if self.skippable() {
            options.push(QuestionOption {
                label: t("Standard").to_string(),
                description: self.default.as_ref().map(shown),
            });
        }
        QuestionItem {
            header: None,
            question: self.question.clone(),
            options,
            multi_select: matches!(self.shape, Shape::Many(_)),
        }
    }
}

/// A default as the user reads it.
fn shown(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(values) => values.iter().map(shown).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn number(answer: &str) -> Option<Number> {
    let parsed = answer.parse::<f64>().ok().or_else(|| {
        // A decimal comma, as German and many other locales write it.
        (answer.matches(',').count() == 1 && !answer.contains('.'))
            .then(|| answer.replace(',', ".").parse().ok())
            .flatten()
    })?;
    Number::from_f64(parsed)
}

fn boolean(answer: &str) -> Option<bool> {
    let yes = [t("Ja"), "true", "yes", "ja"];
    let no = [t("Nein"), "false", "no", "nein"];
    if yes.iter().any(|y| y.eq_ignore_ascii_case(answer)) {
        Some(true)
    } else if no.iter().any(|n| n.eq_ignore_ascii_case(answer)) {
        Some(false)
    } else {
        None
    }
}

fn choose(choices: &[Choice], answer: &str) -> Option<String> {
    (choices.iter())
        .find(|c| c.label == answer || c.value == answer)
        .map(|c| c.value.clone())
}

/// The values of the options in `answer`, which the card joins with ", ", as are the labels' own commas.
fn chosen(choices: &[Choice], answer: &str) -> Option<Vec<String>> {
    if choices.is_empty() {
        return Some(answer.split(", ").map(str::to_string).collect());
    }
    let mut rest = answer;
    let mut values = Vec::new();
    while !rest.is_empty() {
        let (said, value) = (choices.iter())
            .flat_map(|c| [(&c.label, &c.value), (&c.value, &c.value)])
            .filter(|(said, _)| {
                rest.strip_prefix(said.as_str())
                    .is_some_and(|r| r.is_empty() || r.starts_with(", "))
            })
            .max_by_key(|(said, _)| said.len())?;
        values.push(value.clone());
        rest = rest[said.len()..].strip_prefix(", ").unwrap_or_default();
    }
    Some(values)
}

fn titled(options: &[Titled]) -> Vec<Choice> {
    (options.iter())
        .filter_map(|o| {
            let value = o.value.as_deref()?;
            let label = (o.title.as_deref()).filter(|l| !l.trim().is_empty()).unwrap_or(value);
            Some(Choice {
                label: label.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

fn listed(values: &Each<String>, names: &Each<String>) -> Vec<Choice> {
    (values.0.iter().enumerate())
        .filter_map(|(n, v)| {
            let value = v.as_deref()?;
            let label = names.0.get(n).and_then(Option::as_deref).unwrap_or(value);
            Some(Choice {
                label: label.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

fn shape(field: &FieldSchema) -> Shape {
    let one = match &field.values {
        Some(values) => listed(values, &field.enum_names),
        None => titled(&field.one_of),
    };
    if !one.is_empty() {
        return Shape::One(one);
    }
    match field.kind.as_deref() {
        Some("boolean") => Shape::Boolean,
        Some("number") => Shape::Number,
        Some("integer") => Shape::Integer,
        Some("array") => Shape::Many(match &field.items.any_of {
            Some(any) => titled(any),
            None => listed(&field.items.values, &Each::default()),
        }),
        _ => Shape::Text,
    }
}

/// The questions of the form in `params` and its fields in the same order; the first question carries the
/// server's message, and a required field the schema does not describe is asked in words.
pub(crate) fn form(params: &Value) -> (Vec<QuestionItem>, Vec<Field>) {
    let params: Elicitation = read(params);
    let schema = &params.requested_schema;
    let required: Vec<&str> = schema.required.valid().map(String::as_str).collect();
    let properties = &schema.properties;
    let undescribed_schema = FieldSchema::default();
    let described = properties.0.iter().map(|(key, field)| (key.as_str(), field));
    let undescribed = (required.iter())
        .filter(|key| properties.get(key).is_none())
        .map(|key| (*key, &undescribed_schema));
    let mut fields: Vec<Field> = described
        .chain(undescribed)
        .map(|(key, field)| Field {
            key: key.to_string(),
            question: [field.description.as_deref(), field.title.as_deref()]
                .into_iter()
                .flatten()
                .find(|t| !t.trim().is_empty())
                .unwrap_or(key)
                .to_string(),
            shape: shape(field),
            required: required.contains(&key),
            default: field.default.clone(),
        })
        .collect();
    if let (Some(first), Some(message)) = (fields.first_mut(), params.message.as_deref())
        && !message.trim().is_empty()
    {
        first.question = format!("{message}\n\n{}", first.question);
    }
    let items = fields.iter().map(Field::item).collect();
    (items, fields)
}

/// Whether `given` is the card's refusal to answer.
pub(crate) fn declined(given: &[Answer]) -> bool {
    !given.is_empty() && given.iter().all(|a| a.answer == DECLINED)
}

/// The form's content for the answers `given`, matched to the fields by their questions; a field left to
/// „Standard“ or unanswered takes its default or stays out. Fails with the key of a field whose answer does not
/// fit its type or that is required and has no value.
pub(crate) fn content(fields: &[Field], given: &[Answer]) -> Result<Value, String> {
    let questions: Vec<&str> = fields.iter().map(|f| f.question.as_str()).collect();
    let mut content = Map::new();
    for (field, answer) in fields.iter().zip(super::matched(&questions, given)) {
        let answer = answer.map(|a| a.answer.trim()).filter(|a| !a.is_empty());
        let value = match answer {
            Some(a) if !(field.skippable() && a == t("Standard")) => {
                Some(field.value(a).ok_or_else(|| field.key.clone())?)
            }
            _ => field.default.clone(),
        };
        match value {
            Some(value) => {
                content.insert(field.key.clone(), value);
            }
            None if field.required => return Err(field.key.clone()),
            None => {}
        }
    }
    Ok(Value::Object(content))
}

#[cfg(test)]
mod tests;
