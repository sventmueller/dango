use serde_json::json;

use super::*;

fn said(question: &str, answer: &str) -> Answer {
    Answer {
        question: question.into(),
        answer: answer.into(),
    }
}

fn schema() -> Value {
    json!({"message": "Deploy?", "requestedSchema": {"type": "object", "required": ["name", "count", "ok", "env"],
    "properties": {
        "name": {"type": "string", "title": "Name"},
        "count": {"type": "integer", "description": "How many?"},
        "ratio": {"type": "number", "default": 0.5},
        "ok": {"type": "boolean"},
        "env": {"type": "string", "enum": ["prod", "dev"], "enumNames": ["Production", "Development"]},
        "size": {"type": "string", "oneOf": [{"const": "s", "title": "Small"}, {"const": "l", "title": "Large"}]},
        "tags": {"type": "array", "items": {"anyOf": [{"const": "a", "title": "A, first"}, {"const": "b", "title": "B"}]}}
    }}})
}

#[test]
fn every_field_becomes_a_question_with_the_options_its_type_offers() {
    let (items, fields) = form(&schema());
    assert_eq!(items.len(), 7);
    assert_eq!(fields.len(), 7);
    assert_eq!(items[0].question, "Deploy?\n\nName");
    assert!(items[0].options.is_empty(), "a required text field is typed");
    assert_eq!(items[1].question, "How many?");
    let labels = |n: usize| items[n].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>();
    assert_eq!(labels(2), [t("Standard")], "an optional number can keep its default");
    assert_eq!(items[2].options[0].description.as_deref(), Some("0.5"));
    assert_eq!(labels(3), [t("Ja"), t("Nein")]);
    assert_eq!(labels(4), ["Production", "Development"]);
    assert_eq!(labels(5), ["Small", "Large", t("Standard")]);
    assert_eq!(labels(6), ["A, first", "B", t("Standard")]);
    assert!(items[6].multi_select);
    assert!(!items[4].multi_select);
    assert!(items.iter().zip(&fields).all(|(i, f)| i.question == f.question));
}

#[test]
fn answers_become_the_content_in_the_types_of_the_schema() {
    let (items, fields) = form(&schema());
    let q = |n: usize| items[n].question.as_str();
    let given = [
        said(q(0), "Ada"),
        said(q(1), " 3 "),
        said(q(2), t("Standard")),
        said(q(3), t("Nein")),
        said(q(4), "Development"),
        said(q(5), "l"),
        said(q(6), "A, first, B"),
    ];
    assert_eq!(
        content(&fields, &given),
        Ok(
            json!({"name": "Ada", "count": 3, "ratio": 0.5, "ok": false, "env": "dev", "size": "l", "tags": ["a", "b"]})
        )
    );
    let given = [
        said(q(0), "Ada"),
        said(q(1), "3"),
        said(q(2), "1,25"),
        said(q(3), "true"),
        said(q(4), "prod"),
        said(q(5), t("Standard")),
        said(q(6), t("Standard")),
    ];
    assert_eq!(
        content(&fields, &given),
        Ok(json!({"name": "Ada", "count": 3, "ratio": 1.25, "ok": true, "env": "prod"})),
        "optional fields without a default stay out"
    );
}

#[test]
fn an_answer_that_does_not_fit_names_its_field() {
    let (items, fields) = form(&schema());
    let q = |n: usize| items[n].question.as_str();
    let with = |n: usize, answer: &str| {
        let mut given: Vec<Answer> = ["Ada", "3", t("Standard"), t("Ja"), "prod", t("Standard"), t("Standard")]
            .iter()
            .enumerate()
            .map(|(i, a)| said(q(i), a))
            .collect();
        given[n].answer = answer.into();
        content(&fields, &given)
    };
    assert_eq!(with(1, "three"), Err("count".into()));
    assert_eq!(with(1, "2.5"), Err("count".into()), "an integer takes no fraction");
    assert_eq!(with(2, "a lot"), Err("ratio".into()));
    assert_eq!(with(2, "NaN"), Err("ratio".into()));
    assert_eq!(with(3, "perhaps"), Err("ok".into()));
    assert_eq!(with(4, "staging"), Err("env".into()));
    assert_eq!(with(6, "A, C"), Err("tags".into()));
    assert_eq!(with(0, "  "), Err("name".into()), "a required field needs a value");
    assert_eq!(
        with(0, t("Standard")),
        Ok(json!({"name": t("Standard"), "count": 3, "ratio": 0.5, "ok": true, "env": "prod"})),
        "a required field without a default offers no „Standard“"
    );
    assert_eq!(content(&fields, &[]), Err("name".into()));
}

#[test]
fn a_required_field_the_schema_does_not_describe_is_asked_in_words() {
    let (items, fields) = form(&json!({"requestedSchema": {"type": "object", "required": ["code"], "properties": {}}}));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].question, "code");
    assert!(items[0].options.is_empty());
    assert_eq!(content(&fields, &[said("code", "42")]), Ok(json!({"code": "42"})));
}

#[test]
fn the_cards_refusal_is_a_decline() {
    assert!(declined(&[said("a", DECLINED), said("b", DECLINED)]));
    assert!(!declined(&[said("a", DECLINED), said("b", "x")]));
    assert!(!declined(&[]));
}
