//! What the bar's chips say and what a choice in their menus does.

use ide_companion::{Action, ModeChoice, Setting};
use splat_i18n::t;

use crate::feed::{Chip, Feed};

/// What the user chose: a model's id, an effort's id or a permission mode's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Model(String),
    Effort(String),
    Mode(String),
}

impl Choice {
    /// Notes the choice in `feed` at `now`, which shows it at once, and gives the command that has thread `session`
    /// run with it.
    pub(crate) fn note(self, session: String, feed: &mut Feed, now: f64) -> Action {
        match self {
            Choice::Model(id) => {
                feed.configure(Some(&id), None, now);
                Action::Configure {
                    session,
                    model: Some(id),
                    effort: None,
                }
            }
            Choice::Effort(id) => {
                feed.configure(None, Some(&id), now);
                Action::Configure {
                    session,
                    model: None,
                    effort: Some(id),
                }
            }
            Choice::Mode(mode) => {
                feed.set_mode(&mode, now);
                Action::SetMode { session, mode }
            }
        }
    }
}

/// The model's name and, after it, the effort's; the default model's name where the thread names neither.
pub(crate) fn title(chip: &Chip) -> (Option<&str>, Option<String>) {
    let model = label(chip.model.as_ref());
    let effort = label(chip.effort.as_ref());
    match (model, effort) {
        (None, None) => (Some(t("Standardmodell")), None),
        (None, Some(effort)) => (None, Some(effort.to_owned())),
        (Some(model), effort) => (Some(model), effort.map(|effort| format!(" {effort}"))),
    }
}

/// What VoiceOver says for the model chip.
pub(crate) fn spoken(chip: &Chip) -> String {
    let named: Vec<&str> = ([&chip.model, &chip.effort].into_iter().flatten())
        .map(|setting| setting.label.as_str())
        .collect();
    let named = named.join(", ");
    if named.is_empty() {
        t("Standardmodell").to_owned()
    } else {
        named
    }
}

fn label(setting: Option<&Setting>) -> Option<&str> {
    setting
        .map(|setting| setting.label.as_str())
        .filter(|label| !label.is_empty())
}

/// `modes` by their sections, in the sections' order.
pub(crate) fn sections(modes: &[ModeChoice]) -> Vec<Vec<&ModeChoice>> {
    let mut sections: Vec<u8> = modes.iter().map(|mode| mode.section).collect();
    sections.sort_unstable();
    sections.dedup();
    (sections.into_iter())
        .map(|section| modes.iter().filter(|mode| mode.section == section).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use ide_companion::{Status, ThreadView};

    use super::super::samples::{NOW, feed, view};
    use super::*;

    fn setting(id: &str) -> Setting {
        Setting {
            id: id.into(),
            label: id.to_uppercase(),
        }
    }

    fn chip(model: Option<&str>, effort: Option<&str>) -> Chip {
        Chip {
            model: model.map(setting),
            effort: effort.map(setting),
            models: Vec::new(),
            efforts: Vec::new(),
            modes: Vec::new(),
        }
    }

    fn mode(id: &str, section: u8) -> ModeChoice {
        ModeChoice {
            id: id.into(),
            label: id.into(),
            symbol: None,
            checked: false,
            enabled: true,
            section,
        }
    }

    #[test]
    fn a_choice_shows_at_once_and_goes_to_the_mac() {
        let mut feed = feed(ThreadView {
            model: Some(setting("opus")),
            models: vec![setting("opus"), setting("sonnet")],
            modes: vec![mode("ask", 0), mode("plan", 0)],
            ..view(Status::Idle, Vec::new())
        });
        let action = Choice::Model("sonnet".into()).note("s".into(), &mut feed, NOW);
        assert!(matches!(&action, Action::Configure { model: Some(id), effort: None, .. } if id == "sonnet"));
        let shown = feed.chip(NOW).expect("a chip");
        assert_eq!(shown.model, Some(setting("sonnet")));
        let action = Choice::Mode("plan".into()).note("s".into(), &mut feed, NOW);
        assert!(matches!(&action, Action::SetMode { mode, .. } if mode == "plan"));
        let shown = feed.chip(NOW).expect("a chip");
        assert_eq!(
            shown.modes.iter().map(|mode| mode.checked).collect::<Vec<_>>(),
            [false, true]
        );
        feed.unconfigure();
        let back = feed.chip(NOW).expect("a chip");
        assert_eq!(back.model, Some(setting("opus")), "a refused choice goes back");
    }

    #[test]
    fn the_chip_names_what_the_thread_runs_with() {
        assert_eq!(
            title(&chip(Some("opus"), Some("high"))),
            (Some("OPUS"), Some(" HIGH".into()))
        );
        assert_eq!(title(&chip(None, Some("high"))), (None, Some("HIGH".into())));
        assert_eq!(title(&chip(Some(""), None)), (Some("Standardmodell"), None));
        assert_eq!(spoken(&chip(Some("opus"), Some("high"))), "OPUS, HIGH");
        assert_eq!(spoken(&chip(None, None)), "Standardmodell");
    }

    #[test]
    fn modes_lie_in_their_sections() {
        let modes = [mode("a", 2), mode("b", 0), mode("c", 2)];
        let ids: Vec<Vec<&str>> = (sections(&modes).iter())
            .map(|section| section.iter().map(|mode| mode.id.as_str()).collect())
            .collect();
        assert_eq!(ids, [vec!["b"], vec!["a", "c"]]);
        assert!(sections(&[]).is_empty());
    }
}
