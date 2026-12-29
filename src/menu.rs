use ide_core::explain::Explain;
use ide_keymap::Keymap;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuDelegate, NSMenuItem};
use splat_i18n::{t, tf};

use crate::util::{item, ns, separator, submenu, tagged};
use crate::window::AppContext;
use crate::window::Panel;

/// The shortcuts from the user's keymap, by command.
struct Keys(Keymap);

impl Keys {
    fn get(&self, command: &str) -> String {
        self.0.key(command).unwrap_or("").to_string()
    }
}

/// Builds the menu bar with the user's shortcuts; `shows_shortcuts` follows the menus that change as they open.
pub(crate) fn install(
    app: &NSApplication,
    cx: &AppContext,
    shows_shortcuts: &ProtocolObject<dyn NSMenuDelegate>,
    mtm: MainThreadMarker,
) {
    let path = Keymap::user_path();
    let (keymap, problems) = Keymap::load(&path);
    let unreadable = (!problems.is_empty())
        .then(|| ide_keymap::read_entries(&path).err())
        .flatten()
        .and_then(|error| {
            let why = error.explain();
            error.migrated().is_none().then_some(why)
        });
    for problem in problems {
        crate::diag::report("keybindings", problem);
    }
    shortcuts_readable(cx, unreadable.as_deref());
    *cx.keymap().borrow_mut() = keymap.clone();
    let keys = Keys(keymap);
    let main = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(""));
    let (window_item, window_menu) = window_menu(mtm, &keys);
    let (help_item, help_menu) = help_menu(mtm);
    let view_item = crate::editor::with_view_items(mtm, view_menu(mtm, &keys));
    let view_item = crate::terminal::with_view_items(mtm, view_item, shows_shortcuts);
    let edit_item = edit_menu(mtm, &keys);
    #[cfg(feature = "dictation")]
    if let Some(menu) = edit_item.submenu() {
        menu.addItem(&separator(mtm));
        let shortcut = keys.get("dictation.toggle");
        menu.addItem(&ide_ui_dictation::menu_item(cx.dictation(), mtm, &shortcut));
    }
    for menu in [view_item.submenu(), edit_item.submenu()].into_iter().flatten() {
        menu.setDelegate(Some(shows_shortcuts));
    }
    window_menu.setDelegate(Some(shows_shortcuts));
    for entry in [
        app_menu(app, mtm, &keys),
        file_menu(shows_shortcuts, cx, mtm, &keys),
        edit_item,
        crate::markdown::format_menu(mtm, &|command| keys.get(command)),
        view_item,
        go_menu(mtm, &keys, cx.navigation()),
        crate::editor::predict::with_menu_items(mtm, code_menu(mtm, &keys)),
        ide_ui_git::menu(cx.git(), mtm),
        crate::tasks::with_menu_items(
            mtm,
            crate::tests_panel::with_menu_items(
                mtm,
                crate::debug::menu(cx, mtm, &|command| keys.get(command)),
                &|command| keys.get(command),
            ),
            cx.tasks(),
        ),
        crate::containers_panel::menu(mtm),
        window_item,
        help_item,
    ] {
        main.addItem(&entry);
    }
    app.setMainMenu(Some(&main));
    app.setWindowsMenu(Some(&window_menu));
    app.setHelpMenu(Some(&help_menu));
}

/// Hides AppKit's own "Tableiste ausblenden" in the view `menu`, since the tab bar always shows and gives way to the
/// panes' bars only when the window is split; whether `menu` is the view menu.
pub(crate) fn hide_tab_bar_toggle(menu: &NSMenu) -> bool {
    let items = menu.itemArray();
    if !items.iter().any(|entry| entry.action() == Some(sel!(ideShowPanel:))) {
        return false;
    }
    for entry in items.iter().filter(|entry| entry.action() == Some(sel!(toggleTabBar:))) {
        entry.setHidden(true);
    }
    true
}

/// Points AppKit's "Alle Fenster zusammenführen" in the window `menu` at the window's own, as AppKit's leaves tabs
/// behind once a tab group gave one up; whether `menu` is the window menu.
pub(crate) fn own_merge(menu: &NSMenu) -> bool {
    let items = menu.itemArray();
    if !items
        .iter()
        .any(|entry| entry.action() == Some(sel!(ideNextWorkspace:)))
    {
        return false;
    }
    for entry in items
        .iter()
        .filter(|entry| entry.action() == Some(sel!(mergeAllWindows:)))
    {
        // SAFETY: Without a target the item sends its action along the responder chain, where the window answers it.
        unsafe { entry.setAction(Some(sel!(ideMergeAllWindows:))) };
    }
    true
}

fn app_menu(app: &NSApplication, mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let name = ide_product::NAME;
    let (services_item, services) = submenu(mtm, t("Dienste"), vec![]);
    app.setServicesMenu(Some(&services));
    let about = item(mtm, &tf("Über {}", &[name]), Some(sel!(ideShowAbout:)), "");
    submenu(
        mtm,
        name,
        std::iter::once(about)
            .chain([
                separator(mtm),
                item(
                    mtm,
                    t("Einstellungen …"),
                    Some(sel!(ideShowSettings:)),
                    &keys.get("app.settings"),
                ),
                item(
                    mtm,
                    &tf("Befehl „{}“ installieren …", &[ide_product::COMMAND]),
                    Some(sel!(ideInstallCommand:)),
                    "",
                ),
                separator(mtm),
                item(
                    mtm,
                    t("Sichere Tastatureingabe"),
                    Some(sel!(ideSecureKeyboardEntry:)),
                    &keys.get("terminal.secureKeyboardEntry"),
                ),
                separator(mtm),
                services_item,
                separator(mtm),
                item(mtm, &tf("{} ausblenden", &[name]), Some(sel!(hide:)), "cmd+h"),
                item(
                    mtm,
                    t("Andere ausblenden"),
                    Some(sel!(hideOtherApplications:)),
                    "alt+cmd+h",
                ),
                item(mtm, t("Alle einblenden"), Some(sel!(unhideAllApplications:)), ""),
                separator(mtm),
                item(mtm, &tf("{} beenden", &[name]), Some(sel!(terminate:)), "cmd+q"),
            ])
            .collect(),
    )
    .0
}

fn file_menu(
    lists_recent: &ProtocolObject<dyn NSMenuDelegate>,
    cx: &AppContext,
    mtm: MainThreadMarker,
    keys: &Keys,
) -> Retained<NSMenuItem> {
    let (recent_item, recent_menu) = submenu(mtm, t("Zuletzt geöffnet"), vec![]);
    recent_menu.setDelegate(Some(lists_recent));
    let entry = |title: &str, action: Sel, command: &str| item(mtm, title, Some(action), &keys.get(command));
    let orders = crate::leitstand_ui::file_items(mtm, &|command| keys.get(command), cx.factory_ui());
    submenu(
        mtm,
        t("Ablage"),
        vec![
            entry(t("Neue Datei"), sel!(ideNewFile:), "file.new"),
            entry(t("Neues Fenster"), sel!(ideNewWindow:), "window.new"),
            entry(t("Neuer Tab …"), sel!(ideNewTab:), "tab.new"),
            entry(t("Neues Terminal"), sel!(ideNewTerminal:), "terminal.new"),
            entry(
                t("Geschlossenen Tab wieder öffnen"),
                sel!(ideReopenClosedTab:),
                "tab.reopen",
            ),
            entry(t("Ordner öffnen …"), sel!(ideOpenFolder:), "project.open"),
            item(
                mtm,
                t("Ordner auf entferntem Rechner öffnen …"),
                Some(sel!(ideOpenRemoteFolder:)),
                "",
            ),
            item(mtm, t("Server hinzufügen …"), Some(sel!(ideAddServer:)), ""),
            recent_item,
            entry(t("Schnell öffnen …"), sel!(ideQuickOpen:), "project.quickOpen"),
            separator(mtm),
            item(
                mtm,
                t("Nachricht an die Zentrale …"),
                Some(sel!(ideMessageCentral:)),
                "",
            ),
            entry(t("Entwurf senden"), sel!(ideSendDraft:), "central.sendDraft"),
            item(mtm, t("Datei an Entwurf anhängen …"), Some(sel!(ideAttachToDraft:)), ""),
            item(mtm, t("Entwurf verwerfen …"), Some(sel!(ideDiscardDraft:)), ""),
        ]
        .into_iter()
        .chain(orders)
        .chain(ide_ui_automation::file_items(mtm, cx.automation()))
        .chain([
            separator(mtm),
            entry(t("Sichern"), sel!(ideSave:), "file.save"),
            entry(t("Sichern unter …"), sel!(ideSaveAs:), "file.saveAs"),
            item(mtm, t("Lokaler Verlauf …"), Some(sel!(ideLocalHistory:)), ""),
            separator(mtm),
        ])
        .chain(crate::markdown::file_items(mtm))
        .chain([
            separator(mtm),
            entry(t("Tab schließen"), sel!(ideCloseTab:), "tab.close"),
            entry(t("Fenster schließen"), sel!(ideCloseWindow:), "window.close"),
        ])
        .collect(),
    )
    .0
}

fn edit_menu(mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let items = vec![
        item(mtm, t("Widerrufen"), Some(sel!(undo:)), "cmd+z"),
        item(mtm, t("Wiederholen"), Some(sel!(redo:)), "shift+cmd+z"),
        separator(mtm),
        item(mtm, t("Ausschneiden"), Some(sel!(cut:)), "cmd+x"),
        item(mtm, t("Kopieren"), Some(sel!(copy:)), "cmd+c"),
        crate::terminal::copy_formatted_item(mtm),
        item(mtm, t("Einsetzen"), Some(sel!(paste:)), "cmd+v"),
        crate::markdown::paste_plain_item(mtm, &|command| keys.get(command)),
        item(mtm, t("Löschen"), Some(sel!(delete:)), ""),
        item(mtm, t("Alles auswählen"), Some(sel!(selectAll:)), "cmd+a"),
        separator(mtm),
        find_menu(mtm, keys),
        separator(mtm),
        item(
            mtm,
            t("Kommentar ein/aus"),
            Some(sel!(ideToggleComment:)),
            &keys.get("edit.toggleComment"),
        ),
        item(
            mtm,
            t("Gehe zu Zeile …"),
            Some(sel!(ideGoToLine:)),
            &keys.get("edit.goToLine"),
        ),
        item(
            mtm,
            t("Plan kommentieren …"),
            Some(sel!(idePlanComment:)),
            &keys.get("plan.comment"),
        ),
        separator(mtm),
        item(
            mtm,
            t("Terminal leeren"),
            Some(sel!(termClear:)),
            &keys.get("terminal.clear"),
        ),
    ];
    let items = [items, crate::terminal::block_items(mtm)].concat();
    submenu(mtm, t("Bearbeiten"), items).0
}

/// The find commands of text views, which NSTextView's find bar answers, and the search of the window's folder.
fn find_menu(mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let find = |title: &str, tag: isize, key: &str| tagged(mtm, title, sel!(performTextFinderAction:), key, tag);
    submenu(
        mtm,
        t("Suchen"),
        vec![
            find(t("Suchen …"), 1, "cmd+f"),
            find(t("Suchen und ersetzen …"), 12, "alt+cmd+f"),
            item(
                mtm,
                t("Im Projekt suchen …"),
                Some(sel!(ideSearchProject:)),
                &keys.get("project.search"),
            ),
            find(t("Weitersuchen"), 2, "cmd+g"),
            find(t("Rückwärts suchen"), 3, "shift+cmd+g"),
            find(t("Auswahl suchen"), 7, "cmd+e"),
        ],
    )
    .0
}

fn view_menu(mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let panels = Panel::ALL.map(|panel| {
        let shortcut = keys.get(&format!("panel.{}", panel.id()));
        tagged(mtm, panel.title(), sel!(ideShowPanel:), &shortcut, panel.tag())
    });
    submenu(
        mtm,
        t("Darstellung"),
        [
            vec![
                crate::palette::menu_item(mtm, &keys.get("view.commandPalette")),
                separator(mtm),
            ],
            panels.to_vec(),
            vec![
                separator(mtm),
                item(
                    mtm,
                    t("Claude fokussieren"),
                    Some(sel!(ideFocusClaude:)),
                    &keys.get("agent.focus"),
                ),
                item(
                    mtm,
                    t("Subagenten dieser Sitzung"),
                    Some(sel!(ideShowSessionSubagents:)),
                    "",
                ),
                item(
                    mtm,
                    t("Hintergrundprozesse dieser Sitzung"),
                    Some(sel!(ideShowSessionBackground:)),
                    "",
                ),
                separator(mtm),
                item(
                    mtm,
                    t("Zeilenumbruch"),
                    Some(sel!(ideToggleWrap:)),
                    &keys.get("view.wrap"),
                ),
                item(
                    mtm,
                    t("Leerzeichen anzeigen"),
                    Some(sel!(ideToggleWhitespace:)),
                    &keys.get("view.whitespace"),
                ),
                item(
                    mtm,
                    t("Vorschau daneben ein-/ausblenden"),
                    Some(sel!(ideShowPreview:)),
                    &keys.get("view.preview"),
                ),
                separator(mtm),
                pane_menu(mtm, keys),
                item(
                    mtm,
                    t("Seitenleiste ein-/ausblenden"),
                    Some(sel!(toggleSidebar:)),
                    &keys.get("sidebar.toggle"),
                ),
                item(
                    mtm,
                    t("Inspektor ein-/ausblenden"),
                    Some(sel!(ideToggleInspector:)),
                    &keys.get("view.inspector"),
                ),
                separator(mtm),
                item(
                    mtm,
                    t("Adresse öffnen …"),
                    Some(sel!(ideBrowserFocusAddress:)),
                    &keys.get("browser.focusAddress"),
                ),
                item(
                    mtm,
                    t("Seite neu laden"),
                    Some(sel!(ideBrowserReload:)),
                    &keys.get("browser.reload"),
                ),
                item(mtm, t("Zurück"), Some(sel!(ideBrowserBack:)), &keys.get("browser.back")),
                item(
                    mtm,
                    t("Vorwärts"),
                    Some(sel!(ideBrowserForward:)),
                    &keys.get("browser.forward"),
                ),
                separator(mtm),
                item(
                    mtm,
                    t("Symbolleiste ausblenden"),
                    Some(sel!(toggleToolbarShown:)),
                    "alt+cmd+t",
                ),
                item(mtm, t("Vollbildmodus"), Some(sel!(toggleFullScreen:)), "ctrl+cmd+f"),
            ],
        ]
        .concat(),
    )
    .0
}

/// Places in the code, which the language server of the editor in front knows.
fn go_menu(mtm: MainThreadMarker, keys: &Keys, navigation: &crate::state::panels::Navigation) -> Retained<NSMenuItem> {
    let entry = |title: &str, action: Sel, command: &str| item(mtm, title, Some(action), &keys.get(command));
    let navigator = crate::navigation::navigator(navigation, mtm);
    let [back, forward] = crate::navigation::actions().map(|(title, action, command)| {
        let entry = entry(title, action, command);
        crate::util::set_target(&entry, &navigator);
        entry
    });
    submenu(
        mtm,
        t("Gehe zu"),
        vec![
            back,
            forward,
            separator(mtm),
            entry(t("Gehe zu Definition"), sel!(ideDefinition:), "code.definition"),
            item(mtm, t("Gehe zu Implementierung"), Some(sel!(ideImplementation:)), ""),
            item(mtm, t("Gehe zu Typdefinition"), Some(sel!(ideTypeDefinition:)), ""),
            item(mtm, t("Gehe zu Deklaration"), Some(sel!(ideDeclaration:)), ""),
            entry(t("Verwendungen suchen"), sel!(ideReferences:), "code.references"),
            entry(t("Gehe zu Symbol …"), sel!(ideSymbols:), "code.symbols"),
            entry(
                t("Gehe zu Symbol im Projekt …"),
                sel!(ideProjectSymbols:),
                "project.symbols",
            ),
            separator(mtm),
            entry(t("Aufrufhierarchie"), sel!(ideCallHierarchy:), "code.callHierarchy"),
            item(mtm, t("Typhierarchie"), Some(sel!(ideTypeHierarchy:)), ""),
            separator(mtm),
            entry(t("Nächstes Problem"), sel!(ideNextProblem:), "code.nextProblem"),
            entry(
                t("Vorheriges Problem"),
                sel!(idePreviousProblem:),
                "code.previousProblem",
            ),
        ],
    )
    .0
}

/// What the editor in front does to the code: the language server's commands, folding and further carets.
fn code_menu(mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let entry = |title: &str, action: Sel, command: &str| item(mtm, title, Some(action), &keys.get(command));
    submenu(
        mtm,
        t("Editor"),
        vec![
            entry(t("Vervollständigen"), sel!(ideComplete:), "code.complete"),
            entry(t("Info zum Symbol"), sel!(ideHover:), "code.hover"),
            item(mtm, t("Parameter zeigen"), Some(sel!(ideSignatureHelp:)), ""),
            item(mtm, t("Snippets bearbeiten …"), Some(sel!(ideEditSnippets:)), ""),
            separator(mtm),
            entry(t("Schnellkorrektur …"), sel!(ideQuickFix:), "code.quickFix"),
            item(mtm, t("Refactoring …"), Some(sel!(ideRefactor:)), ""),
            item(mtm, t("Quellaktionen …"), Some(sel!(ideSourceActions:)), ""),
            separator(mtm),
            entry(t("Umbenennen …"), sel!(ideRename:), "code.rename"),
            entry(t("Dokument formatieren"), sel!(ideFormat:), "code.format"),
            entry(t("Mit AI umschreiben …"), sel!(ideRewrite:), "edit.rewrite"),
            separator(mtm),
            entry(t("Bereich einklappen"), sel!(ideFold:), "edit.fold"),
            entry(t("Bereich ausklappen"), sel!(ideUnfold:), "edit.unfold"),
            entry(t("Alle einklappen"), sel!(ideFoldAll:), "edit.foldAll"),
            entry(t("Alle ausklappen"), sel!(ideUnfoldAll:), "edit.unfoldAll"),
            separator(mtm),
            entry(t("Auswahl erweitern"), sel!(ideGrowSelection:), "edit.expandSelection"),
            entry(
                t("Auswahl verkleinern"),
                sel!(ideShrinkSelection:),
                "edit.shrinkSelection",
            ),
            separator(mtm),
            item(
                mtm,
                t("Im Browser-Tab öffnen"),
                Some(sel!(ideOpenPageInBrowserTab:)),
                "",
            ),
            separator(mtm),
            item(mtm, t("Minimap"), Some(sel!(ideToggleMinimap:)), ""),
            item(mtm, t("Sticky Scroll"), Some(sel!(ideToggleStickyScroll:)), ""),
            item(mtm, t("Vim-Modus"), Some(sel!(ideToggleVimMode:)), ""),
            separator(mtm),
            lines_menu(mtm, keys),
            separator(mtm),
        ]
        .into_iter()
        .chain(caret_items(mtm, keys))
        .collect(),
    )
    .0
}

/// The commands on whole lines of the editor in front.
fn lines_menu(mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let entry = |title: &str, action: Sel, command: &str| item(mtm, title, Some(action), &keys.get(command));
    submenu(
        mtm,
        t("Zeilen"),
        vec![
            entry(
                t("Zeilen nach oben verschieben"),
                sel!(ideMoveLinesUp:),
                "edit.moveLinesUp",
            ),
            entry(
                t("Zeilen nach unten verschieben"),
                sel!(ideMoveLinesDown:),
                "edit.moveLinesDown",
            ),
            separator(mtm),
            entry(t("Zeilen duplizieren"), sel!(ideDuplicateLines:), "edit.duplicateLines"),
            entry(t("Zeilen löschen"), sel!(ideDeleteLines:), "edit.deleteLines"),
            entry(t("Zeilen verbinden"), sel!(ideJoinLines:), "edit.joinLines"),
            separator(mtm),
            entry(t("Zeilen aufsteigend sortieren"), sel!(ideSortLines:), "edit.sortLines"),
            entry(
                t("Zeilen absteigend sortieren"),
                sel!(ideSortLinesDescending:),
                "edit.sortLinesDescending",
            ),
            entry(
                t("Doppelte Zeilen entfernen"),
                sel!(ideRemoveRepeatedLines:),
                "edit.removeRepeatedLines",
            ),
        ],
    )
    .0
}

/// The commands that give the editor in front further carets.
fn caret_items(mtm: MainThreadMarker, keys: &Keys) -> [Retained<NSMenuItem>; 4] {
    [
        (
            t("Cursor darüber hinzufügen"),
            sel!(ideAddCaretAbove:),
            "edit.addCaretAbove",
        ),
        (
            t("Cursor darunter hinzufügen"),
            sel!(ideAddCaretBelow:),
            "edit.addCaretBelow",
        ),
        (
            t("Nächstes Vorkommen hinzufügen"),
            sel!(ideAddNextOccurrence:),
            "edit.addNextOccurrence",
        ),
        (
            t("Alle Vorkommen auswählen"),
            sel!(ideSelectAllOccurrences:),
            "edit.selectAllOccurrences",
        ),
    ]
    .map(|(title, action, command)| item(mtm, title, Some(action), &keys.get(command)))
}

/// The commands on the panes of a window tab.
fn pane_menu(mtm: MainThreadMarker, keys: &Keys) -> Retained<NSMenuItem> {
    let entry = |title: &str, action, command: &str| item(mtm, title, Some(action), &keys.get(command));
    submenu(
        mtm,
        t("Bereiche"),
        vec![
            entry(t("Rechts teilen"), sel!(ideSplitRight:), "pane.splitRight"),
            entry(t("Unten teilen"), sel!(ideSplitBelow:), "pane.splitBelow"),
            separator(mtm),
            entry(t("Nächster Tab im Bereich"), sel!(ideNextPaneTab:), "pane.nextTab"),
            entry(
                t("Vorheriger Tab im Bereich"),
                sel!(idePreviousPaneTab:),
                "pane.previousTab",
            ),
            entry(t("Bereich maximieren"), sel!(ideZoomPane:), "pane.zoom"),
            separator(mtm),
            entry(t("Bereich schließen"), sel!(ideClosePane:), "pane.close"),
        ],
    )
    .0
}

fn window_menu(mtm: MainThreadMarker, keys: &Keys) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    submenu(
        mtm,
        t("Fenster"),
        vec![
            item(mtm, t("Im Dock ablegen"), Some(sel!(performMiniaturize:)), "cmd+m"),
            item(mtm, t("Zoomen"), Some(sel!(performZoom:)), ""),
            separator(mtm),
            item(
                mtm,
                t("Nächsten Tab zeigen"),
                Some(sel!(ideNextTab:)),
                &keys.get("tab.next"),
            ),
            item(
                mtm,
                t("Vorherigen Tab zeigen"),
                Some(sel!(idePreviousTab:)),
                &keys.get("tab.previous"),
            ),
            item(
                mtm,
                t("Zum nächsten Bereich"),
                Some(sel!(ideFocusNextPanel:)),
                &keys.get("window.nextPanel"),
            ),
            separator(mtm),
            item(mtm, t("Zentrale zeigen"), Some(sel!(ideShowCentral:)), ""),
            item(mtm, t("Aufgaben der Zentrale"), Some(sel!(ideCentralTasks:)), ""),
            item(mtm, t("Automationen der Zentrale"), Some(sel!(ideCentralPlans:)), ""),
            item(
                mtm,
                t("Neuer Arbeitsbereich …"),
                Some(sel!(ideNewWorkspace:)),
                &keys.get("workspace.new"),
            ),
            item(
                mtm,
                t("Nächsten Arbeitsbereich zeigen"),
                Some(sel!(ideNextWorkspace:)),
                &keys.get("workspace.next"),
            ),
            item(
                mtm,
                t("Vorherigen Arbeitsbereich zeigen"),
                Some(sel!(idePreviousWorkspace:)),
                &keys.get("workspace.previous"),
            ),
            separator(mtm),
            item(mtm, t("Alle nach vorne bringen"), Some(sel!(arrangeInFront:)), ""),
        ]
        .into_iter()
        .chain(tab_stand_ins(mtm))
        .collect(),
    )
}

fn help_menu(mtm: MainThreadMarker) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    submenu(
        mtm,
        t("Hilfe"),
        vec![
            item(mtm, t("Problem melden …"), Some(sel!(ideReportProblem:)), ""),
            item(mtm, t("Funktion vorschlagen …"), Some(sel!(ideSuggestFeature:)), ""),
            item(
                mtm,
                &tf("{} auf GitHub", &[ide_product::NAME]),
                Some(sel!(ideOpenRepository:)),
                "",
            ),
        ],
    )
}

/// Hidden items with the actions of AppKit's "Show Next Tab" and "Show Previous Tab", so that AppKit adds neither to
/// the Window menu with ⌃Tab and ⌃⇧Tab, which the HIG keeps for moving the focus.
fn tab_stand_ins(mtm: MainThreadMarker) -> [Retained<NSMenuItem>; 2] {
    [sel!(selectNextTab:), sel!(selectPreviousTab:)].map(|action| {
        let entry = item(mtm, "", Some(action), "");
        entry.setHidden(true);
        entry
    })
}

/// Builds the menu bar again, after the shortcuts changed, such as by the sync from another Mac.
pub(crate) fn reinstall(cx: &AppContext, mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    if let Some(delegate) = app.windowsMenu().and_then(|menu| menu.delegate()) {
        install(&app, cx, &delegate, mtm);
    }
    ide_ui_settings::settings_changed(cx.settings());
}

/// Tells the user, once until it can be read again, that `keybindings.json` cannot be read because of `why` and is left
/// alone; `None` says that it can be.
pub(crate) fn shortcuts_readable(cx: &AppContext, why: Option<&str>) {
    let told = cx.settings_sync().shortcuts_unreadable.replace(why.is_some());
    let Some(why) = why.filter(|_| !told).map(str::to_string) else {
        return;
    };
    crate::diag::report("reading the shortcuts", &why);
    crate::util::main_soon(move || {
        if let Some(mtm) = ide_core::main_thread::marker() {
            ide_ui_common::alert::notice(
                mtm,
                "shortcuts-unreadable",
                t("Deine Tastaturkürzel lassen sich nicht lesen."),
                &tf(
                    "{}\n\nBis dahin gelten die üblichen Kürzel, und die Kürzel deiner anderen Macs warten.",
                    &[&why],
                ),
            );
        }
    });
}
