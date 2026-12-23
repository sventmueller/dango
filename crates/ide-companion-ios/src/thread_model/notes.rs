//! What the rows of the history say beside their text: how far a prompt got, and how many tool calls a group holds.

use ide_companion::prompts::Unsent;
use splat_i18n::{t, tf};

use crate::feed::Sending;

/// How loud a note is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Quiet,
    Unsure,
    Failed,
}

/// What the row of a prompt says under its bubble, with its tone.
pub(crate) fn note(state: &Sending) -> (String, Tone) {
    match state {
        Sending::Pending => (t("Wird gesendet …").to_owned(), Tone::Quiet),
        Sending::Queued => (t("Wartet auf die Antwort zur Anfrage").to_owned(), Tone::Quiet),
        Sending::Failed(why) if !why.is_empty() => (why.clone(), Tone::Failed),
        Sending::Failed(_) => (t("Nicht gesendet").to_owned(), Tone::Failed),
        Sending::Refused(why) => (tf("Abgelehnt: {}", &[why]), Tone::Failed),
        Sending::Unclear => (t("Unklar, ob angekommen").to_owned(), Tone::Unsure),
        Sending::Unsent(why) => (unsent(*why).to_owned(), Tone::Failed),
    }
}

/// What the row of a prompt that can no longer go under its id says.
fn unsent(why: Unsent) -> &'static str {
    match why {
        Unsent::Expired => t("Nicht gesendet: abgelaufen"),
        Unsent::ImageGone => t("Nicht gesendet: Bild fehlt"),
        Unsent::Unclear => t("Unklar, ob angekommen"),
    }
}

/// What a tap on the row of a prompt offers, if anything.
pub(crate) fn offer(state: &Sending) -> Option<&'static str> {
    if state.recalls() {
        Some(t("Ins Eingabefeld übernehmen"))
    } else {
        state.retries().then(|| t("Erneut senden"))
    }
}

/// The heading of a group of `count` tool calls, `unfinished` of which still run.
pub(crate) fn tools(count: usize, unfinished: usize) -> String {
    let title = tf("{} Befehle ausgeführt", &[&count.to_string()]);
    let n = unfinished.to_string();
    match unfinished {
        0 => title,
        1 => format!("{title} · {}", tf("{} läuft noch", &[&n])),
        _ => format!("{title} · {}", tf("{} laufen noch", &[&n])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_says_how_far_it_got_and_what_a_tap_does() {
        let cases = [
            (Sending::Pending, "Wird gesendet …", Tone::Quiet, None),
            (Sending::Queued, "Wartet auf die Antwort zur Anfrage", Tone::Quiet, None),
            (
                Sending::Failed("Kein Netz.".into()),
                "Kein Netz.",
                Tone::Failed,
                Some("Erneut senden"),
            ),
            (
                Sending::Failed(String::new()),
                "Nicht gesendet",
                Tone::Failed,
                Some("Erneut senden"),
            ),
            (
                Sending::Refused("beendet".into()),
                "Abgelehnt: beendet",
                Tone::Failed,
                Some("Erneut senden"),
            ),
            (
                Sending::Unclear,
                "Unklar, ob angekommen",
                Tone::Unsure,
                Some("Erneut senden"),
            ),
            (
                Sending::Unsent(Unsent::ImageGone),
                "Nicht gesendet: Bild fehlt",
                Tone::Failed,
                Some("Ins Eingabefeld übernehmen"),
            ),
        ];
        for (state, says, tone, offers) in cases {
            assert_eq!(note(&state), (says.to_owned(), tone));
            assert_eq!(offer(&state), offers, "{state:?}");
        }
    }

    #[test]
    fn a_group_of_calls_counts_those_that_still_run() {
        assert_eq!(tools(3, 0), "3 Befehle ausgeführt");
        assert_eq!(tools(3, 1), "3 Befehle ausgeführt · 1 läuft noch");
        assert_eq!(tools(3, 2), "3 Befehle ausgeführt · 2 laufen noch");
    }
}
