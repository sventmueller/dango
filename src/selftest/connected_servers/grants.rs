//! What other servers may read here for good, on the page of connectors.

use ide_connectors::rights::Role;
use ide_connectors::wire::{Connected, Kind, Listed, PermitServer, PermitView, State};
use ide_ui_connectors::probe::show_connected;
use ide_ui_settings::probe::{CONNECTORS_TAB, page_view, select_page};
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::NSControl;
use splat_i18n::t;

use super::{LINUX, SCENARIO, act, check, controls, find, finish, pictures, texts_of, wait_until};

fn news() -> Connected {
    let permit = |server: Option<&str>, action: Option<&str>| PermitView {
        role: if server.is_some() { Role::Server } else { Role::Thread },
        project: "/w/backend".into(),
        target: None,
        server: server.map(|name| PermitServer {
            id: name.to_owned(),
            name: name.to_owned(),
        }),
        action: action.map(str::to_owned),
        automation: None,
    };
    Connected {
        listed: Listed {
            id: "news".into(),
            name: "Release-Feed".into(),
            address: "https://releases.example/feed".into(),
            kind: Kind::Feed,
            recipe: None,
            checked: true,
            state: State::Connected,
            projects: None,
            hold: None,
        },
        actions: Vec::new(),
        permits: vec![
            permit(None, None),
            permit(Some(LINUX), Some("read_feed")),
            permit(Some("nas"), None),
        ],
        uses: Vec::new(),
    }
}

fn page_controls() -> Vec<Retained<NSControl>> {
    let mut found = Vec::new();
    if let Some(page) = page_view(CONNECTORS_TAB) {
        controls(&page, &mut found);
    }
    found
}

pub(super) fn shown() {
    select_page(CONNECTORS_TAB);
    wait_until(
        || page_controls().iter().any(|control| show_connected(control, news())),
        |is_shown| {
            let texts = texts_of(page_view(CONNECTORS_TAB));
            let says = |words: &str| texts.iter().any(|text| text.contains(words));
            check(
                "the connection shows what other servers may do for good apart from this one's own agents",
                is_shown && says(t("Immer erlaubt")) && says(t("Anderen Servern immer erlaubt")) && says("backend"),
                format!("{texts:?}"),
            );
            let back = |of: &str| {
                let words = format!("{} {of}", t("Freigabe zurücknehmen"));
                find(page_view(CONNECTORS_TAB), sel!(ideConnectorsTakeFrom:), &words)
            };
            check(
                "each of them can be taken back alone",
                back(LINUX).is_some() && back("nas").is_some(),
                format!("{texts:?}"),
            );
            pictures("connected-servers-grants", &|| {
                if let Some(control) = back("nas") {
                    control.scrollRectToVisible(control.bounds());
                }
            });
            if let Some(control) = find(page_view(CONNECTORS_TAB), sel!(ideConnectorsBack:), "") {
                act(&control);
            }
            finish(SCENARIO);
        },
    );
}
