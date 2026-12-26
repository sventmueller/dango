//! The `terminal-command` scenario (E564): a call of the terminal command that waits hears of its files' tabs once the
//! last closed, one that compares shows both files and ends with its window, a missing file ends its call as failed,
//! and a request outside the app's own folder is only a file.

use std::path::{Path, PathBuf};

use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::{NSArray, NSURL};

use super::{check, finish, give_up, helpers};
use crate::selftest::helpers::editors;
use crate::util::ns;
use crate::window::WindowController;

const NAME: &str = "terminal-command";
const PROJECT: &str = "terminal-command";
const OLD: &str = "pub fn greet() {\n    println!(\"Hello\");\n}\n";
const NEW: &str = "pub fn greet(name: &str) {\n    println!(\"Hello, {name}\");\n}\n";

pub(crate) fn run() {
    helpers::open_project(NAME, PROJECT, &[("old.rs", OLD), ("new.rs", NEW)], |_| waits());
}

/// Hands the app a call `name` in `folder` as `open` does; the file its answer comes in.
fn call(folder: &Path, name: &str, mode: [&str; 2], files: &[PathBuf]) -> PathBuf {
    let call = folder.join(name);
    let mut fields = vec!["1".to_string(), mode[0].to_string(), mode[1].to_string()];
    fields.push(helpers::root(PROJECT).display().to_string());
    fields.extend(files.iter().map(|file| file.display().to_string()));
    let text: String = fields.iter().map(|field| format!("{field}\0")).collect();
    let request = call.join("request");
    let written = std::fs::create_dir_all(&call).and_then(|()| std::fs::write(&request, text));
    if let Err(error) = written {
        check("a call of the command is written", false, error.to_string());
    }
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        let urls = NSArray::from_retained_slice(&[NSURL::fileURLWithPath(&ns(&request.to_string_lossy()))]);
        if let Some(delegate) = app.delegate() {
            // SAFETY: `application:openURLs:` takes the application and an array of file URLs, as macOS sends it.
            let _: () = unsafe { msg_send![&*delegate, application: &*app, openURLs: &*urls] };
        }
    }
    call.join("answer")
}

/// What follows the process id in the app's answer; none before it took the call.
fn answer(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let rest = text.strip_prefix(&std::process::id().to_string())?;
    Some(rest.trim().to_string())
}

fn files() -> [PathBuf; 2] {
    ["old.rs", "new.rs"].map(|name| helpers::root(PROJECT).join(name))
}

fn close(controller: &WindowController, file: &Path) {
    if let Some(tab) = controller.tabs().with_key(&file.to_string_lossy()) {
        controller.tabs().close(tab);
    }
}

fn waits() {
    let reply = call(&crate::command_line::calls_folder(), "waits", ["wait", ""], &files());
    let open = || {
        helpers::window_of(&helpers::root(PROJECT)).is_some_and(|c| {
            files()
                .iter()
                .all(|file| c.tabs().with_key(&file.to_string_lossy()).is_some())
        })
    };
    helpers::wait_until(open, move |open| {
        let Some(controller) = helpers::window_of(&helpers::root(PROJECT)) else {
            return give_up(NAME, "the project's window is open");
        };
        let taken = answer(&reply);
        close(&controller, &files()[0]);
        check(
            "a call that waits opens its files in their project's window and goes on waiting after the first closed",
            open && taken.as_deref() == Some("") && answer(&reply).as_deref() == Some(""),
            format!("open {open}, {taken:?} → {:?}", answer(&reply)),
        );
        close(&controller, &files()[1]);
        let seen = reply.clone();
        helpers::wait_until(
            move || answer(&seen).as_deref() == Some("0"),
            move |ended| {
                check("it ends once the last closed", ended, format!("{:?}", answer(&reply)));
                missing();
            },
        );
    });
}

fn missing() {
    let gone = helpers::root(PROJECT).join("gone.rs");
    let answered = helpers::answer_alert_saying(
        splat_i18n::tf("„{}“ lässt sich nicht öffnen.", &["gone.rs"]),
        NSAlertFirstButtonReturn,
    );
    let reply = call(&crate::command_line::calls_folder(), "gone", ["wait", ""], &[gone]);
    helpers::wait_until(
        move || answered.get() && answer(&reply).is_some_and(|text| text.starts_with("1 ")),
        |failed| {
            check("a file that does not open ends the call as failed", failed, "");
            helpers::wait_until(helpers::no_alert, |_| foreign());
        },
    );
}

fn foreign() {
    let folder = helpers::root(PROJECT).join("commands");
    let reply = call(&folder, "foreign", ["wait", ""], &files());
    let request = reply.with_file_name("request");
    helpers::wait_until(
        move || {
            helpers::window_of(&helpers::root(PROJECT))
                .is_some_and(|c| c.tabs().with_key(&request.to_string_lossy()).is_some())
        },
        move |open| {
            check(
                "a request outside the app's own folder opens as the file it is and gets no answer",
                open && !reply.exists(),
                format!("open {open}, {:?}", answer(&reply)),
            );
            compares();
        },
    );
}

fn compares() {
    let reply = call(&crate::command_line::calls_folder(), "diff", ["wait", "diff"], &files());
    let shows = || {
        helpers::window_of(&helpers::root(PROJECT)).is_some_and(|c| {
            crate::probe::tab_titles(&c)
                .iter()
                .any(|title| title == "old.rs ↔ new.rs")
        })
    };
    helpers::wait_until(shows, move |shows| {
        let Some(controller) = helpers::window_of(&helpers::root(PROJECT)) else {
            return give_up(NAME, "the project's window is open");
        };
        let text = ide_ui_editor::probe::compared_files(&editors(), &files()[0], &files()[1]).unwrap_or_default();
        check(
            "a call that compares shows where the two files differ and waits",
            shows
                && text.contains("−     println!(\"Hello\");")
                && text.contains("+     println!(\"Hello, {name}\");")
                && answer(&reply).as_deref() == Some(""),
            format!("{:?}, {text}", answer(&reply)),
        );
        let Some(window) = controller.window() else {
            return give_up(NAME, "the project's window is open");
        };
        let shown = window.clone();
        helpers::wait_drawn(&shown, move || {
            super::snapshot(&window, "terminal-command-diff");
            window.performClose(None);
            let seen = reply.clone();
            helpers::wait_until(
                move || answer(&seen).as_deref() == Some("0"),
                move |ended| {
                    check(
                        "closing the window ends the call that waits for one of its tabs",
                        ended,
                        format!("{:?}", answer(&reply)),
                    );
                    finish(NAME);
                },
            );
        });
    });
}
