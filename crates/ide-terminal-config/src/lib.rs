//! What a terminal reads of its app's settings (E14): the face, the themes with a light and a dark variant (F162), the
//! cursor, profiles that inherit from one another (F161) and key chords. Where the settings are kept and how they are
//! written is each app's own (G9 in docs/phase-15.md).
//!
//! ```
//! let config = ide_terminal_config::Config::default();
//! assert_eq!(config.face().size, 13.0);
//! assert!("cmd+shift+t".parse::<ide_terminal_config::Chord>().is_ok());
//! ```

mod chord;
mod config;
pub mod keys;
mod profile;
mod settings;
pub mod theme;

pub use chord::{Chord, KeyError};
pub use config::Config;
pub use profile::{Profile, ProfileError};
pub use settings::{Cursor, CursorStyle, Font, Input, OptionAsMeta, Terminal, ThemeChoice};
