//! How an editor indents and what its saves tidy.

use ide_document::spacing::{self, Indent};
use ide_document::{Encoding, LineEnding};
use ide_project::editorconfig::{Charset, EndOfLine, IndentStyle, Properties};
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField};
use splat_i18n::tf;

/// The level when neither the file nor its lines say.
pub(crate) const DEFAULT_WIDTH: usize = 4;

/// How one editor indents and what its saves tidy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Format {
    pub(crate) tabs: bool,
    /// The columns of a level indented with spaces.
    pub(crate) size: usize,
    /// The columns a tab shows as.
    pub(crate) tab_width: usize,
    /// The break new lines get in a file that had none when it was opened.
    pub(crate) newline: Option<LineEnding>,
    pub(crate) trim_trailing: bool,
    pub(crate) final_newline: bool,
    /// The charset `.editorconfig` asks for when the file has another.
    pub(crate) other_charset: Option<Charset>,
}

impl Default for Format {
    fn default() -> Format {
        Format {
            tabs: false,
            size: DEFAULT_WIDTH,
            tab_width: DEFAULT_WIDTH,
            newline: None,
            trim_trailing: false,
            final_newline: false,
            other_charset: None,
        }
    }
}

impl Format {
    /// The format of a file with `properties` from its `.editorconfig`, the lines `text`, read as `encoding` with or
    /// without a byte order mark.
    pub(crate) fn of(properties: &Properties, text: &str, encoding: Option<(Encoding, bool)>) -> Format {
        let detected = spacing::detect_indent(text);
        let tabs = match properties.indent_style {
            Some(style) => style == IndentStyle::Tab,
            None => detected == Some(Indent::Tabs),
        };
        let tab_width = properties.tab_columns().unwrap_or(DEFAULT_WIDTH);
        let size = properties
            .indent_columns()
            .or(match detected {
                Some(Indent::Spaces(n)) => Some(n),
                _ => None,
            })
            .unwrap_or(if tabs { tab_width } else { DEFAULT_WIDTH });
        let has_breaks = text.contains(['\n', '\r']);
        Format {
            tabs,
            size,
            tab_width,
            newline: properties.end_of_line.filter(|_| !has_breaks).map(ending),
            trim_trailing: properties.trim_trailing_whitespace == Some(true),
            final_newline: properties.insert_final_newline == Some(true),
            other_charset: properties
                .charset
                .filter(|&charset| encoding.is_some_and(|e| !fits(charset, e))),
        }
    }

    /// One level of indentation.
    pub(crate) fn unit(&self) -> String {
        if self.tabs { "\t".into() } else { " ".repeat(self.size) }
    }

    /// What the status bar shows.
    pub(crate) fn title(&self) -> String {
        if self.tabs {
            tf("Tabs: {}", &[&self.tab_width.to_string()])
        } else {
            tf("Leerzeichen: {}", &[&self.size.to_string()])
        }
    }
}

pub(crate) fn ending(end: EndOfLine) -> LineEnding {
    match end {
        EndOfLine::Lf => LineEnding::Lf,
        EndOfLine::Crlf => LineEnding::Crlf,
        EndOfLine::Cr => LineEnding::Cr,
    }
}

/// Whether a file read as `encoding`, with a byte order mark or not, is in `charset`.
pub(crate) fn fits(charset: Charset, (encoding, bom): (Encoding, bool)) -> bool {
    match charset {
        Charset::Utf8 => encoding == Encoding::Utf8 && !bom,
        Charset::Utf8Bom => encoding == Encoding::Utf8 && bom,
        Charset::Utf16Le => encoding == Encoding::Utf16Le,
        Charset::Utf16Be => encoding == Encoding::Utf16Be,
        Charset::Latin1 => false,
    }
}

/// The state of one editor: its format and the status bar's controls.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) format: Format,
    pub(crate) button: Option<Retained<NSButton>>,
    pub(crate) warning: Option<Retained<NSTextField>>,
}

#[cfg(test)]
mod tests {
    use ide_project::editorconfig::IndentSize;
    use splat_i18n::tf;

    use super::*;

    #[test]
    fn a_charset_fits_only_the_encoding_and_mark_it_names() {
        let cases = [
            (Charset::Utf8, (Encoding::Utf8, false), true),
            (Charset::Utf8, (Encoding::Utf8, true), false),
            (Charset::Utf8Bom, (Encoding::Utf8, true), true),
            (Charset::Utf8Bom, (Encoding::Utf8, false), false),
            (Charset::Utf16Le, (Encoding::Utf16Le, true), true),
            (Charset::Utf16Be, (Encoding::Utf16Le, true), false),
            (Charset::Utf16Be, (Encoding::Utf16Be, false), true),
            (Charset::Latin1, (Encoding::Utf8, false), false),
        ];
        for (charset, read, wanted) in cases {
            assert_eq!(fits(charset, read), wanted, "{charset:?} for {read:?}");
        }
        assert_eq!(
            [EndOfLine::Lf, EndOfLine::Crlf, EndOfLine::Cr].map(ending),
            [LineEnding::Lf, LineEnding::Crlf, LineEnding::Cr]
        );
    }

    #[test]
    fn editorconfig_wins_over_the_lines_and_the_lines_over_the_default() {
        let tabbed = "a\n\tb\n";
        let none = Format::of(&Properties::default(), tabbed, None);
        assert!(none.tabs);
        assert_eq!(none.title(), tf("Tabs: {}", &["4"]));
        let spaces = Properties {
            indent_style: Some(IndentStyle::Space),
            indent_size: Some(IndentSize::Columns(3)),
            ..Properties::default()
        };
        let configured = Format::of(&spaces, tabbed, None);
        assert!(!configured.tabs);
        assert_eq!(configured.unit(), "   ");
        assert_eq!(configured.title(), tf("Leerzeichen: {}", &["3"]));
        let two = Format::of(&Properties::default(), "a\n  b\n", None);
        assert_eq!((two.size, two.title()), (2, tf("Leerzeichen: {}", &["2"])));
        assert_eq!(Format::of(&Properties::default(), "plain\n", None), Format::default());
    }
}
