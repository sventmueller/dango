//! When the command in the input field gets its colours (F92), and which the settings ask for.

use objc2::DefinedClass;

use crate::TerminalView;
use crate::held::field::colour::Marks;
use crate::held::field::{FieldPart, InputField};

impl FieldPart {
    /// Colours the field's `text` as the settings ask; a command still being typed at the end of the text is not marked
    /// unknown yet. A spec the subcommands need but that is not parsed yet is parsed on the side, and the text
    /// coloured again once it is or once the folders of the `PATH` are listed.
    pub(crate) fn colour(&self, view: &TerminalView, field: &InputField, text: &str) {
        let input = crate::host::settings_host().config().input.clone();
        if !input.highlighting && !input.underline_errors {
            field.paint(text, None, Marks::NONE);
            return;
        }
        let (highlight, waiting) = view.ivars().completer.command_parts(view, text);
        let marks = Marks {
            colours: input.highlighting,
            underline: input.underline_errors,
        };
        field.paint(text, Some(&highlight), marks);
        if highlight.missing_spec.is_some() || waiting {
            if let Some(missing) = &highlight.missing_spec {
                ide_suggest::warm_spec(missing);
            }
            let (handle, line) = (view.handle(), text.to_string());
            ide_ui_common::util::main_after(std::time::Duration::from_millis(250), move || {
                let Some(view) = handle.get() else { return };
                let part = &view.ivars().field;
                if let Some(field) = part.input()
                    && field.text() == line
                {
                    part.colour(&view, field, &line);
                }
            });
        }
    }
}

impl TerminalView {
    /// The words of the field's command with the parts its colours show, as `word:Part`, for the self-test.
    #[cfg(feature = "selftest")]
    pub fn field_parts(&self) -> Vec<String> {
        let Some(text) = self.ivars().field.input().map(InputField::text) else {
            return Vec::new();
        };
        let (folder, home) = (self.cwd(), ide_core::home());
        let completer = &self.ivars().completer;
        let known = |word: &str| completer.knows(word, &folder, &home);
        ide_suggest::highlight(&text, &known)
            .spans
            .into_iter()
            .map(|span| format!("{}:{:?}", &text[span.range], span.part))
            .collect()
    }
}
