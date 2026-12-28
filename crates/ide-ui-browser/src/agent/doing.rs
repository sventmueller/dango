//! What each kind of call does with a page whose site is allowed.

use std::path::Path;
use std::time::{Duration, Instant};

use block2::RcBlock;
use ide_core::lane::DISK;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_foundation::{NSData, NSError, NSPoint, NSRect, NSSize};

use super::Fault;
use super::calls::{Files, Mocking, Reply, Sought, Step, Work};
use super::page::{self, Script};
use super::picture::{self, Shot, Taken};
use super::view::AgentView;
use super::{hooks, network, scripts};
use crate::web;
use ide_ui_common::back::Back;
use ide_ui_common::util::{guarded, main_after, main_soon};

/// How often a call that waits for a text looks for it.
const LOOK: Duration = Duration::from_millis(250);
/// How long a page of another size gets to lay itself out before its picture is taken.
const LAID_OUT: Duration = Duration::from_millis(500);
/// The longest page a picture shows whole, in points.
const TALLEST: f64 = 16_000.0;

/// Four numbers a script answered, as a place in the page.
fn place(told: &str) -> Option<NSRect> {
    let mut numbers = told.split(' ').map(str::parse::<f64>);
    let mut next = || numbers.next()?.ok().filter(|number| number.is_finite());
    let origin = NSPoint::new(next()?, next()?);
    Some(NSRect::new(origin, NSSize::new(next()?, next()?)))
}

impl AgentView {
    /// Moves the page in its history for the call `number`; each site is asked for on the way.
    pub(super) fn go(&self, number: u64, step: Step) {
        let state = web::state(self.web());
        let nowhere = |way: &str| self.answer(number, Err(Fault::Page(format!("there is no page to go {way} to"))));
        match step {
            Step::Back if state.back => web::go_back(self.web()),
            Step::Back => nowhere("back"),
            Step::Forward if state.forward => web::go_forward(self.web()),
            Step::Forward => nowhere("forward"),
            Step::Reload => self.reload_page(),
        }
    }

    /// Does what the call `number` asks of the page of `origin`, none for the empty page.
    pub(super) fn work(&self, number: u64, origin: Option<&str>, work: Work) {
        let tell = |told: Result<String, Fault>| self.answer(number, told.map(Reply::Text));
        match work {
            Work::Load(_) | Work::Go(_) => {}
            Work::Read(script) => self.read(number, &script),
            Work::Act(script) => self.act(number, &script),
            Work::Tell(script) => self.run(number, &script, |view, number, told| {
                view.answer(number, told.map(Reply::Text));
            }),
            Work::Evaluate(forms) => self.evaluate(number, *forms),
            Work::Wait(sought) => {
                let until = Instant::now() + Duration::from_secs(sought.seconds.into());
                self.seek(number, sought, until);
            }
            Work::Picture { shot, keeps } => self.picture(number, shot, keeps),
            Work::Pdf => self.pdf(number),
            Work::Console => tell(Ok(self.ivars().log.text())),
            Work::Traffic { filter, request } => self.requests(number, filter, &request),
            Work::Mocks(change) => tell(self.mock(change)),
            Work::Emulate(asked) => tell(self.emulate(&asked)),
            Work::Store(asked) if asked.kind == "cookies" => self.cookies(number, &self.page().url, asked),
            Work::Store(asked) => {
                let script = scripts::storage(&asked.kind, &asked.action, &asked.name, &asked.value);
                self.work(number, origin, Work::Tell(script));
            }
            Work::Upload { element, files } => self.upload(number, origin, &element, files),
        }
    }

    fn read(&self, number: u64, script: &Script) {
        let pages = self.ivars().pages.get();
        self.run(number, script, move |view, number, told| {
            if told.is_ok() {
                view.ivars().read.set(Some(pages));
            }
            let page = view.page();
            view.answer(
                number,
                told.map(|text| Reply::Text(page::reading(&page.title, &page.url, &text))),
            );
        });
    }

    fn act(&self, number: u64, script: &Script) {
        if script.names_element() && self.ivars().read.get() != Some(self.ivars().pages.get()) {
            return self.answer(number, Err(Fault::Stale));
        }
        self.run(number, script, |view, number, told| {
            // A click that leads to another page can take the script's answer with the page it left.
            if let Err(fault) = told
                && !view.moved()
            {
                return view.answer(number, Err(fault));
            }
            view.settle(None);
        });
    }

    fn evaluate(&self, number: u64, [expression, lines]: [Script; 2]) {
        self.run(number, &expression, move |view, number, told| {
            // What the script itself throws comes as its answer, so only one that does not parse fails like this.
            let is_no_expression = matches!(&told, Err(Fault::Unparsed(_)));
            if is_no_expression {
                return view.run(number, &lines, |view, number, told| view.evaluated(number, told));
            }
            view.evaluated(number, told);
        });
    }

    fn evaluated(&self, number: u64, told: Result<String, Fault>) {
        match told {
            Ok(text) => self.settle(Some(text)),
            Err(_) if self.moved() => self.settle(None),
            Err(fault) => self.answer(number, Err(fault)),
        }
    }

    /// Looks for what `sought` names until it is so or `until` passed.
    fn seek(&self, number: u64, sought: Sought, until: Instant) {
        if sought.text.is_empty() && sought.gone.is_empty() {
            return self.seek_later(number, sought, until, until.saturating_duration_since(Instant::now()));
        }
        let script = scripts::wait(&sought.text, &sought.gone);
        self.run(number, &script, move |view, number, told| {
            // A page that goes meanwhile takes the answer with it, and the next one is looked at.
            if told.as_deref() == Ok("yes") {
                return view.settle(None);
            }
            view.seek_later(number, sought.clone(), until, LOOK);
        });
    }

    fn seek_later(&self, number: u64, sought: Sought, until: Instant, pause: Duration) {
        let back = Back::new(self.agents(), MainThreadMarker::from(self));
        main_after(pause, move || {
            back.with(|agents| {
                let Some(view) = agents.calling(number) else { return };
                let only_time = sought.text.is_empty() && sought.gone.is_empty();
                if only_time {
                    view.settle(None);
                } else if Instant::now() < until {
                    view.seek(number, sought, until);
                } else {
                    let why = format!(
                        "the page did not come to that within {} seconds; read it",
                        sought.seconds
                    );
                    view.answer(number, Err(Fault::Page(why)));
                }
            });
        });
    }

    fn picture(&self, number: u64, shot: Shot, keeps: bool) {
        let element = match &shot {
            Shot::Visible => return self.take(number, None, keeps),
            Shot::Whole => "",
            Shot::Element(id) => id.as_str(),
        };
        if !element.is_empty() && self.ivars().read.get() != Some(self.ivars().pages.get()) {
            return self.answer(number, Err(Fault::Stale));
        }
        let is_whole = shot == Shot::Whole;
        self.run(number, &scripts::measure(element), move |view, number, told| {
            let measured = told.and_then(|told| place(&told).ok_or(Fault::Picture));
            match measured {
                Err(fault) => view.answer(number, Err(fault)),
                Ok(part) if is_whole => view.whole(number, part.size, keeps),
                Ok(part) => view.take(number, Some(part), keeps),
            }
        });
    }

    /// Takes the picture of the whole page, which gets the room for it meanwhile.
    fn whole(&self, number: u64, size: NSSize, keeps: bool) {
        self.resize(Some((size.width, size.height.min(TALLEST))));
        if size.height > TALLEST {
            self.note(
                "picture",
                &format!("shows the first {TALLEST} of {} pixels of the page", size.height),
            );
        }
        let (back, id) = (Back::new(self.agents(), MainThreadMarker::from(self)), self.id());
        main_after(LAID_OUT, move || {
            back.with(|agents| {
                let Some(view) = agents.with_id(id) else { return };
                if view.call() == Some(number) {
                    view.take(number, None, keeps);
                } else {
                    view.resize(view.ivars().room.size.get());
                }
            });
        });
    }

    fn take(&self, number: u64, part: Option<NSRect>, keeps: bool) {
        let view = Weak::from(self);
        picture::take(self.web(), part, keeps, move |taken| {
            let Some(view) = view.load() else { return };
            view.resize(view.ivars().room.size.get());
            match taken {
                Err(fault) => view.answer(number, Err(fault)),
                Ok(taken) => view.taken(number, taken),
            }
        });
    }

    fn taken(&self, number: u64, (picture, full): Taken) {
        match full {
            None => self.answer(number, Ok(Reply::Picture(picture))),
            Some(full) => self.keep(number, "screenshot.png", full, move |path| {
                let mut picture = picture;
                picture.file = Some(path.to_path_buf());
                Reply::Picture(picture)
            }),
        }
    }

    fn pdf(&self, number: u64) {
        let view = Weak::from(self);
        let handler = RcBlock::new(move |data: *mut NSData, _error: *mut NSError| {
            guarded((), || {
                let Some(view) = view.load() else { return };
                // SAFETY: WebKit hands over the data, or nil, valid for the duration of the call.
                let Some(data) = (unsafe { data.as_ref() }) else {
                    let why = "WebKit made no PDF of this page";
                    return view.answer(number, Err(Fault::Page(why.to_string())));
                };
                view.keep(number, "page.pdf", data.to_vec(), |path| {
                    Reply::Text(format!("Saved as {}, one sheet as long as the page.", path.display()))
                });
            });
        });
        // SAFETY: Without a configuration the whole page is taken; WebKit copies the block.
        unsafe { self.web().createPDFWithConfiguration_completionHandler(None, &handler) };
    }

    /// Writes `bytes` into the agent's folder and answers the call `number` with what `reply` makes of the path.
    fn keep(&self, number: u64, name: &str, bytes: Vec<u8>, reply: impl FnOnce(&Path) -> Reply + Send + 'static) {
        let Some(path) = self.ivars().files.take(name) else {
            let why = "this browser keeps no more files; close its tabs to begin anew";
            return self.answer(number, Err(Fault::Page(why.to_string())));
        };
        let (back, id) = (Back::new(self.agents(), MainThreadMarker::from(self)), self.id());
        let size = bytes.len() as u64;
        let file = path.clone();
        let queued = DISK.try_run(move || {
            let written = ide_core::atomic_write::create(&file, &bytes);
            main_soon(move || {
                back.with(|agents| {
                    let Some(view) = agents.with_id(id) else { return };
                    match written {
                        Ok(()) => {
                            view.ivars().files.done(&file, size);
                            view.answer(number, Ok(reply(&file)));
                        }
                        Err(error) => {
                            view.ivars().files.gone(&file);
                            view.answer(number, Err(Fault::Page(format!("the file was not written: {error}"))));
                        }
                    }
                });
            });
        });
        if queued.is_err() {
            self.ivars().files.gone(&path);
            self.answer(number, Err(Fault::Page("the disk is busy; try again".to_string())));
        }
    }

    fn requests(&self, number: u64, filter: String, request: &str) {
        if !request.is_empty() {
            let whole = self.ivars().traffic.whole(request);
            let none = || Fault::Page("no request of this page has this id; list them without `request`".to_string());
            return self.answer(number, whole.map(Reply::Text).ok_or_else(none));
        }
        self.run(number, &scripts::resources(), move |view, number, told| {
            let url = view.page().url;
            let text = told.map(|resources| view.ivars().traffic.text(&url, &filter, &resources));
            view.answer(number, text.map(Reply::Text));
        });
    }

    fn mock(&self, change: Mocking) -> Result<String, Fault> {
        let mut mocks = self.ivars().mocks.borrow_mut();
        match change {
            Mocking::List => return Ok(network::listed(&mocks)),
            Mocking::Clear => mocks.clear(),
            Mocking::Add(mock) => network::add(&mut mocks, mock)?,
        }
        // SAFETY: The view's own content controller, on the main thread.
        let controller = unsafe { self.web().configuration().userContentController() };
        hooks::run_first(MainThreadMarker::from(self), &controller, &mocks);
        network::update(&mocks).run(self.web(), &self.ivars().world, |_| {});
        Ok(network::listed(&mocks))
    }

    fn upload(&self, number: u64, origin: Option<&str>, element: &str, files: Files) {
        if origin != Some(&*files.origin) {
            let why = "the page went to another site meanwhile, so nothing was uploaded";
            return self.answer(number, Err(Fault::Page(why.to_string())));
        }
        self.offer(files);
        self.act(number, &scripts::chooser(element));
    }

    /// Runs `script` for the call `number`; `then` gets its answer while that call still waits.
    fn run(&self, number: u64, script: &Script, then: impl Fn(&AgentView, u64, Result<String, Fault>) + 'static) {
        let view = Weak::from(self);
        script.run(self.web(), &self.ivars().world, move |told| {
            if let Some(view) = view.load().filter(|view| view.call() == Some(number)) {
                then(&view, number, told);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_four_numbers() {
        let rect = place("1 2.5 300 40").unwrap();
        assert_eq!((rect.origin.x, rect.origin.y), (1.0, 2.5));
        assert_eq!((rect.size.width, rect.size.height), (300.0, 40.0));
        assert!(place("1 2 3").is_none() && place("1 2 NaN 4").is_none());
    }
}
