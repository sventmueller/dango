//! A terminal of a workspace: its last lines with the command it runs, fetched on demand and followed while it runs,
//! and Ctrl-C for that command (E253); a command for its waiting shell or a line for the running program (E259).
//! Each line goes as one command, as over iCloud single keystrokes would take seconds.

use std::rc::Rc;

use ide_companion::{Action, Want};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use splat_i18n::{t, tf};

use crate::code::{Ask, CodeController, Does, Tool, When};

/// The screen of terminal `session`, titled `title`, which runs on the Mac or on the server `remote`.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    session: &str,
    title: &str,
    remote: Option<&str>,
    demo: bool,
) -> Retained<CodeController> {
    let typing = |session: &str| -> Rc<dyn Fn(String, Option<String>) -> Action> {
        let session = session.to_owned();
        Rc::new(move |text, running| Action::TypeLine {
            session: session.clone(),
            text,
            running,
        })
    };
    let command = Tool {
        title: t("Befehl ausführen").to_owned(),
        does: Does::Ask(Ask {
            message: match remote {
                Some(server) => tf("Läuft im Terminal auf {}, wie dort eingetippt.", &[server]),
                None => t("Läuft im Terminal auf dem Mac, wie dort eingetippt.").to_owned(),
            },
            placeholder: t("Befehl").to_owned(),
            confirm: t("Ausführen").to_owned(),
            make: typing(session),
        }),
        prominent: true,
        when: When::Idle,
        done: None,
    };
    let input = Tool {
        title: t("Eingabe senden").to_owned(),
        does: Does::Ask(Ask {
            message: t("Geht mit Enter an das laufende Programm, etwa als Antwort auf eine Rückfrage.").to_owned(),
            placeholder: t("Antwort").to_owned(),
            confirm: t("Senden").to_owned(),
            make: typing(session),
        }),
        prominent: true,
        when: When::Running,
        done: None,
    };
    let interrupt = Tool {
        title: t("Abbrechen (Ctrl-C)").to_owned(),
        does: Does::Send(Action::Interrupt {
            session: session.to_owned(),
        }),
        prominent: false,
        when: When::Running,
        done: None,
    };
    let want = Want::Terminal {
        session: session.to_owned(),
    };
    CodeController::new(mtm, title, want, demo, vec![command, input, interrupt])
}
