//! The words of releases of issues (E600) and of what an automation got (E598, E601).

use ide_factory::release::{IssueRelease, NotReleased, ReleaseHow};
use ide_factory::{Condition, Order, OrderId, Station};
use splat_i18n::{t, tf};

use crate::automation::{NoOrder, OrderStanding, OrderState, ReleaseRefusal};
use crate::words;

impl OrderState {
    pub fn of(order: &Order) -> OrderState {
        OrderState {
            id: order.id().clone(),
            title: order.title().to_string(),
            standing: OrderStanding::of(order),
            reason: words::order_condition(order),
        }
    }

    /// The state of an order that is made but has not reached its factory yet.
    pub fn arriving(id: &OrderId, title: &str) -> OrderState {
        OrderState {
            id: id.clone(),
            title: title.to_string(),
            standing: OrderStanding::Working,
            reason: words::condition(Station::Intake, &Condition::Running),
        }
    }
}

/// Why an issue waits for the user's click.
pub fn not_released(why: NotReleased) -> &'static str {
    match why {
        NotReleased::LabelsOff => t("Labels gelten in diesem Projekt nicht als Freigabe."),
        NotReleased::NoLabel => t("Das Issue trägt das Label nicht."),
        NotReleased::UnknownPerson => t("Wer das Label gesetzt hat, ist nicht bekannt."),
        NotReleased::UnknownRole => t("Welche Rolle die Person hat, die das Label gesetzt hat, ist nicht bekannt."),
        NotReleased::BelowMaintainer => t("Das Label hat niemand ab der Rolle Maintainer gesetzt."),
        NotReleased::TextChanged => t("Titel oder Text haben sich geändert, seit das Label gesetzt wurde."),
        NotReleased::UnknownEdits => {
            t("Ob sich Titel oder Text geändert haben, seit das Label gesetzt wurde, ist nicht bekannt.")
        }
        NotReleased::NotAsked => t("Der Dienst hat noch nicht geantwortet, wer das Label gesetzt hat."),
    }
}

/// Why the user's release was not taken.
pub fn release_refusal(why: &ReleaseRefusal) -> String {
    match why {
        ReleaseRefusal::NoFactory => no_factory().into(),
        ReleaseRefusal::BelowMaintainer { by: Some(by) } => tf(
            "Das Konto {} hat in diesem Projekt nicht die Rolle Maintainer und kann keine Issues freigeben.",
            &[by],
        ),
        ReleaseRefusal::BelowMaintainer { by: None } => {
            t("Das angemeldete Konto hat in diesem Projekt nicht die Rolle Maintainer und kann keine Issues freigeben.")
                .into()
        }
        ReleaseRefusal::TextChanged => {
            t("Das Issue hat sich geändert, seit du es gelesen hast. Lies es noch einmal und gib es dann frei.").into()
        }
        ReleaseRefusal::NotOpen => t("Das Issue ist nicht mehr offen.").into(),
        ReleaseRefusal::Failed { message } => message.clone(),
    }
}

/// Why an automation got no order.
pub fn no_order(why: &NoOrder) -> String {
    match why {
        NoOrder::NoFactory => no_factory().into(),
        NoOrder::StillOpen { title, .. } => tf("Der Auftrag „{}“ dieser Automation ist noch offen.", &[title]),
        NoOrder::NothingReleased => t("Kein freigegebenes Issue wartet auf einen Auftrag.").into(),
        NoOrder::Refused { problems } => {
            let problems: Vec<String> = problems.iter().map(super::problem).collect();
            problems.join(" ")
        }
        NoOrder::Failed { message } => message.clone(),
    }
}

fn no_factory() -> &'static str {
    t("Die Software Factory läuft für diesen Ordner nicht. Vertraue dem Ordner und öffne ihn einmal.")
}

/// Who released an order's issue and how.
pub fn released_by(release: &IssueRelease) -> String {
    match (&release.by, release.how) {
        (Some(by), ReleaseHow::Click) => tf("Freigegeben von {}", &[by]),
        (Some(by), ReleaseHow::Label) => tf("Freigegeben von {} mit dem Label", &[by]),
        (None, _) => t("Von dir freigegeben").into(),
    }
}
