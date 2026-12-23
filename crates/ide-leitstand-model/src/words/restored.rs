//! The words for what an earlier run kept of a folder and this one could not read.

use ide_factory::{RestoreProblem, UnreadFile};
use splat_i18n::{t, tf};

/// What went wrong reading an order's log at the start (E167).
pub fn restore_problem(problem: &RestoreProblem) -> String {
    let order = problem
        .order
        .as_ref()
        .map_or_else(|| t("unbekannt").to_string(), |o| o.0.clone());
    if let Some(file) = &problem.file {
        kept_file(file)
    } else if problem.newer {
        tf(
            "Den Auftrag {} hat eine neuere Version fortgesetzt. Hier ist er nur zu lesen, und es läuft nichts für ihn.",
            &[&order],
        )
    } else if problem.unreadable {
        tf("Das Protokoll des Auftrags {} ließ sich nicht lesen.", &[&order])
    } else if let Some(line) = problem.stopped_at {
        tf(
            "Das Protokoll des Auftrags {} ist ab Zeile {} unlesbar.",
            &[&order, &line.to_string()],
        )
    } else {
        tf(
            "Die letzte Zeile im Protokoll des Auftrags {} war abgeschnitten und fehlt.",
            &[&order],
        )
    }
}

/// What became of a file beside the logs that could not be read (E519).
fn kept_file(file: &UnreadFile) -> String {
    if file.drafts() {
        return t("Nicht alle Entwürfe dieses Ordners sind lesbar. Was fehlt, liegt unverändert auf der Festplatte.")
            .into();
    }
    match (file.dates(), &file.aside) {
        (true, Some(aside)) => tf(
            "Die Termine der wiederkehrenden Aufträge waren beschädigt und liegen jetzt als „{}“ beiseite. Keiner startet sofort; jeder kommt wieder nach seinem Abstand.",
            &[aside],
        ),
        (true, None) => {
            t("Die Termine der wiederkehrenden Aufträge sind nicht lesbar. Bis zum nächsten Start der App startet keiner von ihnen.").into()
        }
        (false, Some(aside)) => tf(
            "Die Bestätigungen dieses Ordners waren beschädigt und liegen jetzt als „{}“ beiseite. Bestätige Prüfbefehle und Lockerungen neu.",
            &[aside],
        ),
        (false, None) => {
            t("Die Bestätigungen dieses Ordners sind nicht lesbar. Bestätige Prüfbefehle und Lockerungen neu.").into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_that_could_not_be_read_names_its_order_and_line() {
        let problem = |order: Option<&str>, stopped_at: Option<usize>, unreadable: bool| RestoreProblem {
            log: 0,
            order: order.map(|o| ide_factory::OrderId(o.into())),
            cut: stopped_at.is_none() && !unreadable,
            stopped_at,
            unreadable,
            newer: false,
            file: None,
        };
        let newer = RestoreProblem {
            newer: true,
            ..problem(Some("o-1"), None, false)
        };
        let kept = |file: &str, aside: Option<&str>| RestoreProblem {
            file: Some(UnreadFile {
                name: file.into(),
                aside: aside.map(str::to_string),
            }),
            ..problem(None, None, true)
        };
        let words = [
            restore_problem(&problem(Some("o-1"), None, true)),
            restore_problem(&problem(Some("o-1"), Some(7), false)),
            restore_problem(&problem(None, None, false)),
            restore_problem(&newer),
            restore_problem(&kept(UnreadFile::DATES, Some("aside.json"))),
            restore_problem(&kept(UnreadFile::DATES, None)),
            restore_problem(&kept(UnreadFile::CONFIRMATIONS, Some("aside.json"))),
            restore_problem(&kept(UnreadFile::CONFIRMATIONS, None)),
            restore_problem(&kept(UnreadFile::DRAFTS, None)),
        ];
        let different: std::collections::BTreeSet<_> = words.iter().collect();
        assert_eq!(different.len(), words.len(), "{words:?}");
        assert!(words[0].contains("o-1") && words[1].contains('7'), "{words:?}");
        assert!(words[2].contains(t("unbekannt")), "{}", words[2]);
    }
}
