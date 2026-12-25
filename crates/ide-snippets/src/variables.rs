//! The variables of a snippet, by VS Code's names, and what they stand for where it is inserted.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::Path;

use crate::file::Template;
use crate::language::Language;
use crate::syntax::{self, Snippet};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Where a snippet is inserted.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub language: &'a Language,
    pub file: Option<&'a Path>,
    /// The folder the window shows.
    pub folder: Option<&'a Path>,
    /// The text that was selected when the completion was asked for.
    pub selected: &'a str,
    /// The line of the cursor, without its end.
    pub line: &'a str,
    /// Its number, from 0.
    pub line_index: usize,
    /// The word at the cursor.
    pub word: &'a str,
    /// Reads the clipboard; asked only when the snippet uses it.
    pub clipboard: &'a dyn Fn() -> String,
    /// The time in seconds since 1970.
    pub now: u64,
    /// What the line begins with, which every further line of the snippet gets too.
    pub indent: &'a str,
    /// One level of indentation in this file, which stands for a tab of the snippet.
    pub unit: &'a str,
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("language", self.language)
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

impl<'a> Context<'a> {
    /// The start of an empty file of `language`, now.
    pub fn new(language: &'a Language) -> Context<'a> {
        Context {
            language,
            file: None,
            folder: None,
            selected: "",
            line: "",
            line_index: 0,
            word: "",
            clipboard: &String::new,
            now: ide_core::clock::now_ms() / 1000,
            indent: "",
            unit: "\t",
        }
    }

    /// The value of the variable `name`, empty where there is none here; `None` for a name that is no variable.
    fn value(&self, name: &str) -> Option<String> {
        let (line, open, close) = self.language.comments();
        Some(match name {
            "TM_SELECTED_TEXT" => self.selected.to_string(),
            "TM_CURRENT_LINE" => self.line.to_string(),
            "TM_CURRENT_WORD" => self.word.to_string(),
            "TM_LINE_INDEX" => self.line_index.to_string(),
            "TM_LINE_NUMBER" => (self.line_index + 1).to_string(),
            "CURSOR_INDEX" => "0".to_string(),
            "CURSOR_NUMBER" => "1".to_string(),
            "CLIPBOARD" => (self.clipboard)(),
            "LINE_COMMENT" => line.to_string(),
            "BLOCK_COMMENT_START" => open.to_string(),
            "BLOCK_COMMENT_END" => close.to_string(),
            "RANDOM" => format!("{:06}", random() % 1_000_000),
            "RANDOM_HEX" => format!("{:06x}", random() & 0xff_ffff),
            "UUID" => uuid(random(), random()),
            _ => return self.of_file(name).or_else(|| self.of_time(name)),
        })
    }

    fn of_file(&self, name: &str) -> Option<String> {
        let text = |part: Option<&std::ffi::OsStr>| part.map(|p| p.to_string_lossy().into_owned());
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let parent = self.file.and_then(Path::parent);
        let value = match name {
            "TM_FILENAME" => text(self.file.and_then(Path::file_name)),
            "TM_FILENAME_BASE" => text(self.file.and_then(Path::file_stem)),
            "TM_DIRECTORY" => parent.map(path),
            "TM_DIRECTORY_BASE" => text(parent.and_then(Path::file_name)),
            "TM_FILEPATH" => self.file.map(path),
            "RELATIVE_FILEPATH" => self.file.map(|file| {
                path(
                    self.folder
                        .and_then(|folder| file.strip_prefix(folder).ok())
                        .unwrap_or(file),
                )
            }),
            "WORKSPACE_FOLDER" => self.folder.map(path),
            "WORKSPACE_NAME" => text(self.folder.and_then(Path::file_name)),
            _ => return None,
        };
        Some(value.unwrap_or_default())
    }

    fn of_time(&self, name: &str) -> Option<String> {
        let name = name.strip_prefix("CURRENT_")?;
        if name == "SECONDS_UNIX" {
            return Some(self.now.to_string());
        }
        let time = ide_core::clock::local_tm(self.now)?;
        let named = |names: &[&str], at: i32| {
            let name = usize::try_from(at).ok().and_then(|at| names.get(at).copied());
            name.unwrap_or_default().to_string()
        };
        let short = |name: String| name.chars().take(3).collect::<String>();
        Some(match name {
            "YEAR" => (time.tm_year + 1900).to_string(),
            "YEAR_SHORT" => format!("{:02}", time.tm_year % 100),
            "MONTH" => format!("{:02}", time.tm_mon + 1),
            "MONTH_NAME" => named(&MONTHS, time.tm_mon),
            "MONTH_NAME_SHORT" => short(named(&MONTHS, time.tm_mon)),
            "DATE" => format!("{:02}", time.tm_mday),
            "DAY_NAME" => named(&DAYS, time.tm_wday),
            "DAY_NAME_SHORT" => short(named(&DAYS, time.tm_wday)),
            "HOUR" => format!("{:02}", time.tm_hour),
            "MINUTE" => format!("{:02}", time.tm_min),
            "SECOND" => format!("{:02}", time.tm_sec),
            "TIMEZONE_OFFSET" => {
                let minutes = time.tm_gmtoff / 60;
                let sign = if minutes < 0 { '-' } else { '+' };
                format!("{sign}{:02}:{:02}", minutes.abs() / 60, minutes.abs() % 60)
            }
            _ => return None,
        })
    }
}

impl Template {
    /// Its text and tab stops where `context` says, indented as the file is.
    pub fn expand(&self, context: &Context) -> Snippet {
        let body = self
            .body
            .replace('\t', context.unit)
            .replace('\n', &format!("\n{}", context.indent));
        syntax::expand(&body, &|name| context.value(name))
    }
}

/// 64 random bits: the standard library keys each of its hashers from the system's random numbers.
fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// A version 4 UUID out of 128 random bits.
fn uuid(high: u64, low: u64) -> String {
    let high = (high & !0xf000) | 0x4000;
    let low = (low & (u64::MAX >> 2)) | (1 << 63);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        high >> 32,
        (high >> 16) & 0xffff,
        high & 0xffff,
        low >> 48,
        low & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(body: &str) -> Template {
        Template {
            name: "t".into(),
            prefixes: vec!["t".into()],
            body: body.into(),
            description: None,
        }
    }

    fn expand(body: &str, context: &Context) -> String {
        template(body).expand(context).text
    }

    #[test]
    fn the_files_variables_follow_its_path_and_are_empty_without_one() {
        let rust = Language::named("rust");
        let untitled = Context::new(&rust);
        let context = Context {
            file: Some(Path::new("/work/shop/src/cart.test.rs")),
            folder: Some(Path::new("/work/shop")),
            ..untitled
        };
        assert_eq!(
            expand(
                "$TM_FILENAME $TM_FILENAME_BASE $TM_DIRECTORY $TM_DIRECTORY_BASE",
                &context
            ),
            "cart.test.rs cart.test /work/shop/src src"
        );
        assert_eq!(
            expand(
                "$TM_FILEPATH $RELATIVE_FILEPATH $WORKSPACE_NAME $WORKSPACE_FOLDER",
                &context
            ),
            "/work/shop/src/cart.test.rs src/cart.test.rs shop /work/shop"
        );
        assert_eq!(expand("[$TM_FILENAME]${TM_FILENAME_BASE:new}", &untitled), "[]new");
    }

    #[test]
    fn the_places_variables_give_the_selection_line_and_comment_markers() {
        let [html, go] = ["html", "go"].map(Language::named);
        let clipboard = || "$1 copied".to_string();
        let context = Context {
            selected: "a ${1:b}",
            line: "  let x",
            line_index: 4,
            word: "x",
            clipboard: &clipboard,
            ..Context::new(&go)
        };
        assert_eq!(
            expand(
                "$TM_SELECTED_TEXT|$TM_CURRENT_LINE|$TM_CURRENT_WORD|$TM_LINE_INDEX|$TM_LINE_NUMBER",
                &context
            ),
            "a ${1:b}|  let x|x|4|5",
            "a value is no snippet itself"
        );
        assert_eq!(expand("$CLIPBOARD", &context), "$1 copied");
        assert_eq!(
            expand("$LINE_COMMENT $BLOCK_COMMENT_START$BLOCK_COMMENT_END", &context),
            "// /**/"
        );
        assert_eq!(
            expand("${LINE_COMMENT:$BLOCK_COMMENT_START} x", &Context::new(&html)),
            "<!-- x"
        );
        assert_eq!(expand("$UNKNOWN $CURRENT_ERA", &context), "$UNKNOWN $CURRENT_ERA");
    }

    #[test]
    fn the_time_is_that_of_the_users_time_zone() {
        let go = Language::named("go");
        let context = Context {
            now: 1_782_000_000,
            ..Context::new(&go)
        };
        let time = ide_core::clock::local_tm(context.now).unwrap();
        assert_eq!(
            expand(
                "$CURRENT_YEAR-$CURRENT_MONTH-$CURRENT_DATE $CURRENT_HOUR:$CURRENT_MINUTE:$CURRENT_SECOND",
                &context
            ),
            format!(
                "2026-06-{:02} {:02}:{:02}:{:02}",
                time.tm_mday, time.tm_hour, time.tm_min, time.tm_sec
            )
        );
        assert_eq!(
            expand(
                "$CURRENT_YEAR_SHORT $CURRENT_MONTH_NAME $CURRENT_MONTH_NAME_SHORT $CURRENT_SECONDS_UNIX",
                &context
            ),
            "26 June Jun 1782000000"
        );
        let day = expand("$CURRENT_DAY_NAME", &context);
        assert!(day.ends_with("day") && day.starts_with(&expand("$CURRENT_DAY_NAME_SHORT", &context)));
        let offset = expand("$CURRENT_TIMEZONE_OFFSET", &context);
        assert!(offset.len() == 6 && offset.starts_with(['+', '-']), "{offset}");
    }

    #[test]
    fn random_values_have_their_form_and_differ() {
        let go = Language::named("go");
        let context = Context::new(&go);
        let decimal = expand("$RANDOM", &context);
        assert!(
            decimal.len() == 6 && decimal.chars().all(|c| c.is_ascii_digit()),
            "{decimal}"
        );
        let hex = expand("$RANDOM_HEX", &context);
        assert!(hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()), "{hex}");
        let two = expand("$UUID $UUID", &context);
        let (a, b) = two.split_once(' ').unwrap();
        assert_ne!(a, b);
        assert_eq!(uuid(u64::MAX, u64::MAX), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(uuid(0, 0), "00000000-0000-4000-8000-000000000000");
    }

    #[test]
    fn further_lines_and_tabs_take_the_files_indentation_but_values_do_not() {
        let go = Language::named("go");
        let context = Context {
            indent: "    ",
            unit: "  ",
            selected: "a\n\tb",
            ..Context::new(&go)
        };
        let s = template("if $1 {\n\t$TM_SELECTED_TEXT\n}").expand(&context);
        assert_eq!(s.text, "if  {\n      a\n\tb\n    }");
        assert_eq!(s.tabstops[0].spans, [syntax::Span::new(3, 3)]);
    }
}
