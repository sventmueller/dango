//! The browser of an agent (E583): its own tab, whose pages the user allows site by site.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use ide_mcp::link::{Outcome, Part};
use ide_mcp::policy::is_this_mac;
use ide_mcp::reading::foreign;
use ide_mcp::wire::ANSWERING;
use ide_mcp::wire::Call::Site;
use ide_ui_browser::agent::{self, Allow, Caller, Direction, Fault, Page, Part as Shown};
use ide_wire::capability;
use objc2::MainThreadMarker;

use super::errands::{Call, Job};
use crate::util::main_soon;
use crate::window::AppContext;

/// How much longer than the user a server may take to answer.
const BEYOND: Duration = Duration::from_secs(30);

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let caller = Caller {
        who: job.who.clone(),
        errand: job.errand.clone(),
        allow: allow(job),
    };
    let (cancel, taken_back) = (call.cancel.clone(), (job.who.clone(), job.errand.clone()));
    start(cx, call, job, &caller);
    let back = cx.back();
    cancel.on_cancel(move || {
        main_soon(move || {
            let (who, errand) = taken_back;
            back.with(|cx| agent::cancel(cx.browser().agents(), &who, &errand));
        });
    });
}

fn start(cx: &AppContext, call: Call, job: &Job, caller: &Caller) {
    let agents = cx.browser().agents();
    match call.tool.name {
        "browser_open" => {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let url = call.text("url").to_owned();
            if job.is_remote() && is_this_mac(&origin(&url)) {
                return call.fail(
                    "The browser runs on the user's Mac, where this address leads elsewhere than on the machine you work \
                     on. Check the server with your own tools, such as curl.",
                );
            }
            agent::open(agents, mtm, caller, &url, |page| paged(call, page));
        }
        "browser_read" => agent::read(agents, caller, |text| read(call, text)),
        "browser_console" => agent::console(agents, caller, |text| read(call, text)),
        "browser_click" => {
            let element = call.text("element").to_owned();
            agent::click(agents, caller, &element, |page| paged(call, page));
        }
        "browser_type" => {
            let (element, text) = (call.text("element").to_owned(), call.text("text").to_owned());
            let submit = call.arguments["submit"].as_bool().unwrap_or_default();
            agent::type_text(agents, caller, &element, &text, submit, |page| paged(call, page));
        }
        "browser_scroll" => {
            let direction = match call.text("direction") {
                "up" => Direction::Up,
                _ => Direction::Down,
            };
            agent::scroll(agents, caller, direction, |shown| match shown {
                Ok(shown) => call.done(shown),
                Err(fault) => failed(call, &fault),
            });
        }
        "browser_screenshot" => agent::screenshot(agents, caller, |picture| match picture {
            Ok(picture) => call.reply.done(Outcome {
                parts: vec![Part::Picture {
                    media_type: picture.media_type.to_owned(),
                    base64: base64::engine::general_purpose::STANDARD.encode(&picture.bytes),
                }],
                failed: false,
            }),
            Err(fault) => failed(call, &fault),
        }),
        _ => call.fail("The app does not know this tool."),
    }
}

/// The scheme, host and port `url` begins with.
fn origin(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return format!("http://{}", url.split('/').next().unwrap_or_default());
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    format!("{scheme}://{host}")
}

/// Tells the agent why nothing came of its call, the page's own words marked as such.
fn failed(call: Call, fault: &Fault) {
    let why = fault.to_string();
    call.fail(if fault.quotes_page() {
        foreign("the page", &why)
    } else {
        why
    });
}

fn read(call: Call, text: Result<String, Fault>) {
    match text {
        Ok(text) => call.done(foreign("the page", &text)),
        Err(fault) => failed(call, &fault),
    }
}

fn paged(call: Call, page: Result<Page, Fault>) {
    match page {
        Ok(page) => call.done(foreign(
            "the page",
            &format!("Title: {}\nURL: {}", page.title, page.url),
        )),
        Err(fault) => failed(call, &fault),
    }
}

/// Has the server say of each site beyond this Mac whether the agent may open it: each time, as the user can take that
/// back. It asks the user about a page where that is open, never about a frame.
fn allow(job: &Job) -> Allow {
    let job = job.clone();
    Rc::new(move |shown, origin, decide| {
        if is_this_mac(&origin) {
            // A page of this Mac is none of an agent's on another machine.
            return decide(!job.is_remote());
        }
        let client = Arc::clone(&job.client);
        let then = crate::server_agents::on_main(decide);
        let call = Site {
            agent: job.who.agent.clone(),
            origin,
            errand: job.errand.clone(),
            asks: shown == Shown::Page,
        };
        crate::server_agents::off_main(move || {
            let answer = client.addon(capability::TOOLS, &call, ANSWERING + BEYOND);
            let answer = answer.inspect_err(|why| ide_core::diag::report("asking whether a site is allowed", why));
            let allowed = answer.ok().flatten().and_then(|answer| answer.read::<bool>().ok());
            then(allowed.unwrap_or_default());
        });
    })
}
