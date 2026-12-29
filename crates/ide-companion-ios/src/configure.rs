//! What the voice's `configure_session` changes in a thread: the model and effort it names, matched against what the
//! thread offers. The permission mode it only tells (E401, E633).

use ide_companion::{Action, Setting, ThreadView};
use serde_json::{Value, json};

/// The model and effort a call of `configure_session` names, each by id or label.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
}

/// The command that carries out `wanted` on thread `session` as `view` shows it, or what the thread offers when it
/// names nothing or something not offered.
pub(crate) fn configured(view: &ThreadView, session: String, wanted: &Wanted) -> Result<Action, Value> {
    let find = |wanted: &Option<String>, offered: &[Setting]| {
        let wanted = wanted.as_deref()?;
        offered
            .iter()
            .find(|s| s.id == wanted || s.label.eq_ignore_ascii_case(wanted))
            .map(|s| s.id.clone())
    };
    let (model, effort) = (find(&wanted.model, &view.models), find(&wanted.effort, &view.efforts));
    let unknown = wanted.model.is_some() != model.is_some() || wanted.effort.is_some() != effort.is_some();
    if unknown || (model.is_none() && effort.is_none()) {
        return Err(offered(view, unknown));
    }
    Ok(Action::Configure { session, model, effort })
}

/// What thread `view` runs with and offers, with an error when what was asked for is `unknown`.
fn offered(view: &ThreadView, unknown: bool) -> Value {
    let settings =
        |all: &[Setting]| -> Vec<Value> { all.iter().map(|s| json!({"id": s.id, "label": s.label})).collect() };
    let running = view.modes.iter().filter(|m| m.checked);
    let running: Vec<&str> = running.map(|m| m.label.as_str()).collect();
    json!({
        "error": if unknown { Some("not offered") } else { None },
        "model": view.model.as_ref().map(|s| &s.label),
        "effort": view.effort.as_ref().map(|s| &s.label),
        "mode": running,
        "models": settings(&view.models),
        "efforts": settings(&view.efforts),
    })
}

#[cfg(test)]
mod tests {
    use ide_companion::ModeChoice;

    use super::*;

    fn thread() -> ThreadView {
        ThreadView {
            session: "s".into(),
            models: vec![Setting {
                id: "opus".into(),
                label: "Opus".into(),
            }],
            modes: vec![ModeChoice {
                id: "default".into(),
                label: "Manual".into(),
                symbol: None,
                section: 0,
                checked: true,
                enabled: true,
            }],
            ..ThreadView::default()
        }
    }

    fn model(name: &str) -> Wanted {
        Wanted {
            model: Some(name.into()),
            effort: None,
        }
    }

    #[test]
    fn a_model_is_named_by_id_or_label() {
        for name in ["opus", "OPUS"] {
            let expected = Action::Configure {
                session: "s".into(),
                model: Some("opus".into()),
                effort: None,
            };
            assert_eq!(configured(&thread(), "s".into(), &model(name)), Ok(expected), "{name}");
        }
    }

    #[test]
    fn what_is_not_offered_is_answered_with_what_is_and_the_mode_it_runs_in() {
        let listed = configured(&thread(), "s".into(), &model("gpt")).unwrap_err();
        assert_eq!(listed["error"], "not offered");
        assert_eq!(listed["mode"], json!(["Manual"]));
        assert_eq!(listed["models"][0]["id"], "opus");
        let listed = configured(&thread(), "s".into(), &Wanted::default()).unwrap_err();
        assert!(listed["error"].is_null());
    }
}
