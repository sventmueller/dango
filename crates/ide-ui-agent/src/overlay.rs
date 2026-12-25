//! What the timeline's place shows when the session cannot start: what keeps it from starting.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSLayoutAttribute, NSStackView, NSTextAlignment, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::source::Problem;
use super::style;
use super::ui;
use ide_ui_common::paint;
use ide_ui_common::util::ns;

/// Where the text wraps at the default text size.
const TEXT_WIDTH: f64 = 360.0;

fn centered(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let stack = ui::row(mtm, 10.0, views);
    stack.setOrientation(objc2_app_kit::NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::CenterX);
    stack
}

/// The place in the middle of the conversation that shows what keeps the session from running, while something does.
pub(crate) struct ProblemCard {
    holder: Retained<NSView>,
    /// The line that says how far an installation of the agent got, while it shows.
    progress: RefCell<Option<Weak<NSTextField>>>,
}

impl ProblemCard {
    pub(crate) fn new(mtm: MainThreadMarker) -> ProblemCard {
        ProblemCard {
            holder: NSView::new(mtm),
            progress: RefCell::new(None),
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.holder
    }

    /// Shows `problem` of `agent`, with its ways to sign in, in place of the one before, or nothing.
    pub(crate) fn show(&self, target: &AnyObject, problem: Option<(&Problem, &[ide_thread::AuthMethod])>, agent: &str) {
        for view in self.holder.subviews().iter() {
            view.removeFromSuperview();
        }
        *self.progress.borrow_mut() = None;
        if let Some((problem, methods)) = problem {
            // SAFETY: The superview is only read here, on the main thread that owns the views.
            let around = unsafe { self.holder.superview() }.map_or(0.0, |view| view.bounds().size.width);
            let width = style::chat(TEXT_WIDTH).min(around.max(TEXT_WIDTH));
            let (view, progress) = overlay(self.holder.mtm(), target, problem, agent, methods, width);
            *self.progress.borrow_mut() = progress.as_deref().map(Weak::from);
            self.holder.addSubview(&view);
            ide_ui_common::util::pin_edges(&view, &self.holder);
        }
        self.holder.setHidden(problem.is_none());
    }

    /// Says in the overlay how far the installation got; whether it shows one.
    pub(crate) fn show_progress(&self, text: &str) -> bool {
        let line = self.progress.borrow().as_ref().and_then(Weak::load);
        if let Some(line) = &line {
            line.setStringValue(&ns(text));
        }
        line.is_some()
    }
}

/// The overlay for a problem, and the line in it that says how far an installation got.
type Shown = (Retained<NSStackView>, Option<Retained<NSTextField>>);

/// The states only an agent beside Claude has: not there, being installed, waiting for a sign-in, ended on its own.
fn acp_problem(
    mtm: MainThreadMarker,
    target: &AnyObject,
    problem: &Problem,
    agent: &str,
    methods: &[ide_thread::AuthMethod],
    width: f64,
) -> Option<Shown> {
    let mut buttons: Vec<Retained<NSView>> = Vec::new();
    let (symbol, title, detail) = match problem {
        Problem::Missing(plan) => {
            let detail = match plan {
                Some(plan) => {
                    buttons.push(ui::view(&ui::button(
                        mtm,
                        t("Installieren …"),
                        target,
                        sel!(ideAgentInstall:),
                        0,
                    )));
                    tf(
                        "Weder im PATH der Login-Shell noch von dieser App installiert. Installierbar ist Version {}.",
                        &[plan.version()],
                    )
                }
                None => t("Weder im PATH der Login-Shell noch von dieser App installiert.").to_string(),
            };
            ("shippingbox", tf("{} ist nicht installiert", &[agent]), detail)
        }
        Problem::Installing(progress) => (
            "arrow.down.circle",
            tf("{} wird installiert", &[agent]),
            progress.clone(),
        ),
        Problem::AcpSignIn => {
            for (n, method) in methods.iter().enumerate() {
                let tag = isize::try_from(n).unwrap_or(0);
                let button = ui::button(mtm, &method.name, target, sel!(ideAgentSignIn:), tag);
                if let Some(description) = &method.description {
                    button.setToolTip(Some(&ns(description)));
                }
                buttons.push(ui::view(&button));
            }
            let detail = if methods.iter().any(|m| m.terminal.is_some()) {
                tf(
                    "{} möchte eine Anmeldung, bevor es eine Sitzung öffnet. Bei der Anmeldung im Terminal liegt der Befehl in der Zwischenablage.",
                    &[agent],
                )
            } else {
                tf("{} möchte eine Anmeldung, bevor es eine Sitzung öffnet.", &[agent])
            };
            (
                "person.crop.circle.badge.exclamationmark",
                t("Anmeldung nötig").to_string(),
                detail,
            )
        }
        Problem::Exited(why) => (
            "stop.circle",
            tf("{} wurde beendet", &[agent]),
            last_words(why.as_deref()),
        ),
        _ => return None,
    };
    if !matches!(problem, Problem::Installing(_)) {
        buttons.push(ui::view(&ui::button(
            mtm,
            t("Erneut versuchen"),
            target,
            sel!(ideAgentRetry:),
            0,
        )));
    }
    let icon = ui::icon(mtm, symbol, &title, style::chat(30.0), &paint::text_faint());
    let heading = ui::label(mtm, &title, &style::bold(style::chat(15.0)), &paint::text());
    let text = ui::wrapping(mtm, &detail, &style::chat_body(), &paint::text_muted(), width);
    text.setAlignment(NSTextAlignment::Center);
    let refs: Vec<&NSView> = buttons.iter().map(|v| &**v).collect();
    let row = ui::row(mtm, 8.0, &refs);
    let progress = matches!(problem, Problem::Installing(_)).then(|| text.clone());
    Some((centered(mtm, &[&icon, &heading, &text, &row]), progress))
}

/// What an agent that ended on its own said last, or that it said nothing.
fn last_words(why: Option<&str>) -> String {
    why.map_or_else(
        || t("Das Programm hat sich ohne Meldung beendet.").to_string(),
        |why| tf("Letzte Meldung: {}", &[why]),
    )
}

fn overlay(
    mtm: MainThreadMarker,
    target: &AnyObject,
    problem: &Problem,
    agent: &str,
    methods: &[ide_thread::AuthMethod],
    width: f64,
) -> Shown {
    if let Some(shown) = acp_problem(mtm, target, problem, agent, methods, width) {
        return shown;
    }
    let (symbol, title, detail) = match problem {
        Problem::Untrusted(why) => (
            "lock.shield",
            t("Arbeitsbereich nicht vertraut").to_string(),
            why.clone(),
        ),
        Problem::NotTrusted => (
            "lock.shield",
            t("Ordner nicht vertraut").to_string(),
            tf(
                "{} startet nur in Ordnern, denen du vertraust: Agenten führen Befehle aus und lesen die Regeln des Projekts.",
                &[agent],
            ),
        ),
        Problem::TooBroad => (
            "lock.shield",
            t("Ordner nicht vertraut").to_string(),
            tf(
                "{} startet nur in Ordnern, denen du vertraust. Diesem Ordner lässt sich nicht als Ganzes vertrauen, weil er weit mehr als ein Projekt enthält; öffne den Projektordner selbst.",
                &[agent],
            ),
        ),
        Problem::NotRunThere => (
            "lock.shield",
            t("Auf dem Server ausführen?").to_string(),
            tf(
                "{} startet in einem entfernten Arbeitsbereich erst, wenn du erlaubst, auf dem Server Programme auszuführen: Agenten führen Befehle aus und lesen die Regeln des Projekts.",
                &[agent],
            ),
        ),
        Problem::NotFound => (
            "exclamationmark.triangle",
            t("Claude Code nicht gefunden").to_string(),
            t(
                "Installiere die Claude-Code-CLI, etwa mit „curl -fsSL https://claude.ai/install.sh | bash“, und versuche es dann erneut.",
            )
            .to_string(),
        ),
        Problem::SignIn(_) => (
            "person.crop.circle.badge.exclamationmark",
            t("Anmeldung nötig").to_string(),
            tf(
                "Melde dich im Terminal mit „claude“ an; {} liest und speichert keine Zugangsdaten.",
                &[&ide_core::identity().name],
            ),
        ),
        Problem::Start(why) => (
            "exclamationmark.octagon",
            tf("{} ist nicht gestartet", &[agent]),
            tf("Fehler: {}", &[why]),
        ),
        #[cfg(feature = "own-agent")]
        Problem::NoModel => (
            "key",
            t("Noch kein Modell").to_string(),
            t("Trag in den Einstellungen unter „Agent“ einen Anbieter mit Schlüssel ein und wähl ein Modell, oder richte Ollama oder LM Studio ein.").to_string(),
        ),
        Problem::Missing(_) | Problem::Installing(_) | Problem::AcpSignIn | Problem::Exited(_) => {
            return (centered(mtm, &[]), None);
        }
    };
    let icon = ui::icon(mtm, symbol, &title, style::chat(30.0), &paint::text_faint());
    let heading = ui::label(mtm, &title, &style::bold(style::chat(15.0)), &paint::text());
    let text = ui::wrapping(mtm, &detail, &style::chat_body(), &paint::text_muted(), width);
    text.setAlignment(NSTextAlignment::Center);
    let buttons = buttons(mtm, target, problem);
    let refs: Vec<&NSView> = buttons.iter().map(|v| &**v).collect();
    let row = ui::row(mtm, 8.0, &refs);
    (centered(mtm, &[&icon, &heading, &text, &row]), None)
}

/// What the user can do about `problem`: trust the workspace, sign in, or try again.
fn buttons(mtm: MainThreadMarker, target: &AnyObject, problem: &Problem) -> Vec<Retained<NSView>> {
    let mut buttons: Vec<Retained<NSView>> = Vec::new();
    match problem {
        Problem::Untrusted(_) => {
            buttons.push(ui::view(&ui::button(
                mtm,
                t("Arbeitsbereich vertrauen"),
                target,
                sel!(ideAgentTrust:),
                0,
            )));
        }
        Problem::NotTrusted => {
            buttons.push(ui::view(&ui::button(
                mtm,
                t("Ordner vertrauen"),
                target,
                sel!(ideAgentTrust:),
                0,
            )));
        }
        #[cfg(feature = "own-agent")]
        Problem::NoModel => {
            for (title, action) in [
                (t("Einstellungen öffnen"), sel!(ideAgentSettings:)),
                (t("Erneut versuchen"), sel!(ideAgentRetry:)),
            ] {
                buttons.push(ui::view(&ui::button(mtm, title, target, action, 0)));
            }
        }
        Problem::NotRunThere => {
            buttons.push(ui::view(&ui::button(
                mtm,
                t("Auf dem Server ausführen …"),
                target,
                sel!(ideAgentRunThere:),
                0,
            )));
        }
        Problem::TooBroad => {}
        Problem::SignIn(_) => {
            buttons.push(ui::view(&ui::button(
                mtm,
                t("claude im Terminal anmelden"),
                target,
                sel!(ideAgentSignIn:),
                0,
            )));
            buttons.push(ui::view(&ui::button(
                mtm,
                t("Erneut versuchen"),
                target,
                sel!(ideAgentRetry:),
                0,
            )));
        }
        Problem::NotFound
        | Problem::Start(_)
        | Problem::Missing(_)
        | Problem::Installing(_)
        | Problem::AcpSignIn
        | Problem::Exited(_) => {
            buttons.push(ui::view(&ui::button(
                mtm,
                t("Erneut versuchen"),
                target,
                sel!(ideAgentRetry:),
                0,
            )));
        }
    }
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_that_ended_shows_its_last_words_or_that_it_had_none() {
        assert_eq!(
            last_words(Some("the model crashed")),
            "Letzte Meldung: the model crashed"
        );
        assert_eq!(last_words(None), "Das Programm hat sich ohne Meldung beendet.");
    }
}
