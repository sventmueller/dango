//! How this Mac answers a command of the iPhone (E248, E249): a receipt for every command, and for a fetch first the
//! detail it asked for. Both records live ten minutes; the Mac removes older ones at launch and after each answer.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_cloud::Value;
use ide_companion::{
    DETAIL_ASSET, DETAIL_AT, DETAIL_FIELD, DETAIL_INLINE_BYTES, DETAIL_LIFETIME_MS, DETAIL_TYPE, Detail, Forwarded,
    Outcome, RECEIPT_FIELD, RECEIPT_TYPE, Receipt, detail_record, receipt_record, to_json,
};
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_core::main_thread::{main_after, main_soon};
use splat_i18n::t;

use crate::State;

/// How long after an answer the Mac looks for old ones to remove.
const SWEEP_AFTER: Duration = Duration::from_secs(11 * 60);

/// The answer still owed to one command; [`Answer::done`] or [`Answer::detail`] gives it. It carries only the
/// command's id, so a worker thread can hold it and hand it back to the main thread.
#[derive(Debug)]
#[must_use = "the iPhone waits for every command's answer"]
pub struct Answer {
    command: String,
    /// Where the answer goes instead of iCloud, for a command the app's server handed on.
    to: Option<Sink>,
}

/// What takes the answer to a command the app's server handed on.
pub(crate) struct Sink(Box<dyn FnOnce(Forwarded) + Send>);

impl std::fmt::Debug for Sink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sink")
    }
}

impl Answer {
    pub(super) fn new(command: &str) -> Answer {
        Answer {
            command: command.to_owned(),
            to: None,
        }
    }

    /// The answer to a command the app's server handed on, which goes to `to` instead of iCloud.
    pub(super) fn forwarded(to: impl FnOnce(Forwarded) + Send + 'static) -> Answer {
        Answer {
            command: "forwarded".to_owned(),
            to: Some(Sink(Box::new(to))),
        }
    }

    /// Writes the receipt: carried out, or refused with why in one sentence.
    pub fn done(self, result: Result<(), Explained>) {
        #[cfg(feature = "selftest")]
        heard(match &result {
            Ok(()) => "done".to_owned(),
            Err(why) => format!("refused: {}", why.0),
        });
        if let Some(to) = self.to {
            return (to.0)(Forwarded {
                outcome: match result {
                    Ok(()) => Outcome::Done,
                    Err(why) => Outcome::Refused(why.0),
                },
                detail: None,
                asset: None,
            });
        }
        receipt(&crate::state(), &self.command, result);
    }

    /// Hands the detail `json` and the file `asset` that goes with it to the server that asked.
    fn forward_detail(to: Sink, json: String, asset: Option<PathBuf>) {
        (to.0)(Forwarded {
            outcome: Outcome::Done,
            detail: Some(json),
            asset,
        });
    }

    /// Refuses the command with why in one sentence.
    pub fn refuse(self, why: impl Into<String>) {
        self.done(Err(Explained(why.into())));
    }

    /// Writes `detail` and then the receipt, or refuses with why there is none.
    pub fn detail(self, detail: Result<Detail, Explained>) {
        #[cfg(feature = "selftest")]
        if let Ok(detail) = &detail {
            heard(format!("detail: {}", to_json(detail)));
        }
        let detail = match detail {
            Ok(detail) => detail,
            Err(why) => return self.done(Err(why)),
        };
        let json = to_json(&detail);
        if let Some(to) = self.to {
            return Answer::forward_detail(to, json, None);
        }
        let cx = crate::state();
        let cx = &*cx;
        if cx.link().is_none() {
            return;
        }
        if json.len() <= DETAIL_INLINE_BYTES {
            let detail = vec![(DETAIL_FIELD, crate::commands::private(cx, json))];
            return save_detail(cx, self.command, detail, None);
        }
        let path = std::env::temp_dir().join(format!("companion-detail-{}.json", self.command));
        let write = move || ide_core::atomic_write::write(&path, json.as_bytes()).map(|()| path);
        self.after(
            Off::Lane(&ide_core::lane::UPKEEP),
            write,
            |cx, written, answer: Answer| match written {
                Ok(path) => save_detail(
                    cx,
                    answer.command,
                    vec![(DETAIL_ASSET, Value::Asset(path.clone()))],
                    Some(path),
                ),
                Err(error) => answer.done(Err(Explained::of(&error))),
            },
        );
    }
}

#[cfg(feature = "selftest")]
thread_local! {
    static HEARD: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(feature = "selftest")]
fn heard(what: String) {
    HEARD.with(|heard| heard.borrow_mut().push(what));
}

/// The answers given since the last call, oldest first.
#[cfg(feature = "selftest")]
pub(crate) fn take_heard() -> Vec<String> {
    HEARD.with(|heard| std::mem::take(&mut *heard.borrow_mut()))
}

/// Saves the detail of `command` as `values` and its receipt in one request, so the iPhone finds both at once; `file`
/// is a scratch file of an asset, removed once saved. A detail CloudKit refused leaves a refusal as the receipt.
fn save_detail(cx: &State, command: String, values: Vec<(&'static str, Value)>, file: Option<PathBuf>) {
    let Some(link) = cx.link() else {
        if let Some(file) = file {
            let _ = ide_core::atomic_write::remove(&file);
        }
        return;
    };
    let mut detail = values;
    detail.push((DETAIL_AT, Value::Number(now())));
    let carried_out = receipt_fields(cx, &command, Ok(()));
    let (detail_name, receipt_name) = (detail_record(&command), receipt_record(&command));
    let records: [ide_cloud::Record<'_>; 2] = [
        (DETAIL_TYPE, &detail_name, &detail),
        (RECEIPT_TYPE, &receipt_name, &carried_out),
    ];
    let back = crate::Back;
    link.cloud.save_all(&records, move |saved| {
        if let Some(file) = file {
            let _ = ide_core::atomic_write::remove(&file);
        }
        if let Err(why) = saved {
            main_soon(move || {
                back.with(|cx| receipt(cx, &command, Err(Explained(why.to_string()))));
            });
        }
    });
    sweep_later();
}

/// Where an answer's blocking work runs.
#[derive(Clone, Copy)]
pub enum Off {
    /// On a lane of the app, for short work.
    Lane(&'static Lane),
    /// On a thread of its own, named so, for work that may take minutes such as the network or git hooks.
    Thread(&'static str),
}

impl Answer {
    /// Runs `work` off the main thread and hands its result with this answer to `then` on the main thread; refuses
    /// when no thread takes the work or it panicked.
    pub fn after<T: Send + 'static>(
        self,
        off: Off,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&State, T, Answer) + Send + 'static,
    ) {
        let back = crate::Back;
        let Answer { command, to } = self;
        let failed = command.clone();
        let deliver = move |result: Option<T>| {
            main_soon(move || {
                back.with(|cx| {
                    let answer = Answer { command, to };
                    match result {
                        Some(value) => then(cx, value, answer),
                        None => answer.refuse(t("Auf dem Mac ist dabei ein Fehler aufgetreten.")),
                    }
                });
            });
        };
        let started = match off {
            Off::Lane(lane) => lane.ask(work, deliver).is_ok(),
            Off::Thread(name) => crate::spawn(name, move || deliver(ide_core::lane::contained(work))).is_ok(),
        };
        if !started {
            // The answer went with the work that did not start, and its sink with it.
            Answer::new(&failed).refuse(t("Der Mac ist gerade beschäftigt. Bitte gleich noch einmal."));
        }
    }

    /// Answers with the preview `work` reads off the main thread and the file it names, which CloudKit uploads as it
    /// is (E264).
    pub(super) fn preview_after(
        self,
        work: impl FnOnce() -> Result<(Detail, Option<PathBuf>), Explained> + Send + 'static,
    ) {
        self.after(
            Off::Lane(&ide_core::lane::PREVIEW),
            work,
            |cx, found, answer| match found {
                Ok((detail, file)) if answer.to.is_some() => {
                    if let Some(to) = answer.to {
                        Answer::forward_detail(to, to_json(&detail), file);
                    }
                }
                Ok((detail, file)) => {
                    let mut values = vec![(DETAIL_FIELD, crate::commands::private(cx, to_json(&detail)))];
                    values.extend(file.map(|file| (DETAIL_ASSET, Value::Asset(file))));
                    save_detail(cx, answer.command, values, None);
                }
                Err(why) => answer.done(Err(why)),
            },
        );
    }

    /// Answers with the detail `work` reads off the main thread.
    pub fn detail_after(self, off: Off, work: impl FnOnce() -> Result<Detail, Explained> + Send + 'static) {
        self.after(off, work, |_, detail, answer| answer.detail(detail));
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

fn receipt(cx: &State, command: &str, result: Result<(), Explained>) {
    let Some(link) = cx.link() else {
        return;
    };
    let fields = receipt_fields(cx, command, result);
    link.cloud
        .save(RECEIPT_TYPE, &receipt_record(command), &fields, |done| {
            if let Err(why) = done {
                ide_core::diag::report("answering a command of the iPhone", why);
            }
        });
}

fn receipt_fields(cx: &State, command: &str, result: Result<(), Explained>) -> [(&'static str, Value); 2] {
    let at = now();
    let receipt = Receipt {
        command: command.to_owned(),
        outcome: match result {
            Ok(()) => Outcome::Done,
            Err(why) => Outcome::Refused(why.0),
        },
        // Whole milliseconds since 1970 fit a u64 for the next 500 million years.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a positive time in ms"
        )]
        at: at as u64,
    };
    [
        (RECEIPT_FIELD, crate::commands::private(cx, to_json(&receipt))),
        (DETAIL_AT, Value::Number(at)),
    ]
}

fn sweep_later() {
    let back = crate::Back;
    main_after(SWEEP_AFTER, move || {
        back.with(sweep);
    });
}

/// Removes the details and receipts older than their lifetime, whichever Mac wrote them.
pub(crate) fn sweep(cx: &State) {
    let Some(link) = cx.link() else {
        return;
    };
    for kind in [DETAIL_TYPE, RECEIPT_TYPE] {
        let back = crate::Back;
        link.cloud.query(kind, &[DETAIL_AT], move |found| {
            let Ok(records) = found else { return };
            let old = expired(records, now());
            ide_core::main_thread::main_soon(move || {
                back.with(|cx| {
                    let Some(link) = cx.link() else { return };
                    for name in old {
                        link.cloud.delete(&name, |done| {
                            if let Err(why) = done {
                                ide_core::diag::report("removing an old answer for the iPhone", why);
                            }
                        });
                    }
                });
            });
        });
    }
}

/// The names of `records` older than their lifetime at `now`, or without the time they were written.
fn expired(records: Vec<(String, ide_cloud::Fields)>, now: f64) -> Vec<String> {
    records
        .into_iter()
        .filter(|(_, fields)| {
            let at = fields.iter().find_map(|(key, value)| match value {
                Value::Number(at) if key == DETAIL_AT => Some(*at),
                _ => None,
            });
            at.is_none_or(|at| now - at > DETAIL_LIFETIME_MS)
        })
        .map(|(name, _)| name)
        .collect()
}

#[cfg(test)]
mod tests;
