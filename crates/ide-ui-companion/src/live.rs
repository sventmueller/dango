//! The terminals the iPhone watches (E253, E269): a fetch of a terminal's lines has the Mac keep them in a `Detail`
//! record of its own, [`live_record`], for [`LIVE_WATCH_MS`], written again at most every second while they change.
//! The iPhone reads that record by name, which sees each write at once, instead of sending a command per look.

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_cloud::Value;
use ide_companion::{
    DETAIL_AT, DETAIL_FIELD, DETAIL_INLINE_BYTES, DETAIL_TYPE, Detail, LIVE_WATCH_MS, live_record, to_json,
};
use ide_core::main_thread::{main_after, main_soon};

use crate::held::Watch;
use crate::state::{Link, State, private};

/// How often the Mac looks at the watched terminals.
const STEP: Duration = Duration::from_secs(1);

/// The iPhone fetched terminal `session`: watch it for [`LIVE_WATCH_MS`] from now.
pub(crate) fn watch(cx: &Rc<State>, session: &str) {
    let until = Instant::now() + Duration::from_secs_f64(LIVE_WATCH_MS / 1000.0);
    cx.live
        .watched
        .borrow_mut()
        .entry(session.to_owned())
        .and_modify(|watch| watch.until = until)
        .or_insert(Watch {
            until,
            hash: None,
            saving: false,
        });
    if !cx.live.ticking.replace(true) {
        let back = cx.back();
        main_soon(move || {
            back.with(tick);
        });
    }
}

/// Saves the lines of each watched terminal that changed and ends the watches that ran out or whose terminal closed.
fn tick(cx: &Rc<State>) {
    let live = &cx.live;
    let Some(link) = cx.link() else {
        live.watched.borrow_mut().clear();
        live.ticking.set(false);
        return;
    };
    let now = Instant::now();
    let sessions: Vec<String> = live.watched.borrow().keys().cloned().collect();
    for session in sessions {
        let running = live
            .watched
            .borrow()
            .get(&session)
            .is_some_and(|watch| watch.until > now);
        let tail = running
            .then(|| crate::terminal_lines::read_tail(cx, &link.prefix, &session))
            .flatten();
        let Some(tail) = tail else {
            live.watched.borrow_mut().remove(&session);
            delete(link, &session);
            continue;
        };
        let json = to_json(&Detail::Text(tail));
        // Too large to go inline: the iPhone keeps fetching it by command.
        if json.len() > DETAIL_INLINE_BYTES {
            continue;
        }
        let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one(&json);
        let wanted = live
            .watched
            .borrow_mut()
            .get_mut(&session)
            .is_some_and(|watch| watch.wants(hash));
        if wanted {
            save(cx, link, session, json);
        }
    }
    if live.watched.borrow().is_empty() {
        live.ticking.set(false);
        return;
    }
    let back = cx.back();
    main_after(STEP, move || {
        back.with(tick);
    });
}

fn save(cx: &Rc<State>, link: &Link, session: String, json: String) {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0);
    let fields = [(DETAIL_FIELD, private(cx, json)), (DETAIL_AT, Value::Number(at))];
    let back = cx.back();
    link.cloud
        .at(ide_cloud::Priority::Watched)
        .save(DETAIL_TYPE, &live_record(&session), &fields, move |done| {
            if let Err(why) = &done {
                ide_core::diag::report("writing a terminal's lines for the iPhone", why);
            }
            main_soon(move || {
                back.with(|cx| {
                    if let Some(watch) = cx.live.watched.borrow_mut().get_mut(&session) {
                        watch.saved(done.is_ok());
                    }
                });
            });
        });
}

fn delete(link: &Link, session: &str) {
    link.cloud.delete(&live_record(session), |done| {
        if let Err(why) = done {
            ide_core::diag::report("removing a terminal's lines for the iPhone", why);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_saves_changed_lines_once_and_retries_a_failed_save() {
        let mut watch = Watch {
            until: Instant::now(),
            hash: None,
            saving: false,
        };
        assert!(watch.wants(1));
        assert!(!watch.wants(2), "one save at a time");
        watch.saved(true);
        assert!(!watch.wants(1), "unchanged lines are not saved again");
        assert!(watch.wants(2));
        watch.saved(false);
        assert!(watch.wants(2), "a failed save is tried again");
    }

    use crate::testing::{Room, id_of, stage};
    use ide_cloud::Priority;

    #[test]
    fn a_watch_without_the_link_ends_at_the_next_look() {
        let cx = crate::testing::unlinked();
        watch(&cx, "mac-1-7");
        watch(&cx, "mac-1-7");
        assert_eq!(cx.live.watched.borrow().len(), 1, "a second fetch renews the watch");
        assert!(cx.live.ticking.get());
        tick(&cx);
        assert!(cx.live.watched.borrow().is_empty() && !cx.live.ticking.get());
    }

    #[test]
    fn a_watched_terminal_that_closed_or_ran_out_loses_its_record() {
        let stage = stage(vec![Room::new(1, None).terminal(7, "zsh", None)]);
        let (cx, fake) = stage.linked("mac");
        let open = format!("{}-7", id_of(&cx, "mac", 1));
        watch(&cx, &open);
        cx.live.watched.borrow_mut().insert(
            "mac-1-8".to_owned(),
            Watch {
                until: Instant::now(),
                hash: None,
                saving: false,
            },
        );
        tick(&cx);
        let mut deleted = fake.names("delete");
        deleted.sort();
        let mut expected = [live_record("mac-1-8"), live_record(&open)];
        expected.sort();
        assert_eq!(deleted, expected);
        assert!(cx.live.watched.borrow().is_empty() && !cx.live.ticking.get());
    }

    #[test]
    fn a_terminals_lines_are_saved_privately_as_what_the_iphone_watches() {
        let stage = stage(Vec::new());
        let (cx, fake) = stage.linked("mac");
        let link = cx.link().unwrap();
        save(&cx, link, "mac-1-7".to_owned(), "{}".to_owned());
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (
                calls[0].op,
                calls[0].priority,
                calls[0].kind.as_str(),
                calls[0].name.as_str()
            ),
            ("save", Priority::Watched, DETAIL_TYPE, live_record("mac-1-7").as_str())
        );
        assert_eq!(
            calls[0].fields[0],
            (
                DETAIL_FIELD.to_owned(),
                Value::Private {
                    text: "{}".to_owned(),
                    sealed: false
                }
            )
        );
        assert!(matches!(calls[0].fields[1], (ref key, Value::Number(_)) if key == DETAIL_AT));
    }
}
