//! git's questions and the web links of the `git` scenario: a fetch from a server on the loopback interface that wants
//! a password asks in a sheet (E362), whose cancel ends the fetch quietly; then, with origin pointing at a GitHub
//! address, "Link zum Commit kopieren" puts the link to a pushed commit on the pasteboard and "Link zur Zeile
//! kopieren" on the unpushed HEAD says in a sheet why it copies none (E364).

use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSButton, NSPasteboard, NSTextField};
use splat_i18n::{t, tf};

use super::{
    README, SCENARIO, answer_sheet, fixture_git, sheet_pictures, sheet_ready, sheet_views, wait_for, window_of,
};
use crate::editor;
use crate::selftest::helpers::editor_in;
use crate::selftest::{check, give_up, give_up_saying, helpers};
use ide_ui_git::probe::{self as panel, Control};

/// The address the hanging fetch left origin at.
const HANGING: &str = "url = ssh://example.invalid/repo.git";
const PUBLIC: &str = "https://github.com/selftest/repo";

/// A server that wants a password for everything, as a private repository over http does; it serves until the app
/// quits.
fn refusing_server() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = std::io::BufReader::new(&stream);
            let mut line = String::new();
            while std::io::BufRead::read_line(&mut reader, &mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let reply = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"selftest\"\r\n\
                         Content-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = std::io::Write::write_all(&mut &stream, reply.as_bytes());
        }
    });
    Ok(port)
}

/// Points origin's address, `from` in the repository's config, at `to`.
fn point_origin(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let config = root.join(".git/config");
    let text = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
    if !text.contains(from) {
        return Err(format!("origin is not at {from}"));
    }
    std::fs::write(&config, text.replace(from, &format!("url = {to}"))).map_err(|e| e.to_string())
}

fn private_url(port: u16) -> String {
    format!("http://ada@127.0.0.1:{port}/private.git")
}

pub(super) fn start(root: PathBuf) {
    let pointed = refusing_server().and_then(|port| point_origin(&root, HANGING, &private_url(port)).map(|()| port));
    let port = match pointed {
        Ok(port) => port,
        Err(error) => return give_up_saying(SCENARIO, "origin points at a server that wants a password", error),
    };
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    panel::click(&controller, Control::Fetch);
    wait_for(root, sheet_ready, move |root, ok| asked(root, ok, port));
}

/// The texts of the labels and the titles of the checkboxes in the sheet on the window of `root`.
fn sheet_labels(root: &Path) -> (Vec<String>, Vec<String>) {
    let views = sheet_views(root);
    let labels = (views.iter())
        .filter_map(|view| {
            view.downcast_ref::<NSTextField>()
                .map(|field| field.stringValue().to_string())
        })
        .collect();
    let boxes = (views.iter())
        .filter_map(|view| view.downcast_ref::<NSButton>().map(|button| button.title().to_string()))
        .filter(|title| title == t("Im Schlüsselbund sichern"))
        .collect();
    (labels, boxes)
}

fn asked(root: PathBuf, ok: bool, port: u16) {
    let (labels, boxes) = sheet_labels(&root);
    let title = t("Passwort für {}").replace("{}", "");
    let prompt = format!("Password for '{}'", private_url(port).trim_end_matches("/private.git"));
    check(
        "a fetch from a server that wants a password asks for it in a sheet that names the server",
        ok && labels.iter().any(|l| l.starts_with(&title) && l.contains("127.0.0.1"))
            && labels.iter().any(|l| l.contains(&prompt)),
        labels.join(" | "),
    );
    check(
        "a password over plain http is not offered for the keychain",
        boxes.is_empty(),
        boxes.join(" | "),
    );
    if !ok {
        return give_up(SCENARIO, "the password sheet shows");
    }
    sheet_pictures(root, "git-askpass", cancel);
}

fn cancel(root: PathBuf) {
    if !answer_sheet(&root, NSAlertSecondButtonReturn, None) {
        return give_up(SCENARIO, "the password sheet is there to answer");
    }
    wait_for(
        root,
        |c| panel::seen(c).is_some_and(|s| !s.busy) && !crate::probe::has_sheet(c),
        cancelled,
    );
}

fn cancelled(root: PathBuf, ok: bool) {
    let problem = window_of(&root).and_then(|c| panel::seen(&c)).and_then(|s| s.problem);
    check(
        "cancelling the password sheet ends the fetch quietly",
        ok && problem.is_none(),
        format!("{problem:?}"),
    );
    let address = std::fs::read_to_string(root.join(".git/config")).ok().and_then(|text| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix("url = ").map(str::to_string))
    });
    let Some(address) = address else {
        return give_up(SCENARIO, "origin has an address");
    };
    if let Err(error) = point_origin(&root, &format!("url = {address}"), &format!("{PUBLIC}.git")) {
        return give_up_saying(SCENARIO, "origin points at a GitHub address", error);
    }
    on_worker(root, |root| upstream_commit(&root), commit_link);
}

/// Runs `job` on a thread of its own, then `then` with its answer on the main thread.
fn on_worker<T: Send + 'static>(
    root: PathBuf,
    job: impl FnOnce(PathBuf) -> T + Send + 'static,
    then: impl FnOnce(PathBuf, T) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let then = dispatch2::MainThreadBound::new(then, mtm);
    std::thread::spawn(move || {
        let answer = job(root.clone());
        crate::util::main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                then.into_inner(mtm)(root, answer);
            }
        });
    });
}

/// The commit the branch's upstream is at, which origin holds.
fn upstream_commit(root: &Path) -> Result<ide_git::CommitId, String> {
    let repo = fixture_git()?
        .discover(root, ide_git::Policy::Trusted)
        .map_err(|e| e.to_string())?;
    repo.resolve("@{upstream}")
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "the branch has no upstream".to_string())
}

fn pasted() -> Option<String> {
    // SAFETY: The string type is AppKit's constant.
    unsafe { NSPasteboard::generalPasteboard().stringForType(objc2_app_kit::NSPasteboardTypeString) }
        .map(|s| s.to_string())
}

fn commit_link(root: PathBuf, commit: Result<ide_git::CommitId, String>) {
    let commit = match commit {
        Ok(commit) => commit,
        Err(error) => return give_up_saying(SCENARIO, "the upstream's commit is known", error),
    };
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    panel::commit_action(&controller, &commit, sel!(ideGitCopyLink:));
    let expected = format!("{PUBLIC}/commit/{}", commit.as_str());
    let wanted = expected.clone();
    helpers::wait_until(
        move || pasted().as_deref() == Some(wanted.as_str()),
        move |ok| {
            check(
                "\"Link zum Commit kopieren\" puts the link to a pushed commit on the pasteboard",
                ok,
                format!("{:?}, wanted {expected}", pasted()),
            );
            line_link(root);
        },
    );
}

/// The README's first line, in HEAD, which is not pushed after the abandoned rebase: a sheet says why no link comes.
fn line_link(root: PathBuf) {
    let file = root.join(README);
    helpers::wait_for_editor(&root.clone(), &file.clone(), move |view| {
        let Some(view) = view else {
            return give_up(SCENARIO, "the README opens in an editor");
        };
        helpers::wait_until(
            move || ide_ui_editor::probe::changes_seen(&view).head,
            move |ok| {
                check("the README's editor knows the last commit", ok, "");
                let view = window_of(&root).and_then(|c| editor_in(&c, &file));
                let Some(view) = view else {
                    return give_up(SCENARIO, "the README's editor is open");
                };
                send_copy_line_link(&view);
                wait_for(root, sheet_ready, no_line_link);
            },
        );
    });
}

fn send_copy_line_link(view: &Retained<editor::EditorTextView>) {
    use objc2::MainThreadOnly;
    view.setSelectedRange(objc2_foundation::NSRange::new(0, 0));
    let app = objc2_app_kit::NSApplication::sharedApplication(view.mtm());
    // SAFETY: An action the editor answers, sent to it with no sender, as a menu item without a target sends it.
    unsafe { app.sendAction_to_from(sel!(ideCopyLineLink:), Some(&**view), None) };
}

fn no_line_link(root: PathBuf, ok: bool) {
    let (labels, _) = sheet_labels(&root);
    check(
        "\"Link zur Zeile kopieren\" on an unpushed commit says in a sheet why it copies no link",
        ok && labels.iter().any(|l| l == t("Kein Link kopiert"))
            && labels.iter().any(|l| {
                *l == tf(
                    "Der Commit ist noch nicht auf {} veröffentlicht. Nach einem Push lässt sich der Link kopieren.",
                    &["origin"],
                )
            }),
        labels.join(" | "),
    );
    if !answer_sheet(&root, NSAlertFirstButtonReturn, None) {
        return give_up(SCENARIO, "the sheet is there to answer");
    }
    // The later pictures show the window without the README's editor, as before this step.
    if let Some(controller) = window_of(&root)
        && let Some(tab) = helpers::tab(&controller, README)
    {
        controller.tabs().close(tab);
    }
    let remote = root.with_file_name("git-remote");
    if let Err(error) = point_origin(&root, &format!("url = {PUBLIC}.git"), &remote.display().to_string()) {
        return give_up_saying(SCENARIO, "origin points at its remote again", error);
    }
    wait_for(
        root,
        |c| !crate::probe::has_sheet(c),
        |root, _| super::sheets::start(root),
    );
}
