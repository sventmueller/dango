//! The shortcut of every command in one table, which the user can override in `keybindings.json`.
//!
//! A shortcut reads like `alt+cmd+p`: modifiers `cmd`, `shift`, `alt`, `ctrl` joined by `+`, then the key, which is a
//! character or one of the names `escape`, `space`, `return`, `tab`, `left`, `right`, `up`, `down` and `f1` to `f19`.

mod migrate;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ide_core::paths;

pub use migrate::{REMOVED, RENAMED, ReadError, SHIPPED, change_entries, migrate, read_entries, write_entries};

/// A command and the shortcut it has unless the user changes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    /// The command's identifier, as menus and `keybindings.json` name it.
    pub command: &'static str,
    /// Its shortcut by default; empty for none.
    pub key: &'static str,
    /// It acts on the terminal with the keyboard focus, which takes the shortcut before the menus do; elsewhere the
    /// shortcut keeps its other meaning, such as ⌘I in the editor (phase 14, stage 3).
    pub in_terminal: bool,
}

const fn bind(command: &'static str, key: &'static str) -> Binding {
    Binding {
        command,
        key,
        in_terminal: false,
    }
}

const fn in_terminal(command: &'static str, key: &'static str) -> Binding {
    Binding {
        command,
        key,
        in_terminal: true,
    }
}

/// Every command with a shortcut.
pub const DEFAULTS: &[Binding] = &[
    bind("app.settings", "cmd+,"),
    bind("window.new", "shift+cmd+n"),
    bind("window.close", "shift+cmd+w"),
    bind("project.open", "cmd+o"),
    bind("project.quickOpen", "cmd+p"),
    bind("project.search", "shift+cmd+f"),
    bind("view.commandPalette", "shift+cmd+p"),
    bind("file.new", "cmd+n"),
    bind("file.save", "cmd+s"),
    bind("file.saveAs", "shift+cmd+s"),
    bind("central.sendDraft", "shift+cmd+d"),
    bind("edit.toggleComment", "cmd+/"),
    bind("edit.goToLine", "ctrl+g"),
    bind("edit.moveLinesUp", "alt+up"),
    bind("edit.moveLinesDown", "alt+down"),
    bind("edit.duplicateLines", "alt+shift+down"),
    bind("edit.deleteLines", "ctrl+shift+k"),
    bind("edit.joinLines", "ctrl+j"),
    bind("edit.sortLines", ""),
    bind("edit.sortLinesDescending", ""),
    bind("edit.removeRepeatedLines", ""),
    bind("view.wrap", "alt+z"),
    bind("view.whitespace", ""),
    bind("view.inspector", "alt+cmd+i"),
    bind("view.preview", "shift+cmd+v"),
    bind("edit.pastePlain", "alt+shift+cmd+v"),
    bind("format.bold", "cmd+b"),
    bind("format.italic", "cmd+i"),
    bind("format.strikethrough", "shift+cmd+x"),
    bind("format.code", "alt+shift+cmd+c"),
    bind("format.link", "shift+cmd+k"),
    bind("format.heading1", "alt+cmd+1"),
    bind("format.heading2", "alt+cmd+2"),
    bind("format.heading3", "alt+cmd+3"),
    bind("tab.new", "cmd+t"),
    bind("tab.close", "cmd+w"),
    bind("tab.reopen", "shift+cmd+t"),
    bind("tab.next", "shift+cmd+]"),
    bind("tab.previous", "shift+cmd+["),
    bind("sidebar.toggle", "ctrl+cmd+s"),
    bind("panel.files", "cmd+1"),
    bind("panel.search", "cmd+2"),
    bind("panel.agents", "cmd+3"),
    bind("panel.git", "cmd+4"),
    bind("panel.tests", "cmd+5"),
    bind("panel.debug", "cmd+6"),
    bind("panel.ci", "cmd+7"),
    bind("panel.containers", "cmd+8"),
    bind("panel.leitstand", "cmd+9"),
    bind("order.new", ""),
    bind("order.open", ""),
    bind("order.board", ""),
    bind("order.settings", ""),
    bind("test.runAtCursor", "ctrl+alt+cmd+u"),
    bind("test.rerun", "ctrl+alt+cmd+g"),
    bind("window.nextPanel", "alt+cmd+`"),
    bind("workspace.new", ""),
    bind("workspace.next", "ctrl+cmd+]"),
    bind("workspace.previous", "ctrl+cmd+["),
    bind("pane.splitRight", "ctrl+cmd+t"),
    bind("pane.splitBelow", "ctrl+alt+cmd+t"),
    bind("pane.close", "ctrl+shift+cmd+w"),
    bind("pane.zoom", "ctrl+shift+cmd+return"),
    bind("pane.nextTab", "ctrl+alt+cmd+]"),
    bind("pane.previousTab", "ctrl+alt+cmd+["),
    bind("terminal.new", "ctrl+`"),
    bind("terminal.clear", "cmd+k"),
    bind("terminal.secureKeyboardEntry", ""),
    in_terminal("terminal.find", "cmd+f"),
    in_terminal("terminal.findNext", "cmd+g"),
    in_terminal("terminal.findPrevious", "shift+cmd+g"),
    in_terminal("terminal.previousPrompt", "cmd+up"),
    in_terminal("terminal.nextPrompt", "cmd+down"),
    in_terminal("terminal.selectBlock", "shift+cmd+a"),
    in_terminal("terminal.copyOutput", "alt+cmd+c"),
    in_terminal("terminal.saveOutput", "alt+cmd+s"),
    in_terminal("terminal.blockToAgent", ""),
    in_terminal("terminal.toggleBlock", "shift+cmd+return"),
    in_terminal("terminal.toggleBookmark", "shift+cmd+m"),
    in_terminal("terminal.previousBookmark", "shift+cmd+up"),
    in_terminal("terminal.nextBookmark", "shift+cmd+down"),
    in_terminal("terminal.copyFormatted", "alt+shift+cmd+c"),
    in_terminal("terminal.copyMode", "shift+cmd+c"),
    in_terminal("terminal.inputField", "cmd+i"),
    bind("agent.focus", "cmd+escape"),
    bind("plan.comment", "alt+cmd+k"),
    bind("browser.focusAddress", "cmd+l"),
    bind("browser.reload", "cmd+r"),
    bind("browser.back", "cmd+["),
    bind("browser.forward", "cmd+]"),
    bind("code.complete", "alt+escape"),
    bind("code.hover", "ctrl+cmd+i"),
    bind("code.definition", "ctrl+cmd+j"),
    bind("code.references", "shift+ctrl+cmd+f"),
    bind("code.symbols", "shift+cmd+o"),
    bind("project.symbols", "alt+cmd+o"),
    bind("code.callHierarchy", "shift+ctrl+cmd+h"),
    bind("code.rename", "ctrl+cmd+e"),
    bind("code.quickFix", "alt+cmd+a"),
    bind("code.format", "shift+alt+f"),
    bind("edit.rewrite", "alt+cmd+return"),
    bind("go.back", "ctrl+-"),
    bind("go.forward", "ctrl+shift+-"),
    bind("code.nextProblem", "cmd+'"),
    bind("code.previousProblem", "shift+cmd+'"),
    bind("edit.fold", "alt+cmd+left"),
    bind("edit.unfold", "alt+cmd+right"),
    bind("edit.foldAll", "shift+alt+cmd+left"),
    bind("edit.unfoldAll", "shift+alt+cmd+right"),
    bind("edit.expandSelection", "ctrl+shift+cmd+right"),
    bind("edit.shrinkSelection", "ctrl+shift+cmd+left"),
    bind("edit.addCaretAbove", "ctrl+shift+up"),
    bind("edit.addCaretBelow", "ctrl+shift+down"),
    bind("edit.addNextOccurrence", "cmd+d"),
    bind("edit.selectAllOccurrences", "shift+cmd+l"),
    bind("dictation.toggle", "ctrl+alt+d"),
    bind("debug.continue", "ctrl+cmd+y"),
    bind("debug.stepOver", "f6"),
    bind("debug.stepInto", "f7"),
    bind("debug.stepOut", "f8"),
    bind("debug.stop", "cmd+."),
    bind("debug.toggleBreakpoint", "cmd+\\"),
    bind("debug.toggleBreakpoints", "cmd+y"),
];

/// The shortcuts of the menu bar's find items, which a terminal's commands may have too.
const FINDING: [&str; 5] = ["cmd+f", "alt+cmd+f", "cmd+g", "shift+cmd+g", "cmd+e"];

/// The other shortcuts of the menu bar no command of the table has, and Spotlight's.
const FIXED: [&str; 13] = [
    "cmd+q",
    "cmd+h",
    "alt+cmd+h",
    "cmd+m",
    "cmd+z",
    "shift+cmd+z",
    "cmd+x",
    "cmd+c",
    "cmd+v",
    "cmd+a",
    "alt+cmd+t",
    "ctrl+cmd+f",
    "cmd+space",
];

/// The modifiers a shortcut may name, in the order the table writes them.
const MODIFIERS: [&str; 4] = ["ctrl", "alt", "shift", "cmd"];

/// The modifiers and the key of `shortcut`; `None` if a modifier is unknown or the key is missing. The key may be `+`.
pub fn split(shortcut: &str) -> Option<(Vec<&str>, &str)> {
    let (modifiers, key) = match shortcut.strip_suffix('+') {
        Some(rest) if rest.ends_with('+') || rest.is_empty() => (rest.trim_end_matches('+'), "+"),
        _ => shortcut.rsplit_once('+').unwrap_or(("", shortcut)),
    };
    if key.is_empty() {
        return None;
    }
    let modifiers: Vec<&str> = modifiers.split('+').filter(|m| !m.is_empty()).collect();
    modifiers
        .iter()
        .all(|m| MODIFIERS.contains(m))
        .then_some((modifiers, key))
}

/// `shortcut` with its modifiers in a fixed order, so two spellings of one shortcut compare equal.
fn normal(shortcut: &str) -> Option<String> {
    let (modifiers, key) = split(shortcut)?;
    let mut ordered: Vec<&str> = MODIFIERS.iter().copied().filter(|m| modifiers.contains(m)).collect();
    ordered.push(key);
    Some(ordered.join("+"))
}

/// The shortcut table with the user's overrides applied.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    overrides: BTreeMap<String, String>,
}

impl Keymap {
    /// The table with the changes in `path`, former command names migrated first, and what in the file could not be
    /// used.
    pub fn load(path: &Path) -> (Keymap, Vec<String>) {
        let mut problems = vec![];
        let entries = match read_entries(path) {
            Ok(Some(entries)) => entries,
            Ok(None) => return (Keymap::default(), vec![]),
            Err(why) => {
                problems.push(why.to_string());
                match why.migrated() {
                    Some(entries) => entries,
                    None => return (Keymap::default(), problems),
                }
            }
        };
        let mut shortcuts = BTreeMap::new();
        for (command, key) in entries {
            match key {
                serde_json::Value::String(key) => drop(shortcuts.insert(command, key)),
                other => problems.push(format!("{command}: {other} is no shortcut")),
            }
        }
        let (keymap, more) = Keymap::with(shortcuts);
        problems.extend(more);
        (keymap, problems)
    }

    /// Where the user's changes are kept.
    pub fn user_path() -> PathBuf {
        paths::data_dir().join("keybindings.json")
    }

    /// The table with `entries`, a command each with its shortcut or `""` for none; unknown commands and shortcuts are
    /// reported and left out.
    pub(crate) fn with(entries: BTreeMap<String, String>) -> (Keymap, Vec<String>) {
        let mut problems = vec![];
        let mut overrides = BTreeMap::new();
        for (command, key) in entries {
            if REMOVED.contains(&command.as_str()) {
                continue;
            }
            if !DEFAULTS.iter().any(|b| b.command == command) {
                problems.push(format!("unknown command {command}"));
            } else if !key.is_empty() && split(&key).is_none() {
                problems.push(format!("{command}: {key} is no shortcut"));
            } else {
                overrides.insert(command, key);
            }
        }
        (Keymap { overrides }, problems)
    }

    /// `None` also when the user cleared the shortcut.
    pub fn key(&self, command: &str) -> Option<&str> {
        let key = match self.overrides.get(command) {
            Some(key) => key.as_str(),
            None => DEFAULTS.iter().find(|b| b.command == command)?.key,
        };
        (!key.is_empty()).then_some(key)
    }

    /// Whether the user gave `command` another shortcut than it has by default, or none.
    pub fn is_changed(&self, command: &str) -> bool {
        self.overrides.contains_key(command)
    }

    /// The other commands that have the shortcut `key` already and would get in the way of `command` with it.
    pub fn taken(&self, command: &str, key: &str) -> Vec<&'static str> {
        let wanted = normal(key);
        DEFAULTS
            .iter()
            .map(|binding| binding.command)
            .filter(|other| *other != command && clash(&[command, other]))
            .filter(|other| self.key(other).and_then(normal) == wanted)
            .collect()
    }

    /// The commands that act on the terminal with the keyboard focus, each with its shortcut.
    pub fn terminal_keys(&self) -> impl Iterator<Item = (&'static str, &str)> {
        DEFAULTS
            .iter()
            .filter(|binding| binding.in_terminal)
            .filter_map(|binding| Some((binding.command, self.key(binding.command)?)))
    }

    /// Shortcuts that more than one command claims, each with the commands, where they get in each other's way.
    #[cfg(test)]
    pub(crate) fn conflicts(&self) -> Vec<(String, Vec<&'static str>)> {
        let mut by_key: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
        for binding in DEFAULTS {
            if let Some(key) = self.key(binding.command).and_then(normal) {
                by_key.entry(key).or_default().push(binding.command);
            }
        }
        by_key.into_iter().filter(|(_, commands)| clash(commands)).collect()
    }
}

/// Whether the menu bar keeps the shortcut `key` for something the user cannot change, so that `command` cannot have it;
/// a terminal's command can have those of the find items, as the terminal with the focus takes them before the menus.
pub fn is_fixed(command: &str, key: &str) -> bool {
    let in_terminal = DEFAULTS.iter().any(|b| b.command == command && b.in_terminal);
    let finding = FINDING.iter().filter(|_| !in_terminal);
    FIXED.iter().chain(finding).any(|fixed| is_same(fixed, key))
}

/// Whether two spellings name one shortcut.
pub fn is_same(one: &str, other: &str) -> bool {
    normal(one) == normal(other)
}

/// Whether `commands`, which claim one shortcut, get in each other's way. The terminal with the focus takes the
/// shortcut first, so its command may share it only with commands on an editor's text, which mean nothing there.
fn clash(commands: &[&str]) -> bool {
    let in_terminal = |command: &str| DEFAULTS.iter().any(|b| b.command == command && b.in_terminal);
    let of_the_editor = |command: &str| ["format.", "edit.", "code."].iter().any(|p| command.starts_with(p));
    let terminal = commands.iter().filter(|command| in_terminal(command)).count();
    let editor = commands.iter().filter(|command| of_the_editor(command)).count();
    let others = commands.len() - terminal - editor;
    terminal > 1 || editor + others > 1 || (terminal == 1 && others > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_valid_and_free_of_conflicts() {
        for binding in DEFAULTS {
            assert!(
                binding.key.is_empty() || split(binding.key).is_some(),
                "{} has {}",
                binding.command,
                binding.key
            );
        }
        assert_eq!(Keymap::default().conflicts(), vec![]);
        let mut commands: Vec<_> = DEFAULTS.iter().map(|b| b.command).collect();
        commands.sort_unstable();
        commands.dedup();
        assert_eq!(commands.len(), DEFAULTS.len());
    }

    #[test]
    fn shortcuts_split_into_modifiers_and_key() {
        assert_eq!(split("alt+cmd+p"), Some((vec!["alt", "cmd"], "p")));
        assert_eq!(split("cmd++"), Some((vec!["cmd"], "+")));
        assert_eq!(split("+"), Some((vec![], "+")));
        assert_eq!(split("hyper+k"), None);
        assert_eq!(split("cmd+"), None);
        assert_eq!(normal("cmd+shift+n"), normal("shift+cmd+n"));
    }

    #[test]
    fn the_user_can_change_remove_and_clash() {
        let entries = BTreeMap::from([
            ("tab.new".to_string(), "alt+cmd+t".to_string()),
            ("panel.ci".to_string(), String::new()),
            ("panel.git".to_string(), "cmd+1".to_string()),
            ("nonsense".to_string(), "cmd+k".to_string()),
            ("tab.close".to_string(), "meta+w".to_string()),
        ]);
        let (keymap, problems) = Keymap::with(entries);
        assert_eq!(keymap.key("tab.new"), Some("alt+cmd+t"));
        assert_eq!(keymap.key("panel.ci"), None);
        assert_eq!(keymap.key("tab.close"), Some("cmd+w"), "an invalid change is left out");
        assert_eq!(problems.len(), 2);
        assert_eq!(
            keymap.conflicts(),
            vec![("cmd+1".to_string(), vec!["panel.files", "panel.git"])]
        );
    }

    #[test]
    fn a_shortcut_is_taken_only_by_a_command_it_gets_in_the_way_of() {
        let keymap = Keymap::default();
        assert_eq!(keymap.taken("file.new", "cmd+t"), ["tab.new"]);
        assert_eq!(keymap.taken("file.save", "cmd+shift+n"), ["window.new"], "in any order");
        assert!(keymap.taken("tab.new", "cmd+t").is_empty(), "its own");
        assert!(keymap.taken("terminal.selectBlock", "cmd+/").is_empty(), "the editor's");
        assert_eq!(keymap.taken("terminal.selectBlock", "cmd+i"), ["terminal.inputField"]);
    }

    #[test]
    fn the_menu_bars_own_shortcuts_are_free_only_for_the_terminal() {
        assert!(is_fixed("tab.new", "cmd+q"));
        assert!(is_fixed("tab.new", "cmd+shift+z"));
        assert!(is_fixed("tab.new", "cmd+f"));
        assert!(!is_fixed("terminal.selectBlock", "cmd+f"));
        assert!(is_fixed("terminal.selectBlock", "cmd+c"));
        assert!(!is_fixed("tab.new", "cmd+t"));
        for binding in DEFAULTS {
            assert!(!is_fixed(binding.command, binding.key), "{}", binding.command);
        }
    }

    #[test]
    fn one_entry_that_is_no_text_leaves_the_others_in_force() {
        let dir = ide_core::testing::scratch("keymap-mixed");
        let path = dir.join("keybindings.json");
        std::fs::write(&path, r#"{"tab.new": "alt+cmd+t", "tab.close": 5}"#).unwrap();
        let (keymap, problems) = Keymap::load(&path);
        assert_eq!(keymap.key("tab.new"), Some("alt+cmd+t"));
        assert_eq!(keymap.key("tab.close"), Some("cmd+w"));
        assert_eq!(problems, ["tab.close: 5 is no shortcut"]);
    }

    #[test]
    fn a_terminal_command_shares_a_shortcut_only_with_the_editors() {
        let keymap = Keymap::default();
        assert_eq!(keymap.key("format.italic"), keymap.key("terminal.inputField"));
        assert_eq!(keymap.key("format.code"), keymap.key("terminal.copyFormatted"));
        let terminal: Vec<_> = keymap.terminal_keys().collect();
        assert!(terminal.contains(&("terminal.previousPrompt", "cmd+up")));
        assert!(terminal.iter().all(|(command, _)| *command != "terminal.clear"));
        assert!(!terminal.iter().any(|(command, _)| *command == "terminal.blockToAgent"));
        let (taken, _) = Keymap::with(BTreeMap::from([(
            "terminal.selectBlock".to_string(),
            "cmd+t".to_string(),
        )]));
        assert_eq!(
            taken.conflicts(),
            vec![("cmd+t".to_string(), vec!["tab.new", "terminal.selectBlock"])]
        );
    }
}
