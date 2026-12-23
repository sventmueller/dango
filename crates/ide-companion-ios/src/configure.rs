//! What the voice's `configure_session` changes in a thread: the model, effort and permission mode it names, matched
//! against what the thread offers (E401).

use ide_companion::{Action, Setting, ThreadView};
use serde_json::{Value, json};

/// The model, effort and permission mode a call of `configure_session` names, each by id or label.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) mode: Option<String>,
}

/// The commands that carry out `wanted` on thread `session` as `view` shows it, or what the thread offers when it
/// names nothing or something not offered.
pub(crate) fn configured(view: &ThreadView, session: String, wanted: &Wanted) -> Result<Vec<Action>, Value> {
    let find = |wanted: &Option<String>, offered: &[Setting]| {
        let wanted = wanted.as_deref()?;
        offered
            .iter()
            .find(|s| s.id == wanted || s.label.eq_ignore_ascii_case(wanted))
            .map(|s| s.id.clone())
    };
    let (model, effort) = (find(&wanted.model, &view.models), find(&wanted.effort, &view.efforts));
    let mode = wanted.mode.as_deref().and_then(|wanted| {
        view.modes
            .iter()
            .find(|m| m.enabled && (m.id == wanted || m.label.eq_ignore_ascii_case(wanted)))
            .map(|m| m.id.clone())
    });
    let unknown = wanted.model.is_some() != model.is_some()
        || wanted.effort.is_some() != effort.is_some()
        || wanted.mode.is_some() != mode.is_some();
    if unknown || (model.is_none() && effort.is_none() && mode.is_none()) {
        return Err(offered(view, unknown));
    }
    let mut actions = Vec::new();
    if model.is_some() || effort.is_some() {
        actions.push(Action::Configure {
            session: session.clone(),
            model,
            effort,
        });
    }
    if let Some(mode) = mode {
        actions.push(Action::SetMode { session, mode });
    }
    Ok(actions)
}

/// What thread `view` runs with and offers, with an error when what was asked for is `unknown`.
fn offered(view: &ThreadView, unknown: bool) -> Value {
    let settings =
        |all: &[Setting]| -> Vec<Value> { all.iter().map(|s| json!({"id": s.id, "label": s.label})).collect() };
    let modes: Vec<Value> = view
        .modes
        .iter()
        .map(|m| json!({"id": m.id, "label": m.label, "enabled": m.enabled}))
        .collect();
    let running: Vec<&str> = view
        .modes
        .iter()
        .filter(|m| m.checked)
        .map(|m| m.label.as_str())
        .collect();
    json!({
        "error": if unknown { Some("not offered") } else { None },
        "model": view.model.as_ref().map(|s| &s.label),
        "effort": view.effort.as_ref().map(|s| &s.label),
        "mode": running,
        "models": settings(&view.models),
        "efforts": settings(&view.efforts),
        "modes": modes,
    })
}

#[cfg(test)]
mod tests {
    use ide_companion::ModeChoice;

    use super::*;

    fn thread() -> ThreadView {
        let mode = |id: &str, label: &str, checked: bool, enabled: bool| ModeChoice {
            id: id.into(),
            label: label.into(),
            symbol: None,
            section: 0,
            checked,
            enabled,
        };
        ThreadView {
            session: "s".into(),
            models: vec![Setting {
                id: "opus".into(),
                label: "Opus".into(),
            }],
            modes: vec![
                mode("default", "Manual", true, true),
                mode("plan", "Plan", false, true),
                mode("full", "Full access", false, false),
            ],
            ..ThreadView::default()
        }
    }

    fn wanted(mode: &str) -> Wanted {
        Wanted {
            mode: Some(mode.into()),
            ..Wanted::default()
        }
    }

    #[test]
    fn a_mode_is_named_by_id_or_label_and_sent_as_its_own_command() {
        for name in ["plan", "PLAN", "Plan"] {
            let actions = configured(&thread(), "s".into(), &wanted(name)).ok();
            assert_eq!(
                actions,
                Some(vec![Action::SetMode {
                    session: "s".into(),
                    mode: "plan".into(),
                }]),
                "{name}"
            );
        }
        let both = Wanted {
            model: Some("opus".into()),
            ..wanted("default")
        };
        let actions = configured(&thread(), "s".into(), &both).unwrap_or_default();
        assert!(matches!(
            &actions[..],
            [Action::Configure { .. }, Action::SetMode { .. }]
        ));
    }

    #[test]
    fn an_unknown_or_disabled_mode_lists_the_offered_ones() {
        for name in ["bypass", "full", "Full access"] {
            let listed = configured(&thread(), "s".into(), &wanted(name))
                .err()
                .unwrap_or_default();
            assert_eq!(listed["error"], "not offered", "{name}");
            assert_eq!(listed["mode"], json!(["Manual"]));
            assert_eq!(
                listed["modes"][1],
                json!({"id": "plan", "label": "Plan", "enabled": true})
            );
        }
        let listed = configured(&thread(), "s".into(), &Wanted::default())
            .err()
            .unwrap_or_default();
        assert!(listed["error"].is_null());
        assert_eq!(listed["modes"].as_array().map(Vec::len), Some(3));
    }
}
