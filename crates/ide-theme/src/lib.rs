//! Colour themes of both apps (E538): the roles views paint with, a theme's value for each with a fixed stand-in where
//! it names none, its code colours by dotted name (E540), and the contrast text keeps on a ground (E541).
//!
//! ```
//! use ide_theme::{Role, themes};
//!
//! let json = r##"{"themes": [{"name": "Dusk", "appearance": "dark", "style": {"text": "#eeeeee"}}]}"##;
//! let dusk = &themes(json).unwrap()[0];
//! assert_eq!(dusk.color(Role::Text), dusk.color(Role::EditorText));
//! ```

mod choice;
mod code;
mod colour;
mod glass;
mod read;
mod role;
mod theme;

pub use choice::{Area, Choice, MOST_TRANSPARENT, Transparency};
pub use code::Code;
pub use colour::Rgba;
pub use read::{ReadError, themes};
pub use role::Role;
pub use theme::{Accents, CodeStyle, Theme};
