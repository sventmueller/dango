//! The keys an agent names, such as `cmd+shift+s` or `Return`.

/// A key with the modifiers held meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// The key that types this without modifiers.
    Types(char),
    /// One that types nothing, by its code, which is the same on every layout.
    Named { code: u16, shown: &'static str },
}

/// The keys that type nothing, by every name agents use, with the code of macOS's and how menus write them.
const NAMED: &[(&[&str], u16, &str)] = &[
    (&["return", "enter"], 36, "↩"),
    (&["tab"], 48, "⇥"),
    (&["space"], 49, "␣"),
    (&["backspace", "delete"], 51, "⌫"),
    (&["escape", "esc"], 53, "⎋"),
    (&["forwarddelete", "del"], 117, "⌦"),
    (&["home"], 115, "↖"),
    (&["end"], 119, "↘"),
    (&["pageup", "page_up", "prior"], 116, "⇞"),
    (&["pagedown", "page_down", "next"], 121, "⇟"),
    (&["left", "arrowleft"], 123, "←"),
    (&["right", "arrowright"], 124, "→"),
    (&["down", "arrowdown"], 125, "↓"),
    (&["up", "arrowup"], 126, "↑"),
    (&["f1"], 122, "F1"),
    (&["f2"], 120, "F2"),
    (&["f3"], 99, "F3"),
    (&["f4"], 118, "F4"),
    (&["f5"], 96, "F5"),
    (&["f6"], 97, "F6"),
    (&["f7"], 98, "F7"),
    (&["f8"], 100, "F8"),
    (&["f9"], 101, "F9"),
    (&["f10"], 109, "F10"),
    (&["f11"], 103, "F11"),
    (&["f12"], 111, "F12"),
];

impl Keys {
    /// Reads `text`; none where a name is not known or there is not exactly one key beside the modifiers.
    pub fn read(text: &str) -> Option<Keys> {
        let mut keys = Keys {
            cmd: false,
            ctrl: false,
            alt: false,
            shift: false,
            key: Key::Types(' '),
        };
        let text = text.trim();
        // The key `+` itself stands behind the last sign that joins.
        let (modifiers, last) = match text.strip_suffix('+') {
            Some("") => ("", "+"),
            Some(rest) => (rest.strip_suffix('+')?, "+"),
            None => text.rsplit_once('+').unwrap_or(("", text)),
        };
        for name in modifiers.split('+').filter(|name| !name.is_empty()) {
            let held = match name.trim().to_lowercase().as_str() {
                "cmd" | "command" | "super" | "meta" | "win" => &mut keys.cmd,
                "ctrl" | "control" => &mut keys.ctrl,
                "alt" | "option" | "opt" => &mut keys.alt,
                "shift" => &mut keys.shift,
                _ => return None,
            };
            *held = true;
        }
        let last = last.trim();
        let mut letters = last.chars();
        keys.key = match (letters.next(), letters.next()) {
            (Some(letter), None) if !letter.is_control() => {
                keys.shift |= letter.is_uppercase();
                Key::Types(letter.to_lowercase().next()?)
            }
            _ => {
                let name = last.to_lowercase();
                let (_, code, shown) = NAMED.iter().find(|(names, ..)| names.contains(&name.as_str()))?;
                Key::Named { code: *code, shown }
            }
        };
        Some(keys)
    }

    /// As menus write them, such as `⇧⌘S`.
    pub fn shown(&self) -> String {
        let mut shown = String::new();
        for (held, sign) in [(self.ctrl, '⌃'), (self.alt, '⌥'), (self.shift, '⇧'), (self.cmd, '⌘')] {
            if held {
                shown.push(sign);
            }
        }
        match self.key {
            Key::Types(letter) => shown.extend(letter.to_uppercase()),
            Key::Named { shown: name, .. } => shown.push_str(name),
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> Option<String> {
        Keys::read(text).map(|keys| keys.shown())
    }

    #[test]
    fn keys_read_as_agents_write_them() {
        assert_eq!(shown("cmd+shift+s").as_deref(), Some("⇧⌘S"));
        assert_eq!(shown("super+c").as_deref(), Some("⌘C"));
        assert_eq!(shown("S").as_deref(), Some("⇧S"));
        assert_eq!(shown("Return").as_deref(), Some("↩"));
        assert_eq!(shown("Page_Down").as_deref(), Some("⇟"));
        assert_eq!(shown("cmd++").as_deref(), Some("⌘+"));
        assert_eq!(shown("+").as_deref(), Some("+"));
    }

    #[test]
    fn what_is_no_key_is_refused() {
        for text in ["", "cmd+", "a+b", "Nonsense", "cmd+shift", "a+"] {
            assert_eq!(shown(text), None, "{text}");
        }
    }
}
