//! The list of services: the connected ones, those set up elsewhere on this Mac and those the server knows.

use ide_connectors::recipe::Topic;
use ide_connectors::wire::{Kind, List, Listed, State};
use ide_ui_common::style::{space, symbol};
use ide_ui_common::util::{ns, set_action, set_label, symbol_at, symbol_button};
use ide_ui_common::{build, paint};
use ide_ui_settings::form::{self, Row};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSImageView, NSPopUpButton, NSSearchField, NSStackView, NSView};
use splat_i18n::{t, tf};

use super::{ConnectorsPage, Shown};
use crate::found::Found;
use crate::host::Server;
use crate::words::{self, Mood, Status};

/// The controls above the list.
pub(super) struct Head {
    pub(super) row: Retained<NSStackView>,
    servers: Retained<NSPopUpButton>,
    topic: Retained<NSPopUpButton>,
    search: Retained<NSSearchField>,
}

/// What the user narrows the list to.
pub(super) struct Query {
    topic: Option<Topic>,
    words: String,
}

impl Query {
    fn shows(&self, topic: Option<Topic>, name: &str, address: &str) -> bool {
        // One of the user's own has no topic, so it only shows among all.
        (self.topic.is_none() || topic == self.topic) && words::matches(&self.words, name, address)
    }

    fn is_all(&self) -> bool {
        self.topic.is_none() && self.words.trim().is_empty()
    }
}

impl Head {
    pub(super) fn new(page: &ConnectorsPage) -> Head {
        let mtm = page.mtm();
        let names = page.with(|shown| {
            shown
                .servers
                .iter()
                .map(|server| server.name.clone())
                .collect::<Vec<_>>()
        });
        let servers = form::popup(mtm, (page, sel!(ideConnectorsServer:)), names, 0);
        set_label(&servers, Some(t("Server")));
        let topics = std::iter::once(t("Alle Themen")).chain(words::TOPICS.map(words::topic));
        let topic = form::popup(mtm, (page, sel!(ideConnectorsQuery:)), topics, 0);
        set_label(&topic, Some(t("Thema")));
        let search = NSSearchField::new(mtm);
        search.setPlaceholderString(Some(&ns(t("Dienste suchen"))));
        set_label(&search, Some(t("Dienste suchen")));
        set_action(&search, page, sel!(ideConnectorsQuery:));
        let row = build::row(mtm, space::M, &[&servers, &topic, &search]);
        build::fixed_width(&row, form::WIDTH);
        Head {
            row,
            servers,
            topic,
            search,
        }
    }

    pub(super) fn offer(&self, servers: &[Server], chosen: Option<&str>) {
        self.servers.removeAllItems();
        for server in servers {
            self.servers.addItemWithTitle(&ns(&server.name));
        }
        let place = servers.iter().position(|server| server.key.as_deref() == chosen);
        form::choose(&self.servers, place.unwrap_or(0));
    }

    /// Takes back what the user narrowed the list to.
    pub(super) fn show_all(&self) {
        form::choose(&self.topic, 0);
        self.search.setStringValue(&ns(""));
    }

    pub(super) fn query(&self) -> Query {
        let topic = usize::try_from(self.topic.indexOfSelectedItem()).unwrap_or(0);
        Query {
            topic: topic.checked_sub(1).and_then(|place| words::TOPICS.get(place).copied()),
            words: self.search.stringValue().to_string(),
        }
    }
}

/// The symbol of a connection's `status`, whose words stand beside it.
pub(super) fn status_symbol(mtm: MainThreadMarker, status: &Status) -> Retained<NSImageView> {
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at(status.symbol, &status.text, symbol::LARGE).as_deref());
    let colour = match status.mood {
        Mood::Good => paint::green(),
        Mood::Warning => paint::orange(),
        Mood::Open => paint::icon_muted(),
    };
    image.setContentTintColor(Some(&colour));
    ide_ui_common::util::hide_from_voiceover(&image);
    image
}

/// A problem as a red line.
pub(super) fn problem(mtm: MainThreadMarker, why: &str) -> Retained<NSView> {
    let problem = form::problem(mtm);
    problem.setStringValue(&ns(why));
    problem.setHidden(false);
    problem.into_super().into_super()
}

impl ConnectorsPage {
    pub(super) fn list(&self, shown: &Shown, query: &Query) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let mut views = Vec::new();
        views.extend(shown.problem.as_deref().map(|why| problem(mtm, why)));
        let Some(list) = &shown.list else {
            if views.is_empty() {
                views.push(form::note(mtm, t("Lädt …")));
            }
            return views;
        };
        let topic_of = |listed: &Listed| {
            match listed.kind {
                Kind::Mail => return Some(Topic::Mail),
                Kind::Database => return Some(Topic::Data),
                _ => {}
            }
            let recipe = listed.recipe.as_ref()?;
            list.offered
                .iter()
                .find(|offered| offered.id == *recipe)
                .map(|offered| offered.topic)
        };
        let connected = (list.connections.iter().enumerate())
            .filter(|(_, listed)| query.shows(topic_of(listed), &listed.name, &listed.address))
            .map(|(place, listed)| self.connected_row(place, listed));
        let mut any = self.add(&mut views, t("Verbunden"), connected.collect());
        // What is set up on this Mac says nothing of what another machine reaches.
        let found = (shown.found.iter().enumerate())
            .filter(|_| shown.server.is_none())
            .filter(|(_, found)| !list.connections.iter().any(|listed| listed.address == found.address()))
            .filter(|(_, found)| query.shows(None, &found.name, &found.address()))
            .map(|(place, found)| self.found_row(place, found));
        any |= self.add(&mut views, t("Auf diesem Mac eingerichtet"), found.collect());
        let mut offered: Vec<Row> = (list.offered.iter().enumerate())
            .filter(|(_, offered)| query.shows(Some(offered.topic), &offered.name, &offered.address))
            .map(|(place, offered)| {
                let recipe = Some(&offered.id);
                let is_connected = list.connections.iter().any(|listed| listed.recipe.as_ref() == recipe);
                let title = if is_connected {
                    t("Weiteres Konto …")
                } else {
                    t("Verbinden …")
                };
                let button = self.button(title, &offered.name, sel!(ideConnectorsConnect:), place);
                Row::new(mtm, &offered.name, &button).detail(mtm, &words::offered(offered))
            })
            .collect();
        offered.extend(self.own_kinds(list, query));
        any |= self.add(&mut views, t("Verfügbar"), offered);
        if !any && !query.is_all() {
            views.push(form::note(mtm, t("Kein Dienst passt zur Suche.")));
        }
        views.push(form::note(
            mtm,
            t("Agenten in allen Threads nutzen verbundene Dienste sofort. Bevor sie etwas ändern oder senden, wirst du jedes Mal gefragt."),
        ));
        let own = build::button(mtm, t("Eigenen Dienst hinzufügen …"), self, sel!(ideConnectorsOwn:));
        let line = build::row(mtm, space::M, &[&build::spacer(mtm), &own]);
        build::fixed_width(&line, form::WIDTH);
        views.push(line.into_super());
        if query.is_all() {
            self.models(shown, &mut views);
        }
        views
    }

    /// The connections of the app itself, which need no recipe.
    fn own_kinds(&self, list: &List, query: &Query) -> Vec<Row> {
        let mtm = self.mtm();
        let has_mail = list.connections.iter().any(|listed| listed.kind == Kind::Mail);
        let kinds = [
            (
                (Some(Topic::Mail), t("Postfach"), "imap smtp e-mail"),
                tf(
                    "Mails lesen und senden über IMAP und SMTP · von {}",
                    &[ide_product::NAME],
                ),
                if has_mail {
                    t("Weiteres Konto …")
                } else {
                    t("Verbinden …")
                },
                sel!(ideConnectorsMail:),
            ),
            (
                (None, t("Feed"), "rss atom"),
                tf(
                    "Neuigkeiten einer Website über RSS oder Atom · von {}",
                    &[ide_product::NAME],
                ),
                t("Verbinden …"),
                sel!(ideConnectorsFeed:),
            ),
            (
                (Some(Topic::Data), t("Datenbank"), "postgresql postgres sqlite sql"),
                tf(
                    "PostgreSQL und SQLite abfragen, auf Wunsch auch ändern · von {}",
                    &[ide_product::NAME],
                ),
                t("Verbinden …"),
                sel!(ideConnectorsDatabase:),
            ),
            (
                (None, t("Web-API"), ""),
                tf(
                    "Beliebiger Dienst per Adresse und Schlüssel · von {}",
                    &[ide_product::NAME],
                ),
                t("Verbinden …"),
                sel!(ideConnectorsWeb:),
            ),
        ];
        let shown = kinds
            .into_iter()
            .filter(|((topic, name, words), ..)| query.shows(*topic, name, words));
        shown
            .map(|((_, name, _), about, title, action)| {
                Row::new(mtm, name, &self.button(title, name, action, 0)).detail(mtm, &about)
            })
            .collect()
    }

    /// Adds the section `title` of `rows`; whether there are any.
    fn add(&self, views: &mut Vec<Retained<NSView>>, title: &str, rows: Vec<Row>) -> bool {
        if rows.is_empty() {
            return false;
        }
        let mtm = self.mtm();
        views.push(form::heading(mtm, title));
        views.push(form::grid(mtm, &rows));
        true
    }

    /// The button of a row, which VoiceOver reads with the service it is for.
    pub(super) fn button(&self, title: &str, service: &str, action: Sel, place: usize) -> Retained<NSButton> {
        let button = build::button(self.mtm(), title, self, action);
        button.setTag(isize::try_from(place).unwrap_or(-1));
        set_label(&button, Some(&format!("{title}: {service}")));
        button
    }

    pub(super) fn lift_button(&self, listed: &Listed, place: usize) -> Retained<NSButton> {
        self.button(t("Verbindung freigeben"), &listed.name, sel!(ideConnectorsLift:), place)
    }

    fn connected_row(&self, place: usize, listed: &Listed) -> Row {
        let mtm = self.mtm();
        let words = tf("Einzelheiten zu {}", &[&listed.name]);
        let name = "chevron.right";
        let more = symbol_button(mtm, name, &words, symbol::SMALL, Some(self), sel!(ideConnectorsLook:));
        more.setTag(isize::try_from(place).unwrap_or(-1));
        build::fixed_width(&more, 28.0);
        build::fixed_height(&more, 28.0);
        let lift = words::can_lift(listed).then(|| self.lift_button(listed, place));
        let again = (listed.state == State::SignIn && !words::is_blocked(listed))
            .then(|| self.button(t("Neu anmelden …"), &listed.name, sel!(ideConnectorsSignIn:), place));
        let buttons = [lift.as_ref(), again.as_ref(), Some(&more)].into_iter().flatten();
        let end = form::line(mtm, &buttons.map(|button| &***button as &NSView).collect::<Vec<_>>());
        Row::new(mtm, &listed.name, &end)
            .detail(mtm, &words::connected(listed))
            .before(&status_symbol(mtm, &words::status(listed)))
    }

    fn found_row(&self, place: usize, found: &Found) -> Row {
        let mtm = self.mtm();
        let button = self.button(t("Dienst übernehmen …"), &found.name, sel!(ideConnectorsAdopt:), place);
        let detail = tf("Bei {} eingerichtet · {}", &[found.source.name(), &found.address()]);
        Row::new(mtm, &found.name, &button).detail(mtm, &detail)
    }
}
