//! Completing what the user types in the composer: the slash commands, `@terminal` and the project's files.

#[allow(
    unused_imports,
    reason = "the parts moved here use only some of their module's names"
)]
use super::*;
use crate::suggest::{SHOWN, Suggestions};

impl Suggestions {
    /// Offers completions for the mention at the caret: the terminal and the project's files.
    pub(crate) fn update(&self, tab: &AgentTab, text: &str) {
        let caret = byte_offset(text, tab.composer.text.selectedRange().location);
        if let Some((range, query)) = slash_typing(text, caret) {
            let items = matching_commands(tab.menus.known_commands(tab), &query)
                .into_iter()
                .map(|(name, detail)| Item {
                    label: format!("/{name}"),
                    insert: format!("/{name}"),
                    detail,
                    symbol: "slash.circle",
                })
                .collect();
            self.ask();
            self.show(items, range);
            return;
        }
        let Some((range, query)) = mention::typing(text, caret) else {
            self.hide();
            return;
        };
        let lower = query.to_lowercase();
        let mut special = Vec::new();
        for (word, symbol, detail) in [
            (mention::TERMINAL, "terminal", t("Ausgabe des Terminals")),
            (mention::BROWSER, "globe", t("Seite des Browser-Tabs")),
        ] {
            if word.starts_with(&lower) {
                special.push(Item {
                    label: format!("@{word}"),
                    detail: detail.to_string(),
                    insert: format!("@{word}"),
                    symbol,
                });
            }
        }
        self.show(special.clone(), range.clone());
        let Some(controller) = tab.controller() else { return };
        if query.is_empty() {
            return;
        }
        let asked = self.ask();
        let key = tab.key;
        let answer = move |hits: Vec<crate::Hit>| {
            let files: Vec<(String, String)> = hits
                .into_iter()
                .map(|hit| {
                    let name = hit.path.rsplit('/').next().unwrap_or(&hit.path).to_string();
                    (name, hit.path)
                })
                .collect();
            main_soon(move || {
                let Some(tab) = crate::get(key) else { return };
                if !tab.suggestions.is_current(asked) {
                    return;
                }
                let mut items = special;
                items.extend(files.into_iter().map(|(name, path)| Item {
                    label: name,
                    insert: mention::written(&path),
                    detail: path,
                    symbol: "doc.text",
                }));
                tab.suggestions.show(items, range);
            });
        };
        crate::host::host().query_files(controller.id(), &query, SHOWN, Box::new(answer));
    }

    /// Replaces the typed mention with the chosen completion; whether one was open.
    pub(crate) fn accept(&self, tab: &AgentTab) -> bool {
        if !self.is_shown() {
            return false;
        }
        let Some((item, range)) = self.chosen() else {
            self.hide();
            return false;
        };
        self.hide();
        let text = tab.composer.text();
        if range.end > text.len() {
            return true;
        }
        let replaced = utf16_range(&text, range);
        let insert = ns(&format!("{} ", item.insert));
        // SAFETY: The replacement is a string and the range lies inside the text, as `insertText` asks.
        unsafe { tab.composer.text.insertText_replacementRange(&insert, replaced) };
        true
    }

    /// The completion clicked in the list.
    pub(crate) fn pick(&self, tab: &AgentTab, index: usize) {
        self.choose(index);
        self.accept(tab);
        tab.focus_composer();
    }
}
