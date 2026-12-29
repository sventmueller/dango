//! The sheet's window with its fields, of which only those the service needs show.

use std::path::PathBuf;

use ide_connectors::address;
use ide_connectors::wire::{Database, Key, Mailbox};
use ide_core::explain::Explained;
use ide_ui_common::style::{self, space, symbol};
use ide_ui_common::util::{fixed_size, ns, set_label};
use ide_ui_common::{build, paint, scale};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSFont, NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSImageView, NSPopUpButton,
    NSProgressIndicator, NSScrollView, NSSecureTextField, NSStackView, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use ide_ui_settings::form::sheet::{self, FIELD, INSET, WIDTH};

use super::app::AppFields;
use super::database::{self, DatabaseFields, rights};
use super::mail::{MailFields, recipients};
use super::{ConnectSheet, Stage, Subject};
use crate::mailbox::takes_no_password;
use crate::words;

/// How the service is reached, which decides on the fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// The sheet knows it.
    Known,
    Address,
    Program,
    Web,
    Mail,
    Feed,
    Postgres,
    Sqlite,
}

const WAYS: [Way; 3] = [Way::Address, Way::Program, Way::Web];

/// The rows of the grid in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Way,
    Engine,
    Name,
    Host,
    Database,
    Login,
    File,
    Address,
    Command,
    Variables,
    Redirect,
    ClientId,
    ClientSecret,
    Header,
    Key,
    Advice,
    MailHint,
    Imap,
    Smtp,
    User,
    Allowed,
    Server,
    Reach,
    Writable,
    Rights,
    Cost,
    Data,
}

const LINES: [Line; 27] = [
    Line::Way,
    Line::Engine,
    Line::Name,
    Line::Host,
    Line::Database,
    Line::Login,
    Line::File,
    Line::Address,
    Line::Command,
    Line::Variables,
    Line::Redirect,
    Line::ClientId,
    Line::ClientSecret,
    Line::Header,
    Line::Key,
    Line::Advice,
    Line::MailHint,
    Line::Imap,
    Line::Smtp,
    Line::User,
    Line::Allowed,
    Line::Server,
    Line::Reach,
    Line::Writable,
    Line::Rights,
    Line::Cost,
    Line::Data,
];

pub(super) struct Fields {
    pub(super) window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    note: Retained<NSTextField>,
    grid: Retained<NSGridView>,
    way: Retained<NSPopUpButton>,
    name: Retained<NSTextField>,
    address: Retained<NSTextField>,
    command: Retained<NSTextField>,
    variables: Retained<NSTextView>,
    header: Retained<NSTextField>,
    key: Retained<NSSecureTextField>,
    pub(super) app: AppFields,
    mail: MailFields,
    pub(super) database: DatabaseFields,
    reach: Retained<NSPopUpButton>,
    rights: Retained<NSTextField>,
    /// Who gets the data.
    data: Retained<NSTextField>,
    status: Retained<NSStackView>,
    done: Retained<NSImageView>,
    spinner: Retained<NSProgressIndicator>,
    said: Retained<NSTextField>,
    problem: Retained<NSTextField>,
    cancel: Retained<NSButton>,
    go: Retained<NSButton>,
}

fn text(mtm: MainThreadMarker, words: &str) -> Retained<NSTextField> {
    let text = build::wrapping(mtm, words);
    text.setPreferredMaxLayoutWidth(FIELD);
    build::fixed_width(&text, FIELD);
    text
}

pub(in crate::page) fn field(mtm: MainThreadMarker, value: &str, example: &str, name: &str) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(value), mtm);
    field.setPlaceholderString(Some(&ns(example)));
    set_label(&field, Some(name));
    build::fixed_width(&field, FIELD);
    field
}

/// The field of a program's variables, a line each.
fn variables(mtm: MainThreadMarker) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(FIELD, 54.0));
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setRichText(false);
    view.setAutomaticQuoteSubstitutionEnabled(false);
    view.setAutomaticDashSubstitutionEnabled(false);
    view.setFont(Some(&style::mono(style::CODE)));
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(&view));
    fixed_size(&scroll, FIELD, 54.0);
    (scroll, view)
}

fn title(subject: &Subject) -> String {
    match subject {
        Subject::Offered(offered) => tf("{} verbinden", &[&offered.name]),
        Subject::Web => tf("{} verbinden", &[t("Web-API")]),
        Subject::Mail => tf("{} verbinden", &[t("Postfach")]),
        Subject::Feed => tf("{} verbinden", &[t("Feed")]),
        Subject::Database => tf("{} verbinden", &[t("Datenbank")]),
        Subject::Own => t("Eigenen Dienst hinzufügen").to_owned(),
        Subject::Found(found) => tf("{} übernehmen", &[&found.name]),
        Subject::Again(listed) => tf("Neu bei {} anmelden", &[&listed.name]),
    }
}

/// The menus and fields before they stand in the grid.
struct Made {
    way: Retained<NSPopUpButton>,
    name: Retained<NSTextField>,
    address: Retained<NSTextField>,
    command: Retained<NSTextField>,
    box_of_variables: Retained<NSScrollView>,
    variables: Retained<NSTextView>,
    header: Retained<NSTextField>,
    key: Retained<NSSecureTextField>,
    /// What the key is called.
    key_name: &'static str,
    app: AppFields,
    mail: MailFields,
    database: DatabaseFields,
    reach: Retained<NSPopUpButton>,
    server: Retained<NSTextField>,
    rights: Retained<NSTextField>,
    cost: Retained<NSTextField>,
    data: Retained<NSTextField>,
}

impl Made {
    fn new(sheet: &ConnectSheet) -> Made {
        let mtm = sheet.mtm();
        let ivars = sheet.ivars();
        let (name, cost) = match &ivars.subject {
            Subject::Offered(offered) => {
                let cost = words::price(offered.cost, &offered.name);
                (offered.name.as_str(), cost.unwrap_or_default())
            }
            Subject::Found(found) => (found.name.as_str(), String::new()),
            Subject::Again(listed) => (listed.name.as_str(), String::new()),
            Subject::Web | Subject::Mail | Subject::Feed | Subject::Database | Subject::Own => ("", String::new()),
        };
        let ways = [t("MCP-Server im Netz"), t("Programm auf dem Server"), t("Web-API")];
        let way = ide_ui_settings::form::popup(mtm, (sheet, sel!(ideConnectWay:)), ways, 0);
        let reach = NSPopUpButton::new(mtm);
        let fixed = [t("Alle Projekte").to_owned(), t("Noch kein Projekt").to_owned()];
        let projects = ivars.projects.iter().map(|project| words::project_name(project));
        let menu = reach.menu();
        for title in fixed.into_iter().chain(projects) {
            // Straight into the menu, as the button drops a title it has already and two projects may share a name.
            let entry = ide_ui_common::util::item(mtm, &title, None, "");
            if let Some(menu) = &menu {
                menu.addItem(&entry);
            }
        }
        let is_off = matches!(&ivars.subject, Subject::Found(found) if !found.on);
        reach.selectItemAtIndex(isize::from(is_off));
        let key = NSSecureTextField::new(mtm);
        let is_mail = sheet.is_mail();
        let key_name = if is_mail || sheet.is_database() {
            t("Passwort")
        } else {
            t("Schlüssel")
        };
        set_label(&key, Some(key_name));
        build::fixed_width(&key, FIELD);
        let (box_of_variables, variables) = variables(mtm);
        box_of_variables.setToolTip(Some(&ns(t("Je Zeile eine Variable als NAME=Wert"))));
        let example = if is_mail { "name@example.com" } else { "https://" };
        let address = field(mtm, "", example, t("Adresse"));
        let rights = match &ivars.subject {
            Subject::Feed => t("Lesen: einmal je Projekt erlauben."),
            _ => t("Lesen: einmal je Projekt erlauben. Ändern und Senden: jedes Mal fragen."),
        };
        // SAFETY: The sheet keeps the field, and the field its delegate as a zeroing weak reference.
        unsafe { address.setDelegate(Some(sheet.as_field_delegate())) };
        Made {
            way,
            name: field(mtm, name, t("Name in der Liste"), t("Name")),
            address,
            command: field(mtm, "", "npx -y @example/server", t("Befehl")),
            box_of_variables,
            variables,
            header: field(mtm, "Authorization", "Authorization", t("Kopfzeile")),
            key,
            key_name,
            app: AppFields::new(mtm),
            mail: MailFields::new(sheet),
            database: DatabaseFields::new(sheet),
            reach,
            server: text(mtm, &ivars.place),
            rights: text(mtm, rights),
            cost: text(mtm, &cost),
            data: text(mtm, ""),
        }
    }

    fn view(&self, line: Line) -> (&'static str, Retained<NSView>) {
        let field = |field: &NSTextField| objc2::Message::retain(field).into_super().into_super();
        match line {
            Line::Way => (t("Art"), self.way.clone().into_super().into_super().into_super()),
            Line::Name => (t("Name"), field(&self.name)),
            Line::Address => (t("Adresse"), field(&self.address)),
            Line::Command => (t("Befehl"), field(&self.command)),
            Line::Variables => (t("Variablen"), self.box_of_variables.clone().into_super()),
            Line::Header => (t("Kopfzeile"), field(&self.header)),
            Line::Engine => (t("Art"), self.database.engine_view()),
            Line::Host => (t("Datenbankserver"), self.database.host_view()),
            Line::Database => (t("Datenbank"), self.database.database_view()),
            Line::Login => (t("Benutzername"), self.database.user_view()),
            Line::File => (t("Datei"), self.database.path_view()),
            Line::Advice => ("", self.database.advice_view()),
            Line::Writable => (t("Änderungen"), self.database.writable_view()),
            Line::Redirect => (t("Rückkehradresse"), self.app.redirect_view()),
            Line::ClientId => (t("Client-ID"), self.app.id_view()),
            Line::ClientSecret => (t("Client-Secret"), self.app.secret_view()),
            Line::Key => (self.key_name, field(&self.key)),
            Line::MailHint => ("", self.mail.hint_view()),
            Line::Imap => (t("Empfang (IMAP)"), self.mail.imap_view()),
            Line::Smtp => (t("Versand (SMTP)"), self.mail.smtp_view()),
            Line::User => (t("Benutzername"), self.mail.user_view()),
            Line::Allowed => (t("Erlaubte Absender"), self.mail.allowed_view()),
            Line::Reach => (t("Gilt für"), self.reach.clone().into_super().into_super().into_super()),
            Line::Server => (t("Server"), field(&self.server)),
            Line::Rights => (t("Berechtigungen"), field(&self.rights)),
            Line::Cost => (t("Kosten"), field(&self.cost)),
            Line::Data => (t("Daten"), field(&self.data)),
        }
    }
}

fn grid(mtm: MainThreadMarker, made: &Made) -> Retained<NSGridView> {
    let grid = sheet::grid(mtm);
    for (place, line) in LINES.into_iter().enumerate() {
        let (words, view) = made.view(line);
        sheet::add_line(&grid, words, &view);
        if line == Line::Variables {
            let row = grid.rowAtIndex(isize::try_from(place).unwrap_or(0));
            row.setRowAlignment(NSGridRowAlignment::None);
            row.setYPlacement(NSGridCellPlacement::Top);
        }
    }
    grid
}

impl Fields {
    pub(super) fn new(sheet: &ConnectSheet) -> Fields {
        let mtm = sheet.mtm();
        let made = Made::new(sheet);
        let words = title(&sheet.ivars().subject);
        let heading = build::wrapping(mtm, &words);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        heading.setPreferredMaxLayoutWidth(WIDTH);
        let note = ide_ui_settings::form::note_field(mtm, "", WIDTH);
        let grid = grid(mtm, &made);
        let spinner = build::spinner(mtm, NSControlSize::Small);
        let done = NSImageView::new(mtm);
        done.setImage(ide_ui_common::util::symbol_at("checkmark.circle.fill", "", symbol::LARGE).as_deref());
        done.setContentTintColor(Some(&paint::green()));
        ide_ui_common::util::hide_from_voiceover(&done);
        let said = build::wrapping(mtm, "");
        said.setPreferredMaxLayoutWidth(WIDTH - 40.0);
        let status = build::row(mtm, space::M, &[&spinner, &done, &said]);
        let problem = ide_ui_settings::form::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let cancel = build::button(mtm, t("Abbrechen"), sheet, sel!(ideConnectCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let go = build::button(mtm, "", sheet, sel!(ideConnectGo:));
        go.setKeyEquivalent(&ns("\r"));
        let buttons = build::row(mtm, space::M, &[&build::spacer(mtm), &cancel, &go]);
        build::fixed_width(&buttons, WIDTH);
        let content = build::column(
            mtm,
            space::SECTION,
            &[&heading, &note, &grid, &status, &problem, &buttons],
        );
        scale::set_room_after(&content, space::S, &heading);
        content.setEdgeInsets(build::even_insets(INSET));
        // A column keeps no room at its trailing edge by its insets alone.
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = sheet::window(mtm);
        window.setTitle(&ns(&words));
        window.setContentView(Some(&content));
        scale::follow(&content);
        Fields {
            window,
            content,
            note,
            grid,
            way: made.way,
            name: made.name,
            address: made.address,
            command: made.command,
            variables: made.variables,
            header: made.header,
            key: made.key,
            app: made.app,
            mail: made.mail,
            database: made.database,
            reach: made.reach,
            rights: made.rights,
            data: made.data,
            status,
            done,
            spinner,
            said,
            problem,
            cancel,
            go,
        }
    }

    pub(super) fn way(&self) -> Way {
        let place = usize::try_from(self.way.indexOfSelectedItem()).unwrap_or(0);
        WAYS.get(place).copied().unwrap_or(Way::Address)
    }

    pub(super) fn name(&self) -> String {
        self.name.stringValue().to_string().trim().to_owned()
    }

    pub(super) fn address(&self) -> Result<String, Explained> {
        let address = self.address.stringValue().to_string().trim().to_owned();
        if address.is_empty() || address == "https://" {
            return Err(Explained(t("Gib die Adresse des Dienstes ein.").to_owned()));
        }
        let is_whole = address.contains("://");
        Ok(if is_whole {
            address
        } else {
            format!("https://{address}")
        })
    }

    pub(super) fn command(&self) -> String {
        self.command.stringValue().to_string()
    }

    pub(super) fn variables(&self) -> String {
        self.variables.string().to_string()
    }

    /// The key as it is typed; none where the field is empty.
    pub(super) fn key(&self) -> Option<Key> {
        let value = self.key.stringValue().to_string();
        (!value.trim().is_empty()).then(|| words::key(&self.header.stringValue().to_string(), &value))
    }

    /// The password as it is typed; none where the field is empty.
    pub(super) fn password(&self) -> Option<Key> {
        let value = self.key.stringValue().to_string();
        (!value.is_empty()).then(|| Key {
            header: "Password".to_owned(),
            value,
        })
    }

    pub(super) fn mailbox(&self) -> Result<Mailbox, Explained> {
        let draft = self.mail.draft(self.address.stringValue().to_string());
        draft.mailbox().map_err(|(_, why)| why)
    }

    pub(super) fn typed_database(&self) -> Result<Database, Explained> {
        self.database.draft().database().map_err(|(_, why)| why)
    }

    /// Puts the focus into the field that keeps a mailbox or a database from being connected.
    pub(super) fn point_out(&self, sheet: &ConnectSheet) {
        if sheet.is_database() {
            let wrong = self.database.draft().database().err();
            let wrong = wrong.filter(|_| matches!(sheet.way(), Way::Postgres | Way::Sqlite));
            let field: &NSTextField = wrong.map_or(&self.key, |(field, _)| self.database.field(field));
            self.window.makeFirstResponder(Some(field));
            return;
        }
        if !sheet.is_mail() {
            return;
        }
        let draft = self.mail.draft(self.address.stringValue().to_string());
        let field: &NSTextField = match draft.mailbox() {
            Err((field, _)) if sheet.way() == Way::Mail => self.mail.wrong(field).unwrap_or(&self.address),
            _ => &self.key,
        };
        self.window.makeFirstResponder(Some(field));
    }

    /// The projects picked among `projects`; none for all.
    pub(super) fn projects(&self, projects: &[PathBuf]) -> Option<Vec<PathBuf>> {
        match usize::try_from(self.reach.indexOfSelectedItem()).unwrap_or(0) {
            0 => None,
            1 => Some(Vec::new()),
            place => Some(projects.get(place - 2).cloned().into_iter().collect()),
        }
    }

    pub(super) fn ask_for_key(&self, header: &str) {
        self.header.setStringValue(&ns(header));
        self.window.makeFirstResponder(Some(&self.key));
    }

    /// Shows the sheet as far as it got.
    pub(super) fn show(&self, sheet: &ConnectSheet) {
        let ivars = sheet.ivars();
        let (stage, way) = (sheet.stage(), sheet.way());
        let is_done = matches!(stage, Stage::Done(_));
        if way == Way::Mail {
            self.mail.follow(&self.address.stringValue().to_string());
        }
        for (place, line) in LINES.into_iter().enumerate() {
            let shows = !is_done && self.shows(sheet, way, line);
            self.grid
                .rowAtIndex(isize::try_from(place).unwrap_or(0))
                .setHidden(!shows);
        }
        self.grid.setHidden(is_done);
        let asks = stage == Stage::Asking;
        let fields: [&objc2_app_kit::NSControl; 7] = [
            &self.way,
            &self.name,
            &self.address,
            &self.command,
            &self.header,
            &self.key,
            &self.reach,
        ];
        for field in fields {
            field.setEnabled(asks);
        }
        self.app.enable(asks);
        self.mail.enable(asks);
        self.database.enable(asks);
        if matches!(way, Way::Postgres | Way::Sqlite) {
            self.rights.setStringValue(&ns(rights(&self.database.draft())));
        }
        self.variables.setEditable(asks);
        self.note.setStringValue(&ns(&self.about(sheet)));
        self.note.setHidden(is_done);
        self.data.setStringValue(&ns(&self.recipients(sheet)));
        let said = match &stage {
            Stage::Asking => String::new(),
            Stage::Working => t("Die Verbindung wird geprüft …").to_owned(),
            Stage::Browser => t("Melde dich im Browser an. Danach geht es hier weiter.").to_owned(),
            Stage::Done(_) => t("Verbunden. Agenten können den Dienst ab sofort nutzen.").to_owned(),
        };
        self.said.setStringValue(&ns(&said));
        self.status.setHidden(asks);
        self.done.setHidden(!is_done);
        build::spin(&self.spinner, !asks && !is_done);
        self.spinner.setHidden(asks || is_done);
        // The hint under the password says why.
        let is_refused = way == Way::Mail && takes_no_password(&self.address.stringValue().to_string());
        let problem = ivars.problem.borrow();
        self.problem
            .setStringValue(&ns(problem.as_deref().filter(|_| !is_refused).unwrap_or_default()));
        self.problem.setHidden(problem.is_none() || is_refused);
        self.go.setTitle(&ns(&sheet.verb()));
        self.go.setEnabled((asks && !is_refused) || is_done);
        self.cancel.setHidden(is_done);
        self.fit();
    }

    fn shows(&self, sheet: &ConnectSheet, way: Way, line: Line) -> bool {
        let subject = &sheet.ivars().subject;
        let is_again = matches!(subject, Subject::Again(_));
        match line {
            Line::Way => matches!(subject, Subject::Own),
            Line::Name if way == Way::Mail => false,
            Line::Engine | Line::Writable => matches!(way, Way::Postgres | Way::Sqlite),
            Line::Host | Line::Database | Line::Login | Line::Advice => way == Way::Postgres,
            Line::File => way == Way::Sqlite,
            Line::MailHint => way == Way::Mail && self.mail.has_hint(),
            Line::Imap | Line::Smtp | Line::User | Line::Allowed => way == Way::Mail,
            Line::Name | Line::Server | Line::Reach | Line::Rights | Line::Data => !is_again,
            Line::Address => matches!(way, Way::Address | Way::Web | Way::Mail | Way::Feed),
            Line::Command | Line::Variables => way == Way::Program,
            Line::Redirect | Line::ClientId | Line::ClientSecret => sheet.ivars().needs_client.get(),
            // A recipe's service says itself which header it takes.
            Line::Header if sheet.is_mail() || sheet.is_database() => false,
            Line::Header => {
                (sheet.ivars().needs_key.get() && !matches!(subject, Subject::Offered(_))) || way == Way::Web
            }
            Line::Key => sheet.ivars().needs_key.get() || way == Way::Web || sheet.may_take_password(),
            Line::Cost => matches!(subject, Subject::Offered(offered) if words::price(offered.cost, "").is_some()),
        }
    }

    /// The text under the title.
    fn about(&self, sheet: &ConnectSheet) -> String {
        let ivars = sheet.ivars();
        if ivars.needs_consent.get() {
            return t("Dieser Server hat keinen Schlüsselbund und bewahrt Anmeldungen in einer Datei auf, die Agenten dort lesen könnten. Solange er welche hat, startet er keine Aufträge mit Codex, denn Codex liest den ganzen Benutzerordner.").to_owned();
        }
        if ivars.needs_client.get() {
            let app = t(
                "Der Dienst nimmt nur Apps an, die er kennt. Lege dort in deinem Konto eine App mit dieser Rückkehradresse an und trage ihre Client-ID hier ein.",
            );
            return if ivars.needs_key.get() {
                format!(
                    "{app} {}",
                    t("Stattdessen reicht auch ein Schlüssel, den du dort angelegt hast.")
                )
            } else {
                app.to_owned()
            };
        }
        match (&ivars.subject, sheet.way()) {
            (Subject::Found(found), _) => tf(
                "Der Dienst ist bei {} eingerichtet. Danach nutzen ihn alle Agenten, mit Rückfragen und ohne dass sie den Zugang sehen.",
                &[found.source.name()],
            ),
            (Subject::Again(_), _) => t("Projekte, Aktionen und Freigaben bleiben, wie du sie eingestellt hast.").to_owned(),
            (Subject::Own, Way::Program) => t("Das Programm läuft auf dem Server mit deinen Rechten. Nimm nur eines, dem du vertraust.").to_owned(),
            (Subject::Mail, _) => t("Agenten lesen Mails, ohne etwas im Postfach zu ändern. In einem Thread wirst du vor jedem Senden gefragt.").to_owned(),
            (Subject::Feed, _) => t("Agenten und Automationen lesen die Einträge eines RSS- oder Atom-Feeds. Eine Anmeldung braucht er nicht.").to_owned(),
            (Subject::Database, _) => t("Agenten fragen die Datenbank mit SQL ab. Ändern können sie nur, wenn du es hier erlaubst.").to_owned(),
            (Subject::Own | Subject::Web, Way::Web) => {
                t("Agenten senden Anfragen an diese Adresse, der Schlüssel bleibt ihnen verborgen. Niemand hat den Dienst geprüft.").to_owned()
            }
            (Subject::Own, _) => t("Niemand hat diesen Dienst geprüft. Jede Aktion gilt als Änderung, bis du sie auf „Lesen“ stellst.").to_owned(),
            (Subject::Offered(offered), _) if !offered.checked => {
                format!("{} {}", t("Danach können Agenten den Dienst nutzen."), words::untried())
            }
            _ => t("Danach können Agenten den Dienst nutzen.").to_owned(),
        }
    }

    fn recipients(&self, sheet: &ConnectSheet) -> String {
        let to = match &sheet.ivars().subject {
            Subject::Offered(offered) => Some(address::host_of(&offered.address).to_owned()),
            Subject::Found(found) if found.is_program() => None,
            Subject::Found(found) => Some(address::host_of(&found.address()).to_owned()),
            Subject::Mail => return recipients(&self.mail.draft(String::new())),
            Subject::Feed => return t("Einträge gehen an den Anbieter des Agenten, der sie liest.").to_owned(),
            Subject::Database => return database::recipients(&self.database.draft()),
            Subject::Web | Subject::Own | Subject::Again(_) => None,
        };
        match to {
            Some(to) => tf(
                "Sie gehen an {} und an den Anbieter des Agenten, der den Dienst nutzt.",
                &[&to],
            ),
            None => t("Sie gehen an den Dienst und an den Anbieter des Agenten, der ihn nutzt.").to_owned(),
        }
    }

    fn fit(&self) {
        sheet::fit(&self.window, &self.content);
    }
}
