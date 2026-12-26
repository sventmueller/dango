//! What the server calls the sessions it runs, for its clients and the iPhone, and how a prompt's line shows.

use ide_thread::Thread;
use splat_i18n::{t, tf};

/// The name of the session with `thread`: its title, else its agent's name.
pub fn name_of(thread: &Thread) -> String {
    match thread.title() {
        "" => thread.agent().to_owned(),
        title => title.to_owned(),
    }
}

/// How a user line with `text` and that many `images` shows, which a prompt's line is found by.
pub fn shown_user_text(text: &str, images: usize) -> String {
    let note = match images {
        0 => return text.to_owned(),
        1 => t("1 Bild").to_owned(),
        n => tf("{} Bilder", &[&n.to_string()]),
    };
    ide_companion::with_images(text, &note)
}
