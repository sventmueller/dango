//! What the page says of the rights and of what agents did.

use ide_mac_control::settings::{MacStep, What};
use ide_mac_control::wire::{Right, Rights};
use splat_i18n::t;

use crate::host::Pane;

/// The rights in the order the page shows them.
pub(crate) const RIGHTS: [Right; 2] = [Right::Accessibility, Right::Screen];
/// How many of the last steps the page shows.
pub(crate) const STEPS: usize = 12;

/// The name of `right` as System Settings has it.
pub(crate) fn name(right: Right) -> &'static str {
    match right {
        Right::Accessibility => t("Bedienungshilfen"),
        Right::Screen | Right::Unknown => t("Bildschirm- & Systemaudioaufnahme"),
    }
}

pub(crate) fn purpose(right: Right) -> &'static str {
    match right {
        Right::Accessibility => t("Zum Lesen der Fenster, Klicken und Tippen. Ohne diese Erlaubnis geht nichts."),
        Right::Screen | Right::Unknown => {
            t("Für Bilder einzelner Fenster. Ohne diese Erlaubnis lesen Agenten nur den Text der Fenster.")
        }
    }
}

pub(crate) fn pane(right: Right) -> Pane {
    match right {
        Right::Accessibility => Pane::Accessibility,
        Right::Screen | Right::Unknown => Pane::ScreenRecording,
    }
}

pub(crate) fn has(state: Rights, right: Right) -> bool {
    match right {
        Right::Accessibility => state.accessibility,
        Right::Screen => state.screen,
        Right::Unknown => false,
    }
}

pub(crate) fn what(what: What) -> &'static str {
    match what {
        What::Looked => t("Angesehen"),
        What::Clicked => t("Geklickt"),
        What::Typed => t("Text eingegeben"),
        What::Pressed => t("Tasten gedrückt"),
        What::Scrolled => t("Gescrollt"),
        What::Dragged => t("Gezogen"),
        What::Stopped => t("Von dir angehalten"),
        What::Unknown => t("Unbekannt"),
    }
}

/// The last of `steps`, the latest first; the same thing done again and again is one, with how often.
pub(crate) fn latest(steps: &[MacStep]) -> Vec<(&MacStep, usize)> {
    let mut found: Vec<(&MacStep, usize)> = Vec::new();
    for step in steps.iter().rev() {
        if let Some((last, count)) = found.last_mut()
            && (&last.agent, &last.app, last.what) == (&step.agent, &step.app, step.what)
        {
            *count += 1;
            continue;
        }
        if found.len() == STEPS {
            break;
        }
        found.push((step, 1));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(at: i64, app: &str, what: What) -> MacStep {
        MacStep {
            at,
            agent: "Claude".into(),
            app: app.into(),
            what,
        }
    }

    #[test]
    fn each_right_has_its_own_page_of_system_settings() {
        assert_ne!(pane(RIGHTS[0]), pane(RIGHTS[1]));
        let state = Rights {
            accessibility: true,
            screen: false,
        };
        assert_eq!(RIGHTS.map(|right| has(state, right)), [true, false]);
    }

    #[test]
    fn the_same_step_again_stands_once_with_its_latest_time() {
        let steps = [
            step(1, "Notizen", What::Looked),
            step(2, "Notizen", What::Clicked),
            step(3, "Notizen", What::Clicked),
            step(4, "Mail", What::Clicked),
        ];
        let found: Vec<_> = latest(&steps).iter().map(|(step, count)| (step.at, *count)).collect();
        assert_eq!(found, [(4, 1), (3, 2), (1, 1)]);
        let many: Vec<MacStep> = (0..50).map(|at| step(at, &at.to_string(), What::Looked)).collect();
        assert_eq!(latest(&many).len(), STEPS);
    }
}
