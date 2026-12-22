//! The `remote-offline` scenario's look at the server on the host (E119, E296, R30): the sheets that offer, report and
//! remove it and the workspace's "Server" entry, on a machine no name resolves to, so nothing reaches a host.

use std::rc::Rc;
use std::time::Duration;

use ide_ui_remote::Remote;
use ide_ui_remote::probe::{self as remote_probe, ServerStep};
use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSModalResponse, NSTextField};
use splat_i18n::tf;

use super::check;
use super::helpers::{stays, wait_until};
use crate::window::WindowController;

/// How long a step that should show no sheet watches for one, since sheets come a turn later.
const SETTLE: Duration = Duration::from_millis(400);

/// What a step expects once it acted.
enum Expect {
    /// A sheet, which the step then answers with this button.
    Sheet(NSModalResponse),
    NoSheet,
    /// That this holds of the workspace, once no sheet is in front.
    Holds(fn(&Remote) -> bool),
}

type Act = Box<dyn Fn(&WindowController, &Rc<Remote>)>;

struct Step {
    name: &'static str,
    act: Act,
    expect: Expect,
}

fn step(name: &'static str, act: impl Fn(&WindowController, &Rc<Remote>) + 'static, expect: Expect) -> Step {
    Step {
        name,
        act: Box::new(act),
        expect,
    }
}

fn found(remote: &Rc<Remote>, arch: Option<&'static str>, server: Option<(&'static str, bool)>) {
    remote_probe::server_step(remote, ServerStep::Found { arch, server });
}

fn installed(remote: &Rc<Remote>, ending: &'static str, asked: bool) {
    remote_probe::server_step(remote, ServerStep::Installed { ending, asked });
}

fn press_server(controller: &WindowController) {
    let title = tf("{} Server …", &[&ide_core::identity().name]);
    let pressed = controller
        .workspace()
        .panel()
        .is_some_and(|panel| ide_ui_workspaces::probe::press_context_item(&panel, 1, &title));
    check("a remote row's menu has the server", pressed, title);
}

fn steps() -> Vec<Step> {
    use Expect::{Holds, NoSheet, Sheet};
    vec![
        step(
            "a build that carries no Linux server offers none",
            |_, r| {
                remote_probe::server_step(r, ServerStep::Undecline);
                found(r, Some("x86_64"), None);
            },
            NoSheet,
        ),
        step(
            "a sheet offers to install the server",
            |_, r| remote_probe::server_step(r, ServerStep::Offer),
            Sheet(NSAlertSecondButtonReturn),
        ),
        step(
            "declining is remembered for the host",
            |_, _| {},
            Holds(remote_probe::server_declined),
        ),
        step(
            "a sheet says the server ends at logout",
            |_, r| {
                remote_probe::server_step(r, ServerStep::Undecline);
                installed(r, "linger", true);
            },
            Sheet(NSAlertFirstButtonReturn),
        ),
        step(
            "an installed server is known to be there",
            |_, _| {},
            Holds(Remote::has_server),
        ),
        step(
            "a sheet says the folder runs no programs",
            |_, r| installed(r, "noexec", true),
            Sheet(NSAlertFirstButtonReturn),
        ),
        step(
            "a sheet says the upload failed",
            |_, r| installed(r, "failed", true),
            Sheet(NSAlertFirstButtonReturn),
        ),
        step(
            "a failed update asks nothing",
            |_, r| installed(r, "failed", false),
            NoSheet,
        ),
        step(
            "removing the app's server asks first",
            |c, _| press_server(c),
            Sheet(NSAlertSecondButtonReturn),
        ),
        step("cancelling keeps the server", |_, _| {}, Holds(Remote::has_server)),
        step(
            "another's server is not removed, and a sheet says why",
            |c, r| {
                found(r, Some("aarch64"), Some(("0.0.0", false)));
                press_server(c);
            },
            Sheet(NSAlertFirstButtonReturn),
        ),
        step(
            "without a program for the host the entry offers nothing",
            |c, r| {
                found(r, Some("aarch64"), None);
                press_server(c);
            },
            NoSheet,
        ),
        step(
            "a removal the host never hears of says so",
            |_, r| {
                remote_probe::server_step(r, ServerStep::Update);
                found(r, None, Some(("0.0.0", true)));
                remote_probe::server_step(r, ServerStep::Remove);
            },
            Sheet(NSAlertFirstButtonReturn),
        ),
    ]
}

pub(super) fn run(controller: &WindowController, remote: &Rc<Remote>, then: impl FnOnce() + 'static) {
    let mut steps = steps();
    steps.reverse();
    next(controller.retain(), Rc::clone(remote), steps, Box::new(then));
}

/// Runs the last of `steps` once no sheet is in front, then the rest, then `then`.
fn next(controller: Retained<WindowController>, remote: Rc<Remote>, mut steps: Vec<Step>, then: Box<dyn FnOnce()>) {
    let Some(step) = steps.pop() else {
        return then();
    };
    let window = controller.clone();
    wait_until(
        move || {
            close_foreign(&window);
            !has_sheet(&window)
        },
        move |_| {
            (step.act)(&controller, &remote);
            match step.expect {
                Expect::Sheet(response) => {
                    let window = controller.clone();
                    wait_until(
                        move || ours(&window),
                        move |ok| {
                            check(step.name, ok, "no sheet");
                            answer(&controller, response);
                            next(controller, remote, steps, then);
                        },
                    );
                }
                Expect::NoSheet => {
                    let window = controller.clone();
                    stays(
                        SETTLE,
                        move || !ours(&window),
                        move |held| {
                            check(step.name, held, "a sheet");
                            answer(&controller, NSAlertFirstButtonReturn);
                            next(controller, remote, steps, then);
                        },
                    );
                }
                Expect::Holds(holds) => {
                    check(step.name, holds(&remote), "does not hold");
                    next(controller, remote, steps, then);
                }
            }
        },
    );
}

/// Whether the sheet in front is one about the server, not the failed connection's, which comes again with each
/// attempt to connect.
fn ours(controller: &WindowController) -> bool {
    let Some(sheet) = controller.window().and_then(|w| w.attachedSheet()) else {
        return false;
    };
    let server = format!("{} Server", ide_core::identity().name);
    super::settings_pages::all_in::<NSTextField>(&sheet)
        .iter()
        .any(|field| field.stringValue().to_string().contains(&server))
}

/// Closes a sheet in front that is not about the server.
fn close_foreign(controller: &WindowController) {
    if has_sheet(controller) && !ours(controller) {
        answer(controller, NSAlertSecondButtonReturn);
    }
}

fn has_sheet(controller: &WindowController) -> bool {
    controller.window().is_some_and(|w| w.attachedSheet().is_some())
}

/// Ends the sheet in front of the window as a click on its button `response` does.
fn answer(controller: &WindowController, response: NSModalResponse) {
    if let Some(window) = controller.window()
        && let Some(sheet) = window.attachedSheet()
    {
        window.endSheet_returnCode(&sheet, response);
    }
}
