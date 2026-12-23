//! The title and subtitle over the thread, and the name its agent goes by.

use ide_companion::{Status, ThreadView};
use splat_i18n::t;

use crate::words::{agent_name, lowercase_first, status_word};

#[derive(Debug, Default)]
pub(crate) struct Heading {
    /// The name of the workspace the thread belongs to, empty when it is not known.
    workspace: String,
    /// The agent's name, as it was opened with until the thread has been read.
    agent: Option<String>,
}

/// What the heading shows; `None` leaves a part as it is.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Titles {
    pub(crate) title: Option<String>,
    pub(crate) subtitle: Option<String>,
}

impl Heading {
    /// The heading of a thread of agent `agent` in workspace `workspace`.
    pub(crate) fn new(workspace: &str, agent: Option<&str>) -> Heading {
        Heading {
            workspace: workspace.to_owned(),
            agent: agent.map(agent_name),
        }
    }

    pub(crate) fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    /// Takes in the thread as read, `tab` being how its server tab stands where that says more than its status.
    pub(crate) fn update(&mut self, view: Option<&ThreadView>, tab: Option<String>) -> Titles {
        let Some(view) = view else {
            return Titles {
                title: None,
                subtitle: tab.map(|tab| after(&self.workspace, tab)),
            };
        };
        let agent = agent_name(&view.agent);
        let status = tab.unwrap_or_else(|| match view.status {
            Status::Running => lowercase_first(t("Arbeitet")),
            other => status_word(other),
        });
        let place = if self.workspace.is_empty() {
            &agent
        } else {
            &self.workspace
        };
        let subtitle = after(place, status);
        self.agent = Some(agent).filter(|agent| !agent.is_empty());
        Titles {
            title: Some(view.title.clone()).filter(|title| !title.is_empty()),
            subtitle: Some(subtitle),
        }
    }
}

/// `word` after `place`, where that is known.
fn after(place: &str, word: String) -> String {
    if place.is_empty() {
        word
    } else {
        format!("{place} · {word}")
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::view;
    use super::*;

    fn subtitle(heading: &mut Heading, view: Option<&ThreadView>, tab: Option<&str>) -> Option<String> {
        heading.update(view, tab.map(str::to_owned)).subtitle
    }

    #[test]
    fn the_subtitle_names_the_place_and_how_the_thread_stands() {
        let running = view(Status::Running, Vec::new());
        let mut heading = Heading::new("App", None);
        assert_eq!(
            subtitle(&mut heading, Some(&running), None).as_deref(),
            Some("App · arbeitet")
        );
        assert_eq!(
            subtitle(&mut heading, Some(&running), Some("geschlossen")).as_deref(),
            Some("App · geschlossen")
        );
        let mut nowhere = Heading::new("", None);
        let idle = view(Status::Idle, Vec::new());
        assert_eq!(
            subtitle(&mut nowhere, Some(&idle), None).as_deref(),
            Some("Claude · bereit")
        );
    }

    #[test]
    fn a_thread_not_read_yet_shows_only_how_its_tab_stands() {
        let mut heading = Heading::new("", Some("codex"));
        assert_eq!(heading.update(None, None), Titles::default());
        assert_eq!(
            subtitle(&mut heading, None, Some("gestoppt")).as_deref(),
            Some("gestoppt")
        );
        assert_eq!(heading.agent(), Some("Codex"));
    }

    #[test]
    fn an_untitled_thread_keeps_the_title_it_was_opened_with() {
        let mut heading = Heading::new("App", Some("codex"));
        let untitled = ThreadView {
            title: String::new(),
            agent: String::new(),
            ..view(Status::Idle, Vec::new())
        };
        assert_eq!(heading.update(Some(&untitled), None).title, None);
        assert_eq!(heading.agent(), None);
        heading.update(Some(&view(Status::Idle, Vec::new())), None);
        assert_eq!(heading.agent(), Some("Claude"));
    }
}
