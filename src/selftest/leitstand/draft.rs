//! The `leitstand-draft` scenario (E219, E220), run twice in one home with the scripted session. The first launch
//! opens a draft, drops a Markdown file from outside the project and pastes a picture into its description; a text
//! file that holds a secret keeps it from starting until the file is gone; then the app quits with the draft unstarted.
//! The second launch finds the draft again with its files, in the panel and in its tab, starts it, and the builder's
//! prompt names the copy of the Markdown file in the order's folder instead of pasting it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_factory::options::OptionProblem;
use ide_factory::routing::{Agent, AgentStatus};
use ide_session::{End, Script, ScriptTurn, Step};
use ide_ui_factory::model::words;
use ide_ui_factory::probe::{DraftControl, DraftSeen, DraftTyped};

use super::super::helpers::{self, wait_within, window_of};
use super::super::{check, finish, give_up, give_up_saying, snapshot};
use crate::window::WindowController;

const SCENARIO: &str = "leitstand-draft";
const PROJECT: &str = "leitstand-draft-project";
const TITLE: &str = "Notizen aus der Vorlage";
const BRIEF: &str = "brief.md";
/// A check command, confirmed as the dialog does, so the draft needs no setup (E227).
const WORKFLOW: &str = "[[gates.command]]\nname = \"check\"\nrun = \"true\"\n";
const SECRET: &str = "keys.txt";
/// The titles of the scripted builder's first tool calls, which the order's "Jetzt" lists (E223).
const LOOKED: &str = "Read the brief";
const SEARCHED: &str = "Search the notes";
const STATIONS: Duration = Duration::from_secs(120);
const SHORT: Duration = Duration::from_secs(20);

pub(crate) fn run() {
    let cx = crate::context::app();
    ide_leitstand::probe::use_agents(
        cx.leitstand(),
        Some(BTreeMap::from([(Agent::Claude, AgentStatus::ready(&Agent::Claude))])),
    );
    ide_leitstand::probe::use_script(cx.leitstand(), Some(script()));
    if std::env::var("IDE_SELFTEST_LAUNCH").as_deref() == Ok("quit") {
        first_launch();
    } else {
        second_launch();
    }
}

fn script() -> Script {
    Script::new(vec![ScriptTurn::new(
        vec![
            Step::Tool {
                name: LOOKED.into(),
                input: serde_json::Value::Null,
            },
            Step::Tool {
                name: SEARCHED.into(),
                input: serde_json::Value::Null,
            },
            Step::Write {
                path: "notes.txt".into(),
                contents: "notes\n".into(),
            },
            Step::Pause(Duration::from_secs(4)),
            Step::Say("Done.".into()),
        ],
        End::Succeed,
    )])
}

/// The folder outside the project the dropped files come from.
fn outside() -> PathBuf {
    helpers::root(PROJECT).with_file_name("leitstand-draft-outside")
}

fn first_launch() {
    let away = outside();
    let made = std::fs::create_dir_all(&away)
        .and_then(|()| std::fs::write(away.join(BRIEF), "# Brief\n\nWrite the notes.\n"))
        .and_then(|()| std::fs::write(away.join(SECRET), "token = ghp_R2d2C3poL1keS3cretT0kenF0rTest1ng99\n"));
    if let Err(error) = made {
        return give_up_saying(SCENARIO, "the files to drop are made", error.to_string());
    }
    let files = [("README.md", "# Notes\n"), (".dango/factory.toml", WORKFLOW)];
    super::folder::ready(SCENARIO, PROJECT, &files, opened);
}

fn seen(controller: &WindowController) -> Option<DraftSeen> {
    ide_ui_factory::probe::draft(controller.handle(), controller.context().factory_ui())
}

fn press(controller: &WindowController, control: DraftControl) -> bool {
    ide_ui_factory::probe::press_draft(controller.handle(), controller.context().factory_ui(), control)
}

/// Hands the files at `paths`, or a picture where `paths` is empty, to the draft as dropping or pasting does.
fn drop_files(controller: &WindowController, paths: &[PathBuf]) -> bool {
    let pasteboard = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
    pasteboard.clearContents();
    if paths.is_empty() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let data = objc2_foundation::NSData::with_bytes(&png);
        pasteboard.setData_forType(Some(&data), crate::util::constant!(objc2_app_kit::NSPasteboardTypePNG));
    } else {
        let urls: Vec<objc2::rc::Retained<objc2_foundation::NSURL>> = paths
            .iter()
            .map(|path| objc2_foundation::NSURL::fileURLWithPath(&crate::util::ns(&path.to_string_lossy())))
            .collect();
        let objects: Vec<&objc2::runtime::ProtocolObject<dyn objc2_app_kit::NSPasteboardWriting>> = urls
            .iter()
            .map(|url| objc2::runtime::ProtocolObject::from_ref(&**url))
            .collect();
        pasteboard.writeObjects(&objc2_foundation::NSArray::from_slice(&objects));
    }
    ide_ui_factory::probe::drop_on_draft(controller.handle(), controller.context().factory_ui(), &pasteboard)
}

fn opened(root: PathBuf) {
    let probe = root.clone();
    wait_within(
        SHORT,
        move || {
            window_of(&probe).is_some_and(|c| crate::context::app().leitstand().has(&probe) && c.window().is_some())
        },
        move |shown| {
            let Some(controller) = window_of(&root).filter(|_| shown) else {
                return give_up(SCENARIO, "the folder's window opens with its Leitstand");
            };
            ide_ui_factory::new_order(controller.handle(), controller.context().factory_ui());
            let typed = DraftTyped {
                title: TITLE.into(),
                description: "Write notes as the brief says.".into(),
                criteria: vec!["notes.txt holds notes".into()],
                ..DraftTyped::default()
            };
            let filled =
                ide_ui_factory::probe::type_into_draft(controller.handle(), controller.context().factory_ui(), &typed);
            if !filled || !press(&controller, DraftControl::Direct) {
                return give_up(SCENARIO, "\"Neuer Auftrag\" opens a draft that takes the typed order");
            }
            secret(root, &controller);
        },
    );
}

/// A text file that holds a secret keeps the draft from starting, with the file's name; before the file is read,
/// "Starten" waits for it.
fn secret(root: PathBuf, controller: &WindowController) {
    let dropped = drop_files(controller, &[outside().join(SECRET)]);
    let early = press(controller, DraftControl::Start);
    let probe = root.clone();
    wait_within(
        SHORT,
        move || {
            window_of(&probe)
                .and_then(|c| seen(&c))
                .is_some_and(|s| s.files == [SECRET])
        },
        move |read| {
            let Some(controller) = window_of(&root) else {
                return give_up(SCENARIO, "the folder's window stays open");
            };
            let pressed = read && press(&controller, DraftControl::Start);
            refused(root, dropped && !early && pressed);
        },
    );
}

/// Waits for the draft to say that its secret keeps it back.
fn refused(root: PathBuf, started: bool) {
    let refused = words::problem(&OptionProblem::SecretInAttachment { path: SECRET.into() });
    let has_gitleaks = crate::environment::get()
        .and_then(|login| ide_process::tool::which("gitleaks", ide_process::tool::var(login, "PATH")))
        .is_some();
    let probe = root.clone();
    wait_within(
        SHORT,
        move || {
            !has_gitleaks
                || window_of(&probe)
                    .and_then(|c| seen(&c))
                    .is_some_and(|s| s.messages.contains(&refused))
        },
        move |said| {
            let Some(controller) = window_of(&root) else {
                return give_up(SCENARIO, "the folder's window stays open");
            };
            let shown = seen(&controller);
            check(
                "a dropped text file with a secret keeps the draft from starting and names the file",
                started && said && shown.as_ref().is_some_and(|s| s.files == [SECRET]),
                format!("gitleaks {has_gitleaks}, started only once read {started}: {shown:?}"),
            );
            ide_ui_factory::probe::forget_draft_files(controller.handle(), controller.context().factory_ui());
            files(&controller);
        },
    );
}

/// The Markdown file from outside and a pasted picture come along as copies; then the app quits with the draft.
fn files(controller: &WindowController) {
    let brief = drop_files(controller, &[outside().join(BRIEF)]);
    let picture = drop_files(controller, &[]);
    let probe = controller.handle();
    let state = controller.context().factory_ui().clone();
    wait_within(
        SHORT,
        move || ide_ui_factory::probe::draft(probe, &state).is_some_and(|s| s.files.len() == 2),
        {
            let root = controller.folder().project_root().unwrap_or_default();
            move |both| {
                let Some(controller) = window_of(&root) else {
                    return give_up(SCENARIO, "the folder's window stays open");
                };
                let shown = seen(&controller);
                check(
                    "a dropped Markdown file and a pasted picture come along, and the draft can start",
                    brief
                        && picture
                        && both
                        && shown
                            .as_ref()
                            .is_some_and(|s| s.files.first().map(String::as_str) == Some(BRIEF) && s.start),
                    format!("{shown:?}"),
                );
                if let Some(window) = controller.window() {
                    window.displayIfNeeded();
                    snapshot(&window, "leitstand-draft");
                }
                finish(SCENARIO);
            }
        },
    );
}

fn second_launch() {
    let root = helpers::root(PROJECT);
    let probe = root.clone();
    wait_within(
        SHORT,
        move || window_of(&probe).is_some(),
        move |shown| {
            if !shown {
                helpers::open_trusted(&root);
            }
            let probe = root.clone();
            wait_within(
                SHORT,
                move || {
                    let listed = crate::leitstand::drafts(crate::context::app().leitstand(), &probe);
                    let tab = window_of(&probe).and_then(|c| seen(&c));
                    listed.len() == 1 && tab.is_some_and(|tab| tab.start)
                },
                move |found| came_back(&root, found),
            );
        },
    );
}

/// The draft came back with its files, in the panel and in its tab; "Starten" starts it.
fn came_back(root: &Path, found: bool) {
    let Some(controller) = window_of(root) else {
        return give_up(SCENARIO, "the folder's window comes back");
    };
    let shown = seen(&controller);
    let panel = ide_ui_factory::probe::panel(controller.handle(), controller.context().factory_ui());
    check(
        "after the restart the draft comes back in its tab with its text and files, and the panel lists it",
        found
            && shown
                .as_ref()
                .is_some_and(|s| s.title == TITLE && s.files.len() == 2 && s.criteria == ["notes.txt holds notes"])
            && panel.as_ref().is_some_and(|p| p.drafts.iter().any(|l| l == TITLE)),
        format!("{shown:?} / {panel:?}"),
    );
    if !press(&controller, DraftControl::Start) {
        return give_up(SCENARIO, "the draft that came back can start");
    }
    let root = root.to_path_buf();
    let probe = root.clone();
    wait_within(
        STATIONS,
        move || {
            let cx = crate::context::app();
            let leitstand = cx.leitstand();
            let ids = ide_leitstand::probe::order_ids(leitstand, &probe);
            ids.first()
                .is_some_and(|id| !ide_leitstand::probe::prompts_of(leitstand, id).is_empty())
        },
        move |prompted| started(&root, prompted),
    );
}

/// The draft is gone, and the builder's prompt names the copy of the brief instead of its text.
fn started(root: &Path, prompted: bool) {
    let cx = crate::context::app();
    let leitstand = cx.leitstand();
    let id = ide_leitstand::probe::order_ids(leitstand, root).into_iter().next();
    let prompt = id
        .as_ref()
        .map(|id| ide_leitstand::probe::prompts_of(leitstand, id).join("\n---\n"))
        .unwrap_or_default();
    let copy = id
        .as_ref()
        .map(|id| format!("attachments/{id}/{BRIEF}"))
        .unwrap_or_default();
    check(
        "the started draft leaves no draft behind, and the builder's prompt names the copy of the brief in the order's \
         folder without pasting it",
        prompted
            && crate::leitstand::drafts(leitstand, root).is_empty()
            && prompt.contains(&copy)
            && !prompt.contains("Write the notes."),
        prompt.clone(),
    );
    let Some(id) = id else {
        return give_up(SCENARIO, "the started draft becomes an order");
    };
    let (root, probe, order) = (root.to_path_buf(), root.to_path_buf(), id.clone());
    wait_within(
        SHORT,
        move || {
            crate::context::app()
                .leitstand()
                .detail(&probe, &order)
                .is_some_and(|d| d.now().len() >= 3)
        },
        move |_| now(&root, &id),
    );
}

/// The order's "Jetzt" follows the builder's last steps and its head line names the builder at work (E223).
fn now(root: &Path, id: &ide_factory::OrderId) {
    let detail = crate::context::app().leitstand().detail(root, id);
    let steps: Vec<String> = detail
        .as_ref()
        .map(|d| {
            d.now()
                .iter()
                .map(ide_ui_factory::model::detail::NowStep::words)
                .collect()
        })
        .unwrap_or_default();
    let edited = ide_ui_factory::model::detail::NowStep::Edits("notes.txt".into()).words();
    check(
        "\"Jetzt\" lists the builder's last three tool calls in order, the edit of notes.txt last",
        steps.len() >= 3
            && steps[steps.len() - 3..steps.len() - 1] == [LOOKED.to_string(), SEARCHED.to_string()]
            && steps.last().is_some_and(|last| {
                last.starts_with(edited.trim_end_matches("notes.txt")) && last.ends_with("notes.txt")
            })
            && detail.as_ref().is_some_and(|d| d.headline().is_some()),
        format!("{steps:?} / {:?}", detail.as_ref().and_then(|d| d.headline())),
    );
    finish(SCENARIO);
}
