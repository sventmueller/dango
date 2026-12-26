//! Reading a thread that has no screen, as the voice assistant does: a Mac or server leaves a thread nobody watches as it
//! last wrote it (E276), so this iPhone watches it for the read and waits until the Mac wrote it.

use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use ide_cloud::Cloud;
use ide_companion::{ThreadRead, ThreadView};
use objc2::MainThreadMarker;

use crate::context::{sender, with_cloud};
use crate::direct::route::{Route, Way};
use crate::{link, presence};

/// The pause between two looks at the records.
const PAUSE: Duration = Duration::from_millis(500);
/// How often the records are looked at before what they hold counts, as of a Mac that sleeps.
const LOOKS: usize = 8;

type Done = Box<dyn FnOnce(Option<ThreadView>) + Send>;

/// Reads the thread of session `session` whole as its Mac has it now; `done` gets `None` when it is missing or could
/// not be read.
pub(crate) fn read(
    mtm: MainThreadMarker,
    cloud: &Cloud,
    session: String,
    done: impl FnOnce(Option<ThreadView>) + Send + 'static,
) {
    let withheld = sender(mtm).abilities.withholds(&session)
        && Route::to(&session).way() == Way::ICloud
        && !presence::watches(mtm, &session);
    if !withheld {
        return link::thread(cloud, &session, done);
    }
    link::thread_read(cloud, &session.clone(), true, move |before| {
        let before = before.map(texts).unwrap_or_default();
        after(Duration::ZERO, move |mtm| {
            presence::asked(mtm, &session, true);
            look(session, before, LOOKS, Box::new(done));
        });
    });
}

/// What a read brought: the tail and the whole thread, which alone changes where a server writes no tails.
type Texts = (Option<String>, Option<String>);

fn texts(read: ThreadRead) -> Texts {
    (read.tail, read.thread)
}

/// Looks after a pause whether the Mac wrote session `session` since its records were `before`, `left` times at most.
fn look(session: String, before: Texts, left: usize, done: Done) {
    after(PAUSE, move |mtm| {
        let mut waiting = Some((before, done));
        with_cloud(mtm, |cloud| {
            let Some((before, done)) = waiting.take() else { return };
            let read_from = session.clone();
            link::thread_read(cloud, &read_from, true, move |read| {
                let written = read
                    .as_ref()
                    .is_ok_and(|read| (&read.tail, &read.thread) != (&before.0, &before.1));
                if !written && left > 1 {
                    return look(session, before, left - 1, done);
                }
                after(Duration::ZERO, move |mtm| presence::asked(mtm, &session, false));
                done(read.ok().and_then(|read| link::view_in(&read)));
            });
        });
        if let Some((_, done)) = waiting {
            done(None);
        }
    });
}

fn after(pause: Duration, f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    let when = DispatchTime::try_from(pause).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            f(mtm);
        }
    });
}
