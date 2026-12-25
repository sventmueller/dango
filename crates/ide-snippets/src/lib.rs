//! Snippets without a window (E544): their syntax, which language servers use too, the JSON files editors share,
//! they are kept in, their variables, and which of them fit what was typed. The user's own files and those of installed
//! packages are read off the main thread and again once they changed.
//!
//! ```
//! use ide_snippets::{Context, Language, Library, Sources};
//!
//! let folder = std::env::temp_dir().join(format!("ide-snippets-doc-{}", std::process::id()));
//! std::fs::create_dir_all(&folder).unwrap();
//! std::fs::write(folder.join("rust.json"), r#"{"Loop": {"prefix": "for", "body": ["for ${1:x} in $2 {", "\t$0", "}"]}}"#)
//!     .unwrap();
//!
//! let rust = Language::named("Rust");
//! let sources = Sources { own: folder.clone(), installed: vec![] };
//! let found = Library::default().find(&sources, &rust);
//! let context = Context { unit: "    ", ..Context::new(&rust) };
//! assert_eq!(found.templates[0].expand(&context).text, "for x in  {\n    \n}");
//! # std::fs::remove_dir_all(folder).unwrap();
//! ```

mod file;
mod json;
mod language;
mod library;
pub mod matching;
pub mod own;
pub mod syntax;
mod variables;

pub use file::{Template, count};
pub use language::Language;
pub use library::{Found, Library, Problem, Sources, Why};
pub use variables::Context;
