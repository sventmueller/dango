//! The built-in languages on their page of the settings (E545): the list with how each stands, below it the tools of
//! the chosen one with what the app does about them, and the switch for installing without asking.

use std::cell::{Cell, OnceCell, RefCell};

use ide_core::explain::Explained;
use ide_core::settings::Settings;
use ide_lsp::{Language, Row as Tools, Standing};
use ide_ui_common::alert::{Alert, Role, first, text};
use ide_ui_common::paint;
use ide_ui_common::util::{guarded, label, ns, set_action};
use ide_ui_lsp::keys::INSTALL_ON_OPEN;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSPasteboard, NSPasteboardTypeString, NSStackView, NSSwitch, NSTableView, NSTextField,
    NSView,
};
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSSize};
use splat_i18n::{t, tf};

use crate::form::{self, Row};
use crate::model::languages::{Act, ToolLine, button, ready, ready_words, tools};

mod choosing;
mod packaged;
use choosing::Choosing;
use packaged::Packaged;

const LIST_HEIGHT: f64 = 236.0;
const LICENSE_SIZE: NSSize = NSSize::new(520.0, 300.0);

pub(crate) struct Ivars {
    rows: RefCell<Vec<Tools>>,
    /// What the group below the list shows now.
    lines: RefCell<Vec<ToolLine>>,
    /// How many installations ran when the page was last brought up to date.
    running: Cell<usize>,
    /// Who checks and who formats the chosen language.
    choosing: Retained<Choosing>,
    /// The languages of installed extensions.
    packaged: Retained<Packaged>,
    views: OnceCell<Views>,
}

struct Views {
    unasked: Retained<NSSwitch>,
    table: Retained<NSTableView>,
    title: Retained<NSTextField>,
    tools: Retained<NSStackView>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Languages` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDELanguagesSection"]
    #[ivars = Ivars]
    pub(crate) struct Languages;

    unsafe impl NSObjectProtocol for Languages {}

    impl Languages {
        #[unsafe(method(ideLanguagesUnasked:))]
        fn unasked_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let kept = Settings::load_user().set(&INSTALL_ON_OPEN, &form::is_on(sender));
                ide_ui_common::unsaved::kept("saving whether tools install themselves", kept);
                self.refresh();
            });
        }

        #[unsafe(method(ideLanguagesMore:))]
        fn more_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let state = crate::host::host().state();
                ide_ui_extensions::offer(state.extensions(), ide_ui_extensions::Kind::Languages);
            });
        }

        #[unsafe(method(ideLanguagesAct:))]
        fn tool_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let at = sender
                    .and_then(|sender| sender.downcast_ref::<NSButton>())
                    .and_then(|button| usize::try_from(button.tag()).ok());
                let line = at.and_then(|at| self.ivars().lines.borrow().get(at).cloned());
                if let Some(line) = line {
                    self.act(&line);
                }
            });
        }
    }
);

/// What a look at the tools of every language found; an open settings window shows it.
fn found(rows: Vec<Tools>) {
    if let Some(shown) = crate::host::host().state().shown() {
        shown.tools_found(rows);
    }
}

impl Languages {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Languages> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            rows: RefCell::default(),
            lines: RefCell::default(),
            running: Cell::default(),
            choosing: Choosing::new(mtm),
            packaged: Packaged::new(mtm),
            views: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn sections(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let (table, list) = form::table(
            mtm,
            self,
            form::text_rows(
                |me: &Self, _| me.ivars().rows.borrow().len(),
                |me, _, row, column| me.cell(row, column),
            )
            .on_selection(Self::refresh_tools),
            &[(t("Sprache"), 130.0), (t("Stand"), 360.0)],
            LIST_HEIGHT,
        );
        table.setAllowsEmptySelection(false);
        let views = Views {
            unasked: form::switch(mtm, self, sel!(ideLanguagesUnasked:), true),
            table,
            title: label(mtm, ""),
            tools: form::rows_stack(mtm),
        };
        let unasked = Row::new(mtm, t("Fehlende Werkzeuge automatisch laden"), &views.unasked).detail(
            mtm,
            t("Öffnest du in einem vertrauten Ordner eine Datei, lädt die App Sprachserver, Prüfwerkzeug und Formatierer ihrer Sprache in geprüften Fassungen."),
        );
        // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
        let more = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Weitere laden …")), None, None, mtm) };
        set_action(&more, self, sel!(ideLanguagesMore:));
        let [packaged, packaged_list] = self.ivars().packaged.sections();
        let sections = vec![
            form::grid(mtm, &[unasked]),
            form::heading(mtm, t("Eingebaute Sprachen")),
            list,
            form::heading_of(&views.title),
            form::boxed(mtm, &views.tools).into_super(),
            self.ivars().choosing.view(),
            packaged,
            packaged_list,
            more.into_super().into_super(),
        ];
        let _ = self.ivars().views.set(views);
        sections
    }

    /// Looks anew at what is installed.
    pub(crate) fn reload(&self) {
        self.refresh();
        self.ivars().choosing.refresh();
        self.ivars().packaged.refresh();
        ide_ui_lsp::tools_overview(found);
    }

    pub(crate) fn found(&self, rows: Vec<Tools>) {
        *self.ivars().rows.borrow_mut() = rows;
        self.refresh();
    }

    /// The keychain said whether it holds a license key for PHP's server.
    pub(crate) fn license_key_told(&self, answer: Result<bool, Explained>) {
        self.ivars().choosing.key_told(answer);
    }

    /// An installation went on or ended; what is on the disk changes only with its end.
    pub(crate) fn changed(&self) {
        let running = self
            .ivars()
            .rows
            .borrow()
            .iter()
            .flat_map(|row| &row.parts)
            .filter_map(|part| part.install)
            .filter(|what| matches!(ide_ui_lsp::tool_standing(*what), Standing::Running(_)))
            .count();
        let before = self.ivars().running.replace(running);
        if running == 0 || running < before {
            self.reload();
        } else {
            self.refresh();
        }
    }

    fn refresh(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        form::set_on(&views.unasked, Settings::load_user().get(&INSTALL_ON_OPEN));
        let chosen = usize::try_from(views.table.selectedRow()).unwrap_or(0);
        views.table.reloadData();
        if chosen < self.ivars().rows.borrow().len() {
            views
                .table
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(chosen), false);
        }
        self.refresh_tools();
    }

    pub(crate) fn cell(&self, row: usize, column: usize) -> Option<String> {
        let rows = self.ivars().rows.borrow();
        let row = rows.get(row)?;
        Some(match column {
            0 => row.language.name().to_owned(),
            _ => ready_words(
                &ready(row, &ide_ui_lsp::tool_standing),
                Settings::load_user().get(&INSTALL_ON_OPEN),
            ),
        })
    }

    /// Shows the tools of the chosen language, unless they show already as they are.
    fn refresh_tools(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let (language, lines) = {
            let rows = self.ivars().rows.borrow();
            let chosen = usize::try_from(views.table.selectedRow()).ok();
            match chosen.and_then(|chosen| rows.get(chosen)) {
                Some(row) => (Some(row.language.clone()), tools(row, &ide_ui_lsp::tool_standing)),
                None => (None, Vec::new()),
            }
        };
        let name = language.as_ref().map_or("", Language::name).to_owned();
        form::show(&views.title, !lines.is_empty());
        if views.title.stringValue().to_string() != name {
            self.ivars().choosing.show(language);
        }
        if views.title.stringValue().to_string() == name && *self.ivars().lines.borrow() == lines {
            return;
        }
        views.title.setStringValue(&ns(&name));
        for view in views.tools.arrangedSubviews().iter() {
            view.removeFromSuperview();
        }
        let rows: Vec<Row> = lines
            .iter()
            .enumerate()
            .map(|(at, line)| self.tool_row(at, line))
            .collect();
        form::fill(&views.tools, &rows);
        ide_ui_common::scale::follow(&views.tools);
        *self.ivars().lines.borrow_mut() = lines;
    }

    fn tool_row(&self, at: usize, line: &ToolLine) -> Row {
        let mtm = self.mtm();
        let control: Retained<NSView> = match button(line.act()) {
            Some(title) => {
                // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
                let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
                button.setControlSize(NSControlSize::Small);
                button.setTag(isize::try_from(at).unwrap_or(-1));
                set_action(&button, self, sel!(ideLanguagesAct:));
                button.into_super().into_super()
            }
            None => NSView::new(mtm),
        };
        let row = Row::new(mtm, line.title(), &control).detail(mtm, line.detail());
        if line.failed()
            && let Some(detail) = row.detail_field()
        {
            detail.setTextColor(Some(&paint::red()));
        }
        row
    }

    fn act(&self, line: &ToolLine) {
        match *line.act() {
            Act::None => {}
            Act::Install(what) | Act::Retry(what) | Act::Update(what) => {
                ide_ui_lsp::install_tool(what);
            }
            Act::Cancel(what) => ide_ui_lsp::cancel_tool(what),
            Act::Remove(tool) => self.ask_to_remove(tool, line.title()),
            Act::Copy(command) => {
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                board.setString_forType(&ns(command), ide_ui_common::constant!(NSPasteboardTypeString));
            }
        }
        self.refresh();
    }

    fn ask_to_remove(&self, tool: ide_lsp::Tool, name: &str) {
        let Some(window) = self.ivars().views.get().and_then(|views| views.table.window()) else {
            return;
        };
        Alert::new(self.mtm(), &tf("„{}“ entfernen?", &[name]))
            .informative(t(
                "Die App lädt das Werkzeug erst wieder, wenn du es hier installierst oder die App neu startest.",
            ))
            .button(t("Entfernen"), Role::Destructive)
            .button(t("Abbrechen"), Role::Plain)
            .sheet(&window, move |response| {
                if first(response) {
                    ide_ui_lsp::remove_tool(tool);
                }
            });
    }
}

/// Shows the license of `tool` and asks whether the user accepts it (E556).
pub fn ask_license(mtm: MainThreadMarker, tool: ide_lsp::Tool) -> bool {
    let pin = tool.pin();
    let Some(license) = &pin.license else { return true };
    let scroll = text::field(
        mtm,
        LICENSE_SIZE,
        &ide_ui_common::style::small_system(),
        license.text,
        Some(t("Lizenz")),
    );
    let answer = Alert::new(mtm, &tf("Lizenz von {} akzeptieren?", &[pin.name]))
        .informative(&tf(
            "{} ist ein proprietäres Programm. Die App lädt es erst, wenn du seiner Lizenz zustimmst. Einige Funktionen brauchen einen gekauften Schlüssel.",
            &[pin.name],
        ))
        .accessory(&scroll)
        .button(t("Akzeptieren und installieren"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .run_modal();
    first(answer)
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::selftest;
