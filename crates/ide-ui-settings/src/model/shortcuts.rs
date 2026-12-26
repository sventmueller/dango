//! The Shortcuts page without its views: every command with its title in groups as the menu bar has them, and what
//! becomes of the table when the user presses a shortcut for one of them, clears it or takes the default back.

use ide_keymap::{DEFAULTS, Keymap};
use ide_terminal_config::Chord;
use ide_ui_common::workbench::Panel;
use splat_i18n::{t, tf};

/// Commands under one heading.
pub struct Group {
    title: &'static str,
    commands: Vec<Command>,
}

impl Group {
    pub fn title(&self) -> &'static str {
        self.title
    }

    pub fn commands(&self) -> &[Command] {
        &self.commands
    }
}

/// A command of the shortcut table with its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    id: &'static str,
    title: &'static str,
}

impl Command {
    /// The name `keybindings.json` has for it.
    pub fn id(self) -> &'static str {
        self.id
    }

    pub fn title(self) -> &'static str {
        self.title
    }
}

/// Every command of the table this build has, by groups.
pub fn groups() -> Vec<Group> {
    [
        (t("Ablage"), file().to_vec()),
        (t("Bearbeiten"), edit()),
        (t("Format"), format().to_vec()),
        (t("Darstellung"), view()),
        (t("Bereiche"), panes().to_vec()),
        (t("Gehe zu"), go().to_vec()),
        (t("Editor"), code().to_vec()),
        (t("Debuggen"), debug().to_vec()),
        (t("Tests"), tests_of_a_project().to_vec()),
        (t("Software Factory"), orders().to_vec()),
        (t("Terminal"), terminal().to_vec()),
        (t("Browser"), browser().to_vec()),
        (t("Fenster"), window().to_vec()),
    ]
    .into_iter()
    .map(|(title, commands)| Group {
        title,
        commands: commands
            .into_iter()
            .map(|(id, title)| Command {
                id,
                title: without_dots(title),
            })
            .collect(),
    })
    .collect()
}

type Entry = (&'static str, &'static str);

/// A menu's title without the dots that say a question follows.
fn without_dots(title: &'static str) -> &'static str {
    title.trim_end_matches(['…', '.']).trim_end()
}

fn file() -> [Entry; 11] {
    [
        ("file.new", t("Neue Datei")),
        ("window.new", t("Neues Fenster")),
        ("tab.new", t("Neuer Tab …")),
        ("terminal.new", t("Neues Terminal")),
        ("tab.reopen", t("Geschlossenen Tab wieder öffnen")),
        ("project.open", t("Ordner öffnen …")),
        ("project.quickOpen", t("Schnell öffnen …")),
        ("file.save", t("Sichern")),
        ("file.saveAs", t("Sichern unter …")),
        ("tab.close", t("Tab schließen")),
        ("window.close", t("Fenster schließen")),
    ]
}

fn edit() -> Vec<Entry> {
    let mut entries = vec![
        ("edit.pastePlain", t("Als reinen Text einsetzen")),
        ("project.search", t("Im Projekt suchen …")),
        ("edit.toggleComment", t("Kommentar ein/aus")),
        ("edit.goToLine", t("Gehe zu Zeile …")),
        ("plan.comment", t("Plan kommentieren …")),
    ];
    if cfg!(feature = "dictation") {
        entries.push(("dictation.toggle", t("Diktat starten")));
    }
    entries
}

fn format() -> [Entry; 8] {
    [
        ("format.bold", t("Fett")),
        ("format.italic", t("Kursiv")),
        ("format.strikethrough", t("Durchgestrichen")),
        ("format.code", t("Code")),
        ("format.link", t("Link …")),
        ("format.heading1", t("Überschrift 1")),
        ("format.heading2", t("Überschrift 2")),
        ("format.heading3", t("Überschrift 3")),
    ]
}

fn view() -> Vec<Entry> {
    let panels = DEFAULTS.iter().filter_map(|binding| {
        let id = binding.command.strip_prefix("panel.")?;
        let panel = Panel::ALL.into_iter().find(|panel| panel.id() == id)?;
        Some((binding.command, panel.title()))
    });
    std::iter::once(("view.commandPalette", t("Befehlspalette …")))
        .chain(panels)
        .chain([
            ("agent.focus", t("Claude fokussieren")),
            ("view.wrap", t("Zeilenumbruch")),
            ("view.whitespace", t("Leerzeichen anzeigen")),
            ("view.preview", t("Vorschau daneben ein-/ausblenden")),
            ("sidebar.toggle", t("Seitenleiste ein-/ausblenden")),
            ("view.inspector", t("Inspektor ein-/ausblenden")),
        ])
        .collect()
}

fn panes() -> [Entry; 6] {
    [
        ("pane.splitRight", t("Rechts teilen")),
        ("pane.splitBelow", t("Unten teilen")),
        ("pane.nextTab", t("Nächster Tab im Bereich")),
        ("pane.previousTab", t("Vorheriger Tab im Bereich")),
        ("pane.zoom", t("Bereich maximieren")),
        ("pane.close", t("Bereich schließen")),
    ]
}

fn go() -> [Entry; 9] {
    [
        ("go.back", t("Zurück")),
        ("go.forward", t("Vorwärts")),
        ("code.definition", t("Gehe zu Definition")),
        ("code.references", t("Verwendungen suchen")),
        ("code.symbols", t("Gehe zu Symbol …")),
        ("project.symbols", t("Gehe zu Symbol im Projekt …")),
        ("code.callHierarchy", t("Aufrufhierarchie")),
        ("code.nextProblem", t("Nächstes Problem")),
        ("code.previousProblem", t("Vorheriges Problem")),
    ]
}

fn code() -> [Entry; 24] {
    [
        ("code.complete", t("Vervollständigen")),
        ("code.hover", t("Info zum Symbol")),
        ("code.quickFix", t("Schnellkorrektur …")),
        ("code.rename", t("Umbenennen …")),
        ("code.format", t("Dokument formatieren")),
        ("edit.rewrite", t("Mit AI umschreiben …")),
        ("edit.fold", t("Bereich einklappen")),
        ("edit.unfold", t("Bereich ausklappen")),
        ("edit.foldAll", t("Alle einklappen")),
        ("edit.unfoldAll", t("Alle ausklappen")),
        ("edit.expandSelection", t("Auswahl erweitern")),
        ("edit.shrinkSelection", t("Auswahl verkleinern")),
        ("edit.addCaretAbove", t("Cursor darüber hinzufügen")),
        ("edit.addCaretBelow", t("Cursor darunter hinzufügen")),
        ("edit.addNextOccurrence", t("Nächstes Vorkommen hinzufügen")),
        ("edit.selectAllOccurrences", t("Alle Vorkommen auswählen")),
        ("edit.moveLinesUp", t("Zeilen nach oben verschieben")),
        ("edit.moveLinesDown", t("Zeilen nach unten verschieben")),
        ("edit.duplicateLines", t("Zeilen duplizieren")),
        ("edit.deleteLines", t("Zeilen löschen")),
        ("edit.joinLines", t("Zeilen verbinden")),
        ("edit.sortLines", t("Zeilen aufsteigend sortieren")),
        ("edit.sortLinesDescending", t("Zeilen absteigend sortieren")),
        ("edit.removeRepeatedLines", t("Doppelte Zeilen entfernen")),
    ]
}

fn debug() -> [Entry; 7] {
    [
        ("debug.continue", t("Fortsetzen")),
        ("debug.stepOver", t("Überspringen")),
        ("debug.stepInto", t("Hineinspringen")),
        ("debug.stepOut", t("Heraus")),
        ("debug.stop", t("Stopp")),
        ("debug.toggleBreakpoint", t("Haltepunkt an der Cursorzeile")),
        ("debug.toggleBreakpoints", t("Haltepunkte ausschalten")),
    ]
}

fn tests_of_a_project() -> [Entry; 2] {
    [
        ("test.runAtCursor", t("Test an der Einfügemarke ausführen")),
        ("test.rerun", t("Letzten Testlauf wiederholen")),
    ]
}

fn orders() -> [Entry; 4] {
    [
        ("order.new", t("Neuer Auftrag …")),
        ("order.open", t("Auftrag öffnen")),
        ("order.board", t("Software-Factory-Tab zeigen")),
        ("order.settings", t("Software-Factory-Einstellungen …")),
    ]
}

fn terminal() -> [Entry; 18] {
    [
        ("terminal.clear", t("Terminal leeren")),
        ("terminal.find", t("Suchen …")),
        ("terminal.findNext", t("Weitersuchen")),
        ("terminal.findPrevious", t("Rückwärts suchen")),
        ("terminal.previousPrompt", t("Voriger Prompt")),
        ("terminal.nextPrompt", t("Nächster Prompt")),
        ("terminal.selectBlock", t("Block auswählen")),
        ("terminal.copyOutput", t("Ausgabe kopieren")),
        ("terminal.saveOutput", t("Ausgabe sichern …")),
        ("terminal.blockToAgent", t("Block an Agent übergeben")),
        ("terminal.toggleBlock", t("Block ein-/ausklappen")),
        ("terminal.toggleBookmark", t("Lesezeichen setzen/entfernen")),
        ("terminal.previousBookmark", t("Voriges Lesezeichen")),
        ("terminal.nextBookmark", t("Nächstes Lesezeichen")),
        ("terminal.copyFormatted", t("Mit Formatierung kopieren")),
        ("terminal.copyMode", t("Auswahl mit der Tastatur")),
        ("terminal.inputField", t("Eingabefeld ein-/ausblenden")),
        ("terminal.secureKeyboardEntry", t("Sichere Tastatureingabe")),
    ]
}

fn browser() -> [Entry; 4] {
    [
        ("browser.focusAddress", t("Adresse öffnen …")),
        ("browser.reload", t("Seite neu laden")),
        ("browser.back", t("Zurück")),
        ("browser.forward", t("Vorwärts")),
    ]
}

fn window() -> [Entry; 7] {
    [
        ("app.settings", t("Einstellungen …")),
        ("tab.next", t("Nächsten Tab zeigen")),
        ("tab.previous", t("Vorherigen Tab zeigen")),
        ("window.nextPanel", t("Zum nächsten Bereich")),
        ("workspace.new", t("Neuer Arbeitsbereich …")),
        ("workspace.next", t("Nächsten Arbeitsbereich zeigen")),
        ("workspace.previous", t("Vorherigen Arbeitsbereich zeigen")),
    ]
}

/// The title of the command `id`.
fn title(id: &str) -> &str {
    groups()
        .iter()
        .flat_map(|group| &group.commands)
        .find(|command| command.id == id)
        .map_or(id, |command| command.title)
}

/// `chord` as the table writes it; `None` for a key it has no name for.
pub fn written(chord: &Chord) -> Option<String> {
    let key = match chord.key.as_str() {
        "enter" => "return",
        "backspace" | "delete" | "home" | "end" | "pageup" | "pagedown" => return None,
        key => key,
    };
    let modifiers = [
        (chord.ctrl, "ctrl"),
        (chord.alt, "alt"),
        (chord.shift, "shift"),
        (chord.cmd, "cmd"),
    ];
    let mut parts: Vec<&str> = modifiers.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
    parts.push(key);
    Some(parts.join("+"))
}

/// The shortcut `key` of the table as a chord, whose symbols the button shows.
pub fn chord(key: &str) -> Option<Chord> {
    let (modifiers, key) = ide_keymap::split(key)?;
    let has = |name: &str| modifiers.contains(&name);
    Some(Chord {
        ctrl: has("ctrl"),
        alt: has("alt"),
        shift: has("shift"),
        cmd: has("cmd"),
        key: if key == "return" { "enter" } else { key }.to_string(),
    })
}

/// The shortcuts to change in the user's file: `Some("")` for none, `None` for the default.
pub type Changes = Vec<(&'static str, Option<String>)>;

/// What a pressed shortcut does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It cannot be the command's, and why.
    Refused(String),
    /// The table changes, which takes the shortcut from the commands the note names.
    Changed { changes: Changes, note: Option<String> },
}

/// Gives `command` the shortcut `pressed`, which `glyphs` writes with the keys' symbols.
pub fn press(keymap: &Keymap, command: &'static str, pressed: &Chord, glyphs: impl Fn(&Chord) -> String) -> Outcome {
    let shown = glyphs(pressed);
    let function = pressed.key.len() > 1 && pressed.key.starts_with('f');
    if !(pressed.cmd || pressed.ctrl || pressed.alt || function) {
        return Outcome::Refused(t("Ein Kürzel braucht ⌘, ⌥ oder ⌃ oder ist eine Funktionstaste.").to_string());
    }
    let Some(key) = written(pressed) else {
        return Outcome::Refused(tf("{} lässt sich hier nicht belegen.", &[&shown]));
    };
    if ide_keymap::is_fixed(command, &key) {
        return Outcome::Refused(tf("{} gehört macOS oder einem festen Menübefehl.", &[&shown]));
    }
    give(keymap, command, &key, &shown)
}

/// Gives `command` its default back; a command that has that shortcut now loses it.
pub fn reset(keymap: &Keymap, command: &'static str, glyphs: impl Fn(&Chord) -> String) -> Outcome {
    let key = default_of(command);
    let shown = chord(key).as_ref().map(glyphs).unwrap_or_default();
    give(keymap, command, key, &shown)
}

/// Leaves `command` without a shortcut.
pub fn clear(command: &'static str) -> Changes {
    vec![(command, none_for(command))]
}

fn give(keymap: &Keymap, command: &'static str, key: &str, shown: &str) -> Outcome {
    let taken = if key.is_empty() {
        Vec::new()
    } else {
        keymap.taken(command, key)
    };
    let own = (!ide_keymap::is_same(key, default_of(command))).then(|| key.to_string());
    let mut changes = vec![(command, own)];
    changes.extend(taken.iter().map(|other| (*other, none_for(other))));
    let lost = taken.iter().map(|other| title(other)).collect::<Vec<_>>().join("“, „");
    let note = (!taken.is_empty()).then(|| {
        tf(
            "{} gehört jetzt zu „{}“ statt zu „{}“.",
            &[shown, title(command), &lost],
        )
    });
    Outcome::Changed { changes, note }
}

fn default_of(command: &str) -> &'static str {
    DEFAULTS
        .iter()
        .find(|binding| binding.command == command)
        .map_or("", |binding| binding.key)
}

fn none_for(command: &str) -> Option<String> {
    (!default_of(command).is_empty()).then(String::new)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn pressed(keymap: &Keymap, command: &'static str, chord: &str) -> Outcome {
        press(keymap, command, &chord.parse().unwrap(), |chord| chord.to_string())
    }

    fn changes(outcome: Outcome) -> (Changes, Option<String>) {
        match outcome {
            Outcome::Changed { changes, note } => (changes, note),
            Outcome::Refused(why) => panic!("refused: {why}"),
        }
    }

    #[test]
    fn every_command_of_the_table_has_its_row() {
        let shown: Vec<Command> = groups().into_iter().flat_map(|group| group.commands).collect();
        let ids: BTreeSet<&str> = shown.iter().map(|command| command.id).collect();
        assert_eq!(ids.len(), shown.len(), "each command once");
        let table: BTreeSet<&str> = DEFAULTS
            .iter()
            .map(|binding| binding.command)
            .filter(|command| cfg!(feature = "dictation") || *command != "dictation.toggle")
            .collect();
        assert_eq!(ids, table);
        assert!(
            shown
                .iter()
                .all(|command| !command.title.is_empty() && !command.title.ends_with('…'))
        );
    }

    #[test]
    fn a_free_shortcut_is_stored_and_the_default_leaves_no_entry() {
        let keymap = Keymap::default();
        let (stored, note) = changes(pressed(&keymap, "order.new", "ctrl+cmd+9"));
        assert_eq!(stored, [("order.new", Some("ctrl+cmd+9".to_string()))]);
        assert_eq!(note, None);
        assert_eq!(changes(pressed(&keymap, "tab.new", "cmd+t")).0, [("tab.new", None)]);
        assert_eq!(
            changes(pressed(&keymap, "tab.new", "f5")).0,
            [("tab.new", Some("f5".to_string()))]
        );
    }

    #[test]
    fn a_taken_shortcut_moves_and_the_note_names_both() {
        let (stored, note) = changes(pressed(&Keymap::default(), "file.new", "cmd+t"));
        assert_eq!(
            stored,
            [
                ("file.new", Some("cmd+t".to_string())),
                ("tab.new", Some(String::new()))
            ]
        );
        assert_eq!(
            note.as_deref(),
            Some("cmd+t gehört jetzt zu „Neue Datei“ statt zu „Neuer Tab“.")
        );
    }

    #[test]
    fn what_no_menu_can_have_is_refused() {
        let keymap = Keymap::default();
        for chord in ["a", "shift+a", "cmd+q", "cmd+c", "cmd+home", "cmd+backspace"] {
            assert!(
                matches!(pressed(&keymap, "tab.new", chord), Outcome::Refused(_)),
                "{chord}"
            );
        }
        assert!(matches!(
            pressed(&keymap, "terminal.copyMode", "cmd+c"),
            Outcome::Refused(_)
        ));
        assert!(matches!(
            pressed(&keymap, "terminal.copyMode", "cmd+e"),
            Outcome::Changed { .. }
        ));
    }

    #[test]
    fn the_default_comes_back_from_the_command_that_took_it() {
        let dir = ide_core::testing::scratch("shortcuts-reset");
        let path = dir.join("keybindings.json");
        std::fs::write(&path, r#"{"file.new": "cmd+t", "tab.new": ""}"#).unwrap();
        let (keymap, _) = Keymap::load(&path);
        let (stored, note) = changes(reset(&keymap, "tab.new", |chord| chord.to_string()));
        assert_eq!(stored, [("tab.new", None), ("file.new", Some(String::new()))]);
        assert!(note.is_some());
        let (stored, note) = changes(reset(&keymap, "order.new", |chord| chord.to_string()));
        assert_eq!(
            (stored, note),
            (vec![("order.new", None)], None),
            "no shortcut is its default"
        );
    }

    #[test]
    fn clearing_stores_none_only_over_a_default() {
        assert_eq!(clear("tab.new"), [("tab.new", Some(String::new()))]);
        assert_eq!(clear("order.new"), [("order.new", None)]);
    }

    #[test]
    fn a_shortcut_survives_the_way_through_a_chord() {
        for binding in DEFAULTS.iter().filter(|binding| !binding.key.is_empty()) {
            let there = written(&chord(binding.key).unwrap()).unwrap();
            assert!(ide_keymap::is_same(&there, binding.key), "{} as {there}", binding.key);
        }
    }
}
