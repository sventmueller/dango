//! One connection: where it goes, what it is for, what agents may do with it and what they did.

use ide_connectors::own;
use ide_connectors::wire::{ActionView, Connected, Kind, Listed};
use ide_ui_common::style::{PAGE_HEADING, space, symbol};
use ide_ui_common::util::{label, ns, set_action, set_label, symbol_button};
use ide_ui_common::{build, paint};
use ide_ui_settings::day_and_time;
use ide_ui_settings::form::{self, Row};
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSFont, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::list::{problem, status_symbol};
use super::{ConnectorsPage, Shown};
use crate::words::{self, Choice};

/// How many uses show before the user asks for all.
const USES: usize = 20;
const NAME: f64 = 240.0;

impl ConnectorsPage {
    pub(super) fn detail(&self, shown: &Shown, looked: &Connected) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let mut views = vec![self.title(looked)];
        views.extend(shown.problem.as_deref().map(|why| problem(mtm, why)));
        views.extend(self.hold(&looked.listed));
        views.push(self.about(looked));
        views.push(form::heading(mtm, t("Aktionen")));
        if looked.actions.is_empty() {
            views.push(form::note(mtm, t("Der Dienst bietet keine Aktionen an.")));
        } else {
            let rows = looked.actions.iter().enumerate();
            let rows: Vec<Row> = rows
                .map(|(place, action)| self.action_row(&looked.listed.kind, place, action))
                .collect();
            views.push(form::grid(mtm, &rows));
        }
        if !looked.permits.is_empty() {
            self.permits(looked, &mut views);
            let back = build::button(mtm, t("Alle Freigaben zurücknehmen"), self, sel!(ideConnectorsForget:));
            views.push(back.into_super().into_super());
        }
        self.uses(shown.all_uses, looked, &mut views);
        views.push(self.last(looked));
        views
    }

    /// What agents may do for good, those of this server apart from those of each other one.
    fn permits(&self, looked: &Connected, views: &mut Vec<Retained<NSView>>) {
        let mtm = self.mtm();
        let own = looked.permits.iter().filter(|permit| permit.server.is_none());
        let own = own.map(|permit| {
            let nothing = NSView::new(mtm);
            build::fixed_width(&nothing, 0.0);
            Row::new(mtm, &words::permit(&looked.listed.kind, permit), &nothing)
        });
        let own: Vec<Row> = own.collect();
        if !own.is_empty() {
            views.push(form::heading(mtm, t("Immer erlaubt")));
            views.push(form::grid(mtm, &own));
        }
        let others = looked.permits.iter().enumerate().filter_map(|(place, permit)| {
            let words = words::permit_elsewhere(&looked.listed.kind, permit, permit.server.as_ref()?);
            let back = build::button(mtm, t("Freigabe zurücknehmen"), self, sel!(ideConnectorsTakeFrom:));
            back.setTag(isize::try_from(place).unwrap_or(-1));
            set_label(&back, Some(&format!("{} {words}", t("Freigabe zurücknehmen"))));
            Some(Row::new(mtm, &words, &back))
        });
        let others: Vec<Row> = others.collect();
        if !others.is_empty() {
            views.push(form::heading(mtm, t("Anderen Servern immer erlaubt")));
            views.push(form::grid(mtm, &others));
            views.push(form::note(
                mtm,
                t("Gilt für jeden Agenten des anderen Servers, auch nachts für seine Automationen. Alles andere fragt dich jedes Mal."),
            ));
        }
    }

    fn title(&self, looked: &Connected) -> Retained<NSView> {
        let mtm = self.mtm();
        let (listed, words) = (&looked.listed, t("Zurück zur Liste"));
        let name = "chevron.backward";
        let back = symbol_button(mtm, name, words, symbol::LARGE, Some(self), sel!(ideConnectorsBack:));
        build::fixed_width(&back, 28.0);
        build::fixed_height(&back, 28.0);
        let title = label(mtm, &listed.name);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(PAGE_HEADING)));
        let status = words::status(listed);
        let state = label(mtm, &status.text);
        let views: [&NSView; 5] = [&back, &title, &build::spacer(mtm), &status_symbol(mtm, &status), &state];
        let row = build::row(mtm, space::M, &views);
        build::fixed_width(&row, form::WIDTH);
        row.into_super()
    }

    /// The line of a connection the block list holds back.
    fn hold(&self, listed: &Listed) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let hold = listed.hold.as_ref()?;
        let end: Retained<NSView> = if words::can_lift(listed) {
            self.lift_button(listed, 0).into_super().into_super()
        } else {
            let nothing = NSView::new(mtm);
            build::fixed_width(&nothing, 0.0);
            nothing
        };
        let sign = status_symbol(mtm, &words::status(listed));
        let row = Row::new(mtm, &hold.words(), &end).before(&sign);
        Some(form::grid(mtm, &[row]))
    }

    fn about(&self, looked: &Connected) -> Retained<NSView> {
        let mtm = self.mtm();
        let listed = &looked.listed;
        let name = NSTextField::textFieldWithString(&ns(&listed.name), mtm);
        set_action(&name, self, sel!(ideConnectorsName:));
        build::fixed_width(&name, NAME);
        let address = form::value(mtm, &listed.address);
        address.setSelectable(true);
        address.setTextColor(Some(&paint::text_muted()));
        let place = if listed.kind == Kind::Program {
            t("Befehl")
        } else if words::is_file(listed) {
            t("Datei")
        } else {
            t("Adresse")
        };
        let mut rows = vec![Row::new(mtm, t("Name"), &name), Row::new(mtm, place, &address)];
        if let Some(why) = words::status(listed).why {
            let why = form::value(mtm, &why);
            rows.push(Row::new(mtm, t("Letzter Fehler"), &why));
        }
        if let Some(why) = words::unchecked(listed) {
            let unchecked = form::value(mtm, why);
            rows.push(Row::new(mtm, t("Nicht geprüft"), &unchecked));
        }
        let titles = [t("Alle Projekte"), t("Ausgewählte Projekte")];
        let some = usize::from(listed.projects.is_some());
        let reach = form::popup(mtm, (self, sel!(ideConnectorsReach:)), titles, some);
        rows.push(Row::new(mtm, t("Gilt für"), &reach));
        if let Some(chosen) = &listed.projects {
            for (place, project) in self.projects().iter().enumerate() {
                let switch = form::switch(mtm, self, sel!(ideConnectorsProject:), chosen.contains(project));
                switch.setTag(isize::try_from(place).unwrap_or(-1));
                let folder = project.display().to_string();
                rows.push(Row::new(mtm, &words::project_name(project), &switch).detail(mtm, &folder));
            }
        }
        form::grid(mtm, &rows)
    }

    fn action_row(&self, kind: &Kind, place: usize, action: &ActionView) -> Row {
        let mtm = self.mtm();
        let choices = Choice::of(action);
        let now = choices.iter().position(|choice| *choice == Choice::now(action));
        let titles = choices.iter().map(|choice| choice.title());
        let popup = form::popup(mtm, (self, sel!(ideConnectorsSetting:)), titles, now.unwrap_or(0));
        popup.setTag(isize::try_from(place).unwrap_or(-1));
        let title = own::title(kind, &action.name, action.title.as_deref());
        let about = own::about(kind, &action.name, &action.description);
        let row = Row::new(mtm, title, &popup).detail(mtm, words::action_detail(action));
        if let Some(caption) = row.caption()
            && !about.is_empty()
        {
            caption.setToolTip(Some(&ns(about)));
        }
        row
    }

    fn uses(&self, all: bool, looked: &Connected, views: &mut Vec<Retained<NSView>>) {
        let mtm = self.mtm();
        views.push(form::heading(mtm, t("Letzte Aufrufe")));
        if looked.uses.is_empty() {
            views.push(form::note(mtm, t("Noch kein Agent hat den Dienst genutzt.")));
            return;
        }
        let most = if all { looked.uses.len() } else { USES };
        let rows = looked.uses.iter().take(most).map(|used| {
            let (what, ended) = words::used(&looked.listed.kind, used, &day_and_time(used.at));
            let ended = form::note_field(mtm, &ended, form::CONTROLS);
            Row::new(mtm, &what, &ended)
        });
        views.push(form::grid(mtm, &rows.collect::<Vec<_>>()));
        if looked.uses.len() > most {
            let title = tf("Alle {} anzeigen", &[&looked.uses.len().to_string()]);
            let more = build::button(mtm, &title, self, sel!(ideConnectorsAllUses:));
            views.push(more.into_super().into_super());
        }
    }

    fn last(&self, looked: &Connected) -> Retained<NSView> {
        let mtm = self.mtm();
        let again = build::button(mtm, t("Neu anmelden …"), self, sel!(ideConnectorsSignIn:));
        let part = build::button(mtm, t("Trennen …"), self, sel!(ideConnectorsDisconnect:));
        part.setHasDestructiveAction(true);
        set_label(&part, Some(&format!("{} {}", t("Trennen …"), looked.listed.name)));
        // Neither a program of the user's own nor a feed or a file has anything to sign in to.
        let signs_in = !matches!(looked.listed.kind, Kind::Program | Kind::Feed) && !words::is_file(&looked.listed);
        again.setHidden(!signs_in);
        again.setEnabled(!words::is_blocked(&looked.listed));
        let line = build::row(mtm, space::M, &[&again, &build::spacer(mtm), &part]);
        build::fixed_width(&line, form::WIDTH);
        let apart = build::column(mtm, space::NONE, &[&line]);
        apart.setEdgeInsets(build::insets(space::GROUP, 0.0, 0.0, 0.0));
        apart.into_super()
    }
}
