//! What the user reads before an agent may do something.

use ide_mcp::link::Reason;
use ide_mcp::policy::{Permit, RUNNING_AT_ONCE};
use serde_json::Value;
use splat_i18n::{t, tf};

use super::calls::{Project, Who};

/// The most of a call's text a question shows.
const SHOWN: usize = 1200;
/// The most characters of one line of a call's arguments.
const WIDE: usize = 120;

pub(super) struct Words {
    pub(super) title: String,
    pub(super) detail: String,
    /// What it is about word for word, such as a command.
    pub(super) command: Option<String>,
    /// What allowing it for good covers, where the user can.
    pub(super) always: Option<String>,
}

pub(super) fn once(permit: Permit, who: &Who, of: &Project) -> Words {
    let (name, project) = (&who.name, of.name.as_str());
    let folder = &of.folder;
    let (title, detail) = match permit {
        Permit::Read => (
            tf("Darf „{}“ das Projekt „{}“ lesen?", &[name, project]),
            t("Agenten außerhalb des Projekts können dann seine Threads, Terminals, CI-Läufe und seinen Code lesen und dir etwas daraus zeigen.").to_owned(),
        ),
        Permit::Agents => (
            tf("Darf „{}“ in „{}“ andere Agenten starten?", &[name, project]),
            tf("Agenten dürfen dann in diesem Projekt Aufträge anlegen und höchstens {} Threads zugleich arbeiten lassen. Diese laufen sichtbar in eigenen Tabs, starten im Modus, der dem des startenden Agenten am nächsten kommt, und verbrauchen dein Abo.", &[&RUNNING_AT_ONCE.to_string()]),
        ),
        Permit::Run => (
            tf("Darf „{}“ in „{}“ Tests und Programme ausführen?", &[name, project]),
            t("Agenten dürfen dann die Tests und Startkonfigurationen dieses Projekts ausführen, auch im Debugger, und darin Ausdrücke auswerten. Das geschieht mit deinen Rechten, außerhalb einer Sandbox.").to_owned(),
        ),
    };
    Words {
        title,
        detail: format!("{}\n{}", for_good(&detail), folder.display()),
        command: None,
        always: Some(project.to_owned()),
    }
}

pub(super) fn site(who: &Who, origin: &str) -> Words {
    Words {
        title: tf("Darf „{}“ im Browser {} öffnen?", &[&who.name, origin]),
        detail: format!(
            "{}\n{}",
            for_good(t(
                "Der Agent liest und bedient die Seite in seinem eigenen Browser-Tab, ohne deine Anmeldungen. Was er dort eingibt, geht an die Seite.",
            )),
            who.home.folder.display()
        ),
        command: None,
        always: Some(origin.to_owned()),
    }
}

pub(super) fn upload(who: &Who, origin: &str, files: &[String]) -> Result<Words, Reason> {
    Ok(Words {
        title: tf("Darf „{}“ Dateien an {} übergeben?", &[&who.name, origin]),
        detail: t(
            "Die Seite kann den Inhalt dieser Dateien lesen und an ihren Server senden. Du wirst jedes Mal gefragt.",
        )
        .to_owned(),
        command: Some(whole(&files.join("\n"), "Upload fewer files at once.")?),
        always: None,
    })
}

/// Before agent `agent` starts for `who`, though none of its modes is as careful as that of `who`.
pub(super) fn freer(who: &Who, agent: &str) -> Words {
    Words {
        title: tf("Darf „{}“ den Agenten {} mit mehr Freiheit starten?", &[&who.name, agent]),
        detail: t(
            "Dieser Agent bietet keinen Modus, der so vorsichtig ist wie der des startenden Agenten. Er ändert Dateien und führt Befehle möglicherweise aus, ohne dich zu fragen. Du wirst jedes Mal gefragt.",
        )
        .to_owned(),
        command: None,
        always: None,
    }
}

fn for_good(detail: &str) -> String {
    let always = t("„Immer erlauben“ gilt für dieses Projekt, bis du es in den Einstellungen zurücknimmst.");
    format!("{detail} {always}")
}

/// The text of a call that runs or is kept as it stands, which the user has to see whole.
pub(super) fn whole(text: &str, instead: &str) -> Result<String, Reason> {
    let long = text.chars().count();
    if long > SHOWN {
        return Err(Reason::from(format!(
            "This text has {long} characters; the user is only asked about one they can read whole, of at most {SHOWN}. {instead}"
        )));
    }
    Ok(text.to_owned())
}

/// The arguments of a call as a question shows them, which says how much it leaves out.
pub(super) fn arguments(arguments: &Value) -> String {
    let text = serde_json::to_string_pretty(arguments).unwrap_or_default();
    let mut lines = Vec::new();
    for line in text.lines() {
        let line: Vec<char> = line.chars().collect();
        lines.extend(line.chunks(WIDE).map(|part| part.iter().collect::<String>()));
    }
    let mut room = SHOWN;
    let fits = (lines.iter())
        .take_while(|line| {
            let takes = line.chars().count() + 1;
            let fits = takes <= room;
            room = room.saturating_sub(takes);
            fits
        })
        .count();
    let left = lines.split_off(fits);
    if !left.is_empty() {
        lines.push(tf("… und {} weitere Zeilen", &[&left.len().to_string()]));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_runs_is_shown_whole_or_not_at_all_and_a_list_says_what_it_leaves_out() {
        let most = "ä".repeat(SHOWN);
        assert_eq!(whole(&most, "Shorten it."), Ok(most.clone()));
        let why = String::from(whole(&format!("{most}!"), "Shorten it.").expect_err("too long"));
        assert!(why.contains("1201 characters") && why.ends_with("Shorten it."), "{why}");

        let short = arguments(&json!({"path": "a.rs"}));
        assert_eq!(short, "{\n  \"path\": \"a.rs\"\n}");
        let long = arguments(&json!({"new_name": "x".repeat(5000)}));
        assert!(long.chars().count() < SHOWN + 60);
        assert_eq!(
            long.lines().last(),
            Some(tf("… und {} weitere Zeilen", &["34"]).as_str())
        );
    }
}
