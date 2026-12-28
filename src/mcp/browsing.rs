//! The browser of an agent (E583): its own tabs, whose pages the user allows site by site.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use ide_core::explain::Explained;
use ide_mcp::link::{Outcome, Part};
use ide_mcp::policy::is_this_mac;
use ide_mcp::reading::foreign;
use ide_mcp::wire::ANSWERING;
use ide_mcp::wire::Call::Site;
use ide_ui_browser::agent::{
    self, Action, Allow, Caller, Click, Dialog, Direction, Emulation, Fault, Mock, Mocking, Mouse, Page, Part as Shown,
    Query, Shot, Sought, Step, Storage,
};
use ide_wire::capability;
use objc2::MainThreadMarker;
use serde_json::Value;

use super::errands::{Call, Job};
use super::uploading;
use crate::remote::tools::loopback;
use crate::util::main_soon;
use crate::window::AppContext;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// How much longer than the user a server may take to answer.
pub(super) const BEYOND: Duration = Duration::from_secs(30);
/// The most seconds a call waits for a text.
const LONGEST: u64 = 120;
/// What an agent on another machine has to know of a file its browser keeps.
const STAYS: &str =
    "\nThis file lies on the user's Mac, not on the machine you work on, so your own tools cannot read it.";

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let caller = Caller {
        who: job.who.clone(),
        errand: job.errand.clone(),
        allow: allow(job),
        ports: ports(job),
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

fn start(cx: &Rc<AppContext>, call: Call, job: &Job, caller: &Caller) {
    let agents = cx.browser().agents();
    let is_remote = job.is_remote();
    if let Some(action) = action(&call) {
        return match action {
            Ok(action) => agent::act(agents, caller, action, move |page| paged(call, page, is_remote)),
            Err(why) => call.fail(why),
        };
    }
    if let Some(query) = query(&call) {
        return agent::ask(agents, caller, query, move |text| told(call, text, is_remote));
    }
    match call.tool.name {
        "browser_open" => open(cx, call, job, caller),
        "browser_tabs" => tabs(cx, call, job, caller),
        "browser_dialog" => {
            let dialog = Dialog {
                accept: call.text("action") == "ok",
                text: call.arguments["text"].as_str().map(str::to_owned),
            };
            match agent::answer_dialogs(agents, &caller.who, dialog) {
                Ok(()) => call.done("Set for this tab."),
                Err(fault) => failed(call, &fault),
            }
        }
        "browser_upload" => uploading::run(cx, call, job, caller),
        "browser_screenshot" => screenshot(cx, call, job, caller),
        _ => call.fail("The app does not know this tool."),
    }
}

/// What a tool does whose answer is the page; `None` for the others.
fn action(call: &Call) -> Option<Result<Action, &'static str>> {
    let text = |name: &str| call.text(name).to_owned();
    let element = text("element");
    Some(Ok(match call.tool.name {
        "browser_navigate" => Action::Go(match call.text("action") {
            "back" => Step::Back,
            "forward" => Step::Forward,
            _ => Step::Reload,
        }),
        "browser_click" => {
            let click = Click {
                button: text("button"),
                double: call.flag("double").unwrap_or_default(),
                modifiers: call.texts("modifiers"),
            };
            Action::Click(element, click)
        }
        "browser_hover" => Action::Hover(element),
        "browser_drag" => Action::Drag(element, text("onto")),
        "browser_type" => Action::Type {
            element,
            text: text("text"),
            submit: call.flag("submit").unwrap_or_default(),
        },
        "browser_fill_form" => {
            let fields = call.arguments["fields"].as_array().into_iter().flatten();
            let part = |field: &Value, name: &str| field[name].as_str().unwrap_or_default().to_owned();
            Action::Form(
                fields
                    .map(|field| (part(field, "element"), part(field, "text")))
                    .collect(),
            )
        }
        "browser_press_key" => Action::Key(text("key"), element),
        "browser_mouse" => {
            let far = |name: &str| call.arguments[name].as_i64().unwrap_or_default();
            Action::Mouse(Mouse {
                action: text("action"),
                x: call.number("x").unwrap_or_default(),
                y: call.number("y").unwrap_or_default(),
                wheel: (far("right"), far("down")),
            })
        }
        "browser_wait" => {
            let (shows, gone) = (text("text"), text("gone"));
            let seconds = call.number("seconds");
            if shows.is_empty() && gone.is_empty() && seconds.is_none() {
                return Some(Err("Name a `text`, a `gone` or `seconds` to wait for."));
            }
            let seconds = seconds.unwrap_or(30).clamp(1, LONGEST);
            Action::Wait(Sought {
                text: shows,
                gone,
                seconds: u32::try_from(seconds).unwrap_or(30),
            })
        }
        _ => return None,
    }))
}

/// What a tool asks whose answer is a text; `None` for the others.
fn query(call: &Call) -> Option<Query> {
    let text = |name: &str| call.text(name).to_owned();
    let element = text("element");
    Some(match call.tool.name {
        "browser_read" => Query::Read {
            element,
            find: text("find"),
        },
        "browser_scroll" => Query::Scroll(match call.text("direction") {
            "up" => Direction::Up,
            _ => Direction::Down,
        }),
        "browser_console" => Query::Console,
        "browser_evaluate" => Query::Evaluate {
            script: text("script"),
            element,
        },
        "browser_network" => Query::Traffic {
            filter: text("filter"),
            request: text("request"),
        },
        "browser_mock" => Query::Mocks(match call.text("action") {
            "add" => Mocking::Add(mock(call)),
            "clear" => Mocking::Clear,
            _ => Mocking::List,
        }),
        "browser_emulate" => {
            let chosen = |name: &str, on: &str| call.arguments[name].as_str().map(|value| value == on);
            Query::Emulate(Emulation {
                reset: call.flag("reset").unwrap_or_default(),
                width: call.number("width"),
                height: call.number("height"),
                dark: chosen("scheme", "dark"),
                print: chosen("media", "print"),
                mobile: call.flag("mobile"),
                user_agent: call.arguments["user_agent"].as_str().map(str::to_owned),
            })
        }
        "browser_storage" => Query::Store(Storage {
            kind: text("kind"),
            action: text("action"),
            name: text("name"),
            value: text("value"),
        }),
        "browser_highlight" => Query::Highlight(element, text("text")),
        "browser_pdf" => Query::Pdf,
        _ => return None,
    })
}

fn mock(call: &Call) -> Mock {
    let kind = Some(call.text("content_type")).filter(|kind| !kind.is_empty());
    let status = call.number("status").unwrap_or(200);
    Mock {
        url: call.text("url").to_owned(),
        method: call.text("method").to_owned(),
        // One no server answers with is refused where the mock is taken.
        status: u16::try_from(status).unwrap_or_default(),
        content_type: kind.unwrap_or("application/json").to_owned(),
        body: call.text("body").to_owned(),
        block: call.flag("block").unwrap_or_default(),
    }
}

fn open(cx: &Rc<AppContext>, call: Call, job: &Job, caller: &Caller) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let is_remote = job.is_remote();
    let url = Some(call.text("url")).filter(|url| !url.is_empty());
    let url = url.unwrap_or("about:blank").to_owned();
    let in_new = call.tool.name == "browser_tabs";
    if is_remote && is_this_mac(&origin(&url)) {
        return bridge(cx, call, job, (caller, url, in_new));
    }
    agent::open(cx.browser().agents(), mtm, caller, (&url, in_new), move |page| {
        paged(call, page, is_remote);
    });
}

/// The ports of this Mac that lead to the machine `job`'s agent works on.
fn ports(job: &Job) -> Vec<u16> {
    match job.is_remote() {
        true => ports_to(&job.project),
        false => Vec::new(),
    }
}

/// The ports of this Mac that lead to the machine whose project `project` is.
fn ports_to(project: &Path) -> Vec<u16> {
    let remote = ide_ui_remote::remote_of(project);
    let forwards = remote.map(|remote| remote.forwards()).unwrap_or_default();
    let mut ports: Vec<u16> = forwards.into_iter().map(|(_, here)| here).collect();
    ports.sort_unstable();
    ports
}

/// Opens `url`, a server on the machine the agent works on, through a port of this Mac that leads there.
fn bridge(cx: &Rc<AppContext>, call: Call, job: &Job, (caller, url, in_new): (&Caller, String, bool)) {
    let (back, project, mut caller) = (cx.back(), job.project.clone(), caller.clone());
    reach(&job.project, &url, move |reached| {
        let url = match reached {
            Ok(_) if call.cancel.is_cancelled() => return call.fail("Cancelled."),
            Ok(url) => url,
            Err(why) => return call.fail(why.0),
        };
        back.with(|cx| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            caller.ports = ports_to(&project);
            agent::open(cx.browser().agents(), mtm, &caller, (&url, in_new), move |page| {
                paged(call, page, true);
            });
        });
    });
}

/// Has a port of this Mac lead to the server `url` names on the machine whose project `project` is; `then` gets, on the
/// main thread, the address that reaches it here.
fn reach(project: &Path, url: &str, then: impl FnOnce(Result<String, Explained>) + 'static) {
    let refused = |why: &str| Err(Explained(why.to_owned()));
    let Some((scheme, port, rest)) = loopback(url) else {
        return then(refused(
            "Name a server of your machine with its port, such as http://localhost:5173.",
        ));
    };
    let Some(remote) = ide_ui_remote::remote_of(project) else {
        return then(refused(
            "The connection to your machine is not open in the app, so its servers cannot be reached.",
        ));
    };
    let then = crate::server_agents::on_main(move |forwarded: Result<u16, Explained>| {
        then(match forwarded {
            Ok(here) => Ok(format!("{scheme}://127.0.0.1:{here}{rest}")),
            Err(why) => Err(Explained(format!(
                "Port {port} of your machine cannot be reached: {why}"
            ))),
        });
    });
    remote.forward(port, then);
}

fn tabs(cx: &Rc<AppContext>, call: Call, job: &Job, caller: &Caller) {
    let (agents, who) = (cx.browser().agents(), &caller.who);
    match (call.text("action"), call.number("tab")) {
        ("new", _) => open(cx, call, job, caller),
        ("select", None) => call.fail("`tab` is missing"),
        ("select", Some(number)) => paged(call, agent::select(agents, who, number), job.is_remote()),
        ("close", number) => match agent::close(agents, who, number) {
            Ok(()) => call.done("Closed."),
            Err(fault) => failed(call, &fault),
        },
        _ => {
            let listed = agent::tabs(agents, who);
            call.done(foreign("the browser", &listed));
        }
    }
}

fn screenshot(cx: &AppContext, call: Call, job: &Job, caller: &Caller) {
    let element = call.text("element").to_owned();
    let shot = match call.flag("full_page") {
        Some(true) if !element.is_empty() => return call.fail("Take either the `full_page` or one `element`."),
        Some(true) => Shot::Whole,
        _ if element.is_empty() => Shot::Visible,
        _ => Shot::Element(element),
    };
    let keeps = call.flag("save").unwrap_or_default();
    let is_remote = job.is_remote();
    agent::screenshot(
        cx.browser().agents(),
        caller,
        (shot, keeps),
        move |picture| match picture {
            Ok(picture) => {
                let kept = (picture.file.as_ref()).map(|file| Part::Text(kept(&file.display().to_string(), is_remote)));
                let shown = Part::Picture {
                    media_type: picture.media_type.to_owned(),
                    base64: base64::engine::general_purpose::STANDARD.encode(&picture.bytes),
                };
                call.reply.done(Outcome {
                    parts: std::iter::once(shown).chain(kept).collect(),
                    failed: false,
                });
            }
            Err(fault) => failed(call, &fault),
        },
    );
}

fn kept(path: &str, is_remote: bool) -> String {
    format!("Kept as {path}{}", if is_remote { STAYS } else { "" })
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
pub(super) fn failed(call: Call, fault: &Fault) {
    let why = fault.to_string();
    call.fail(if fault.quotes_page() {
        foreign("the page", &why)
    } else {
        why
    });
}

/// Answers with the text of a [`Query`], as the page's words where it can hold some.
fn told(call: Call, text: Result<String, Fault>, is_remote: bool) {
    let text = match text {
        Ok(text) => text,
        Err(fault) => return failed(call, &fault),
    };
    match call.tool.name {
        "browser_highlight" if call.text("element").is_empty() => call.done("The mark is gone."),
        "browser_highlight" => call.done("The user sees the mark."),
        "browser_pdf" if is_remote => call.done(text + STAYS),
        "browser_scroll" | "browser_mock" | "browser_emulate" | "browser_pdf" => call.done(text),
        _ => call.done(foreign("the page", &text)),
    }
}

pub(super) fn paged(call: Call, page: Result<Page, Fault>, is_remote: bool) {
    let page = match page {
        Ok(page) => page,
        Err(fault) => return failed(call, &fault),
    };
    let has_file = page.notes.iter().any(|note| note.contains("download: "));
    let head = [format!("Title: {}", page.title), format!("URL: {}", page.url)];
    let lines: Vec<String> = head.into_iter().chain(page.notes).collect();
    let stays = if has_file && is_remote { STAYS } else { "" };
    call.done(foreign("the page", &lines.join("\n")) + stays);
}

/// Has the server say of each site beyond this Mac whether the agent may open it: each time, as the user can take that
/// back. It asks the user about a page where that is open, never about a frame.
fn allow(job: &Job) -> Allow {
    let job = job.clone();
    Rc::new(move |shown, origin, decide| {
        if is_this_mac(&origin) {
            // Of this Mac an agent on another machine sees only the ports that lead there.
            let leads_there = |port: u16| origin.ends_with(&format!("://127.0.0.1:{port}"));
            return decide(!job.is_remote() || ports(&job).into_iter().any(leads_there));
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
