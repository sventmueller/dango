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
    /// The iPhone's id of a command the server handed on, where the server named it.
    origin: Option<String>,
}

/// Why a command was not carried out, or may not have been, with why in one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    Refused(Explained),
    /// It may have taken effect or not, so the iPhone sends it again only under its id (E412).
    Unclear(Explained),
}

impl From<Explained> for Failed {
    fn from(why: Explained) -> Failed {
        Failed::Refused(why)
    }
}

impl From<ide_ui_agent::Unsent> for Failed {
    fn from(unsent: ide_ui_agent::Unsent) -> Failed {
        match unsent {
            ide_ui_agent::Unsent::Refused(why) => Failed::Refused(why),
            ide_ui_agent::Unsent::Unclear(why) | ide_ui_agent::Unsent::Unknowable(why) => Failed::Unclear(why),
        }
    }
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
            origin: None,
        }
    }

    /// The answer to a command the app's server handed on, which goes to `to` instead of iCloud; `origin` is the
    /// iPhone's id of that command where the server named it.
    pub(super) fn forwarded(to: impl FnOnce(Forwarded) + Send + 'static, origin: Option<String>) -> Answer {
        Answer {
            command: "forwarded".to_owned(),
            to: Some(Sink(Box::new(to))),
            origin,
        }
    }

    /// The id of the iPhone's command this answers, also of one the server handed on where it named it.
    pub(crate) fn command(&self) -> Option<&str> {
        match &self.to {
            None => Some(self.command.as_str()),
            Some(_) => self.origin.as_deref(),
        }
    }

    /// Writes the receipt: carried out, or refused with why in one sentence.
    pub fn done(self, result: Result<(), Explained>) {
        self.finish(result.map_err(Failed::Refused));
    }

    /// Writes the receipt: carried out, refused, or unclear whether it took effect, with why in one sentence.
    pub fn finish(self, result: Result<(), Failed>) {
        #[cfg(feature = "selftest")]
        heard(match &result {
            Ok(()) => "done".to_owned(),
            Err(Failed::Refused(why)) => format!("refused: {}", why.0),
            Err(Failed::Unclear(why)) => format!("unclear: {}", why.0),
        });
        if let Some(to) = self.to {
            return (to.0)(match result {
                Ok(()) => Forwarded {
                    outcome: Outcome::Done,
                    detail: None,
                    asset: None,
                    unclear: false,
                },
                Err(Failed::Refused(why)) => Forwarded::refused(why.0),
                Err(Failed::Unclear(why)) => Forwarded::unclear(why.0),
            });
        }
        let cx = crate::state();
        crate::commands::ended(&cx, &self.command, &result);
        receipt(&cx, &self.command, result);
    }

    /// Answers that the command may have taken effect or not, with why in one sentence.
    pub fn unclear(self, why: impl Into<String>) {
        self.finish(Err(Failed::Unclear(Explained(why.into()))));
    }

    /// Hands the detail `json` and the file `asset` that goes with it to the server that asked.
    fn forward_detail(to: Sink, json: String, asset: Option<PathBuf>) {
        (to.0)(Forwarded {
            outcome: Outcome::Done,
            detail: Some(json),
            asset,
            unclear: false,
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
        self.read_after(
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
    crate::commands::ended(cx, &command, &Ok(()));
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
                back.with(|cx| receipt(cx, &command, Err(Failed::Refused(Explained(why.to_string())))));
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
    /// when no thread takes the work, and answers unclear when it panicked, as it may have changed something first.
    pub fn after<T: Send + 'static>(
        self,
        off: Off,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&State, T, Answer) + Send + 'static,
    ) {
        self.off_main(off, work, then, |answer, why| answer.unclear(why));
    }

    /// As [`Answer::after`] for `work` that only reads, which refuses when it panicked.
    fn read_after<T: Send + 'static>(
        self,
        off: Off,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&State, T, Answer) + Send + 'static,
    ) {
        self.off_main(off, work, then, |answer, why| answer.refuse(why));
    }

    fn off_main<T: Send + 'static>(
        self,
        off: Off,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&State, T, Answer) + Send + 'static,
        panicked: fn(Answer, &'static str),
    ) {
        let back = crate::Back;
        let Answer { command, to, origin } = self;
        let failed = command.clone();
        let deliver = move |result: Option<T>| {
            main_soon(move || {
                back.with(|cx| {
                    let answer = Answer { command, to, origin };
                    match result {
                        Some(value) => then(cx, value, answer),
                        None => panicked(answer, t("Auf dem Mac ist dabei ein Fehler aufgetreten.")),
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
        self.read_after(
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
        self.read_after(off, work, |_, detail, answer| answer.detail(detail));
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

fn receipt(cx: &State, command: &str, result: Result<(), Failed>) {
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

fn receipt_fields(cx: &State, command: &str, result: Result<(), Failed>) -> [(&'static str, Value); 2] {
    let at = now();
    [
        (
            RECEIPT_FIELD,
            crate::commands::private(cx, to_json(&receipt_of(command, result, at))),
        ),
        (DETAIL_AT, Value::Number(at)),
    ]
}

/// The receipt of `command` with `result` at `at`, in milliseconds since 1970; an unclear one reads as a refusal to an
/// older iPhone.
fn receipt_of(command: &str, result: Result<(), Failed>, at: f64) -> Receipt {
    let (outcome, unclear) = match result {
        Ok(()) => (Outcome::Done, false),
        Err(Failed::Refused(why)) => (Outcome::Refused(why.0), false),
        Err(Failed::Unclear(why)) => (Outcome::Refused(why.0), true),
    };
    Receipt {
        command: command.to_owned(),
        outcome,
        // Whole milliseconds since 1970 fit a u64 for the next 500 million years.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a positive time in ms"
        )]
        at: at as u64,
        unclear,
    }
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
