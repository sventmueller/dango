//! What the server calls the sessions it runs, for its clients and the iPhone.

use ide_thread::Thread;

/// The name of the session with `thread`: its title, else its agent's name.
pub(crate) fn name_of(thread: &Thread) -> String {
    match thread.title() {
        "" => thread.agent().to_owned(),
        title => title.to_owned(),
    }
}
