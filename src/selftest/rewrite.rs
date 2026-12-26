//! The `editor-rewrite` scenario (E571, E572) with the stub provider, which sends nothing anywhere: "Mit AI umschreiben
//! …" opens the panel under the selection with the keyboard in its field; Return asks for consent and says what goes
//! out; the answer comes in as a diff while the document stays untouched; a further instruction refines it with all
//! before it; ⌘↩ takes it as one undo step and gives the keyboard back; Esc drops it. An edit above leaves the
//! proposal, one in the passage ends it. A secret beside the passage sends nothing and names its line, and a file on
//! the exclusion list is not rewritten. The settings name the provider allowed. Pictures of the panel while it asks,
//! while the answer comes in, with the proposal in light and dark, and near the end of the window.

use std::rc::Rc;
use std::time::Duration;

use ide_agent::stub::{Answer, Seen, Stub};
use ide_agent::{Endpoint, ProviderKind};
use ide_core::settings::Settings;
use ide_ui_agent::own_agent::ModelChoice;
use ide_ui_editor::probe::rewrite as probe;
use ide_ui_editor::rewrite::source::{CONSENT, MODEL};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSMenuItemValidation,
    NSTextInputClient,
};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::helpers::{self, editor_in, editors, text_of, wait_drawn, wait_until};
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::editor::EditorTextView;
use crate::util::constant;

const SCENARIO: &str = "editor-rewrite";
const PROJECT: &str = "rewrite-project";
const MAIN: &str = "src/prices.rs";
const KEYS: &str = "src/keys.rs";
const ENDPOINT: &str = "rewrite-stub";
/// An access key in the shape gitleaks' `aws-access-token` rule looks for; it opens nothing.
const FAKE_KEY: &str = "// aws_access_key_id = AKIAQYLPMN5HHHFPZAM2\n";

const BEFORE: &str = "//! The prices of an order.\n\n";
const OLD: &str = "pub fn total(prices: &[u32]) -> u32 {\n    let mut sum = 0;\n    for price in prices {\n        sum += price;\n    }\n    sum\n}\n";
const NEW: &str = "pub fn total(prices: &[u32]) -> u32 {\n    prices.iter().sum()\n}\n";
const NEWER: &str =
    "/// What `prices` cost together.\npub fn total(prices: &[u32]) -> u32 {\n    prices.iter().sum()\n}\n";
const FIRST: &str = "with an iterator";
const SECOND: &str = "and with a doc comment";

/// What every step needs.
#[derive(Clone)]
struct Fixture {
    stub: Rc<Stub>,
}

impl Fixture {
    /// The text of the requests the stub got.
    fn requests(&self) -> Vec<String> {
        let content = |seen: Seen| seen.json()["messages"][1]["content"].as_str().unwrap_or("").to_string();
        self.stub.seen().into_iter().map(content).collect()
    }
}

/// `text` as a stream, a line at a time.
fn stream(text: &str) -> Answer {
    let mut events = String::new();
    for line in text.split_inclusive('\n') {
        let event = serde_json::json!({"choices": [{"index": 0, "delta": {"content": line}}]});
        events.push_str(&format!("data: {event}\n\n"));
    }
    events.push_str("data: {\"choices\": [{\"index\": 0, \"delta\": {}, \"finish_reason\": \"stop\"}]}\n\n");
    events.push_str("data: [DONE]\n\n");
    Answer::events_slowly(&events, Duration::from_millis(600))
}

/// Brings `file` to the front and returns its editor.
fn open(file: &str) -> Option<Retained<EditorTextView>> {
    helpers::open_file(&helpers::root(PROJECT), file)
}

/// The editor of the prices, which leaves the keyboard where it is.
fn main_view() -> Option<Retained<EditorTextView>> {
    let root = helpers::root(PROJECT);
    let controller = crate::window::for_project(&root)?;
    editor_in(&controller, &root.join(MAIN))
}

fn shown() -> probe::Shown {
    main_view().and_then(|view| probe::shown(&view)).unwrap_or_default()
}

fn select(view: &EditorTextView, text: &str) -> bool {
    let Some(at) = helpers::utf16_offset_of(view, text, 0) else {
        return false;
    };
    view.setSelectedRange(NSRange::new(at, helpers::utf16_len(text)));
    true
}

fn rewrite(view: &EditorTextView) {
    let sender: Option<&AnyObject> = None;
    // SAFETY: The editor answers ideRewrite:, which returns nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![view, ideRewrite: sender] };
}

/// Whether the menu bar's command works for `view` now.
fn offered(mtm: MainThreadMarker, view: &EditorTextView) -> bool {
    helpers::menu_item(mtm, sel!(ideRewrite:), |_| true).is_some_and(|item| view.validateMenuItem(&item))
}

fn send(view: &EditorTextView, instruction: &str) -> bool {
    probe::type_instruction(view, instruction) && probe::press_in_field(view, sel!(insertNewline:))
}

/// Calls `next` with the editor of the prices once `ready` holds for what the panel shows, as the check `name`.
fn when(
    name: &'static str,
    ready: impl Fn(&probe::Shown) -> bool + 'static,
    next: impl FnOnce(Retained<EditorTextView>) + 'static,
) {
    wait_until(
        move || ready(&shown()),
        move |ok| {
            check(name, ok, format!("{:?}", shown()));
            match main_view() {
                Some(view) => next(view),
                None => give_up(SCENARIO, "src/prices.rs is open in an editor"),
            }
        },
    );
}

/// Takes the picture `name` of the window of `view` once it is drawn.
fn picture(view: &EditorTextView, name: &'static str, then: impl FnOnce() + 'static) {
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    let drawn = window.clone();
    wait_drawn(&window, move || {
        snapshot(&drawn, name);
        then();
    });
}

pub(crate) fn run() {
    let stub = Stub::start(|seen| stream(if seen.body.contains(SECOND) { NEWER } else { NEW }));
    let stub = match stub {
        Ok(stub) => Rc::new(stub),
        Err(error) => return give_up_saying(SCENARIO, "the stub provider starts", error.to_string()),
    };
    let base = format!("{}/v1", stub.url());
    ide_ui_agent::own_agent::save_endpoint(Endpoint::new(ENDPOINT, ProviderKind::OpenAiCompatible, "Stub", &base));
    let mut settings = Settings::load_user();
    let choice = ModelChoice {
        endpoint: ENDPOINT.into(),
        model: "stub-model".into(),
    };
    let chosen = settings.set(&MODEL, &Some(choice));
    let cleared = settings.set(&CONSENT, &Vec::new());
    check(
        "the stub is the model for rewriting",
        chosen.is_ok() && cleared.is_ok(),
        "",
    );
    let fixture = Fixture { stub };
    let rest: String = (1..=80)
        .map(|n| format!("\npub const STEP_{n}: u32 = {n};\n"))
        .collect();
    let main = format!("{BEFORE}{OLD}{rest}");
    let keys = format!("{FAKE_KEY}{OLD}");
    let files = [
        (MAIN, main.as_str()),
        (KEYS, keys.as_str()),
        (".env.local", "TOKEN=1\n"),
    ];
    helpers::open_project(SCENARIO, PROJECT, &files, move |_| {
        wait_until(helpers::gitleaks_installed, move |installed| {
            if installed {
                asks(fixture);
            } else {
                super::skip(
                    SCENARIO,
                    "nothing is sent without gitleaks",
                    "gitleaks is not installed",
                );
            }
        });
    });
}

fn asks(fixture: Fixture) {
    let (Some(mtm), Some(excluded)) = (MainThreadMarker::new(), open(".env.local")) else {
        return give_up(SCENARIO, ".env.local opens in an editor");
    };
    check(
        "a file on the exclusion list of the predictions is not rewritten",
        !offered(mtm, &excluded),
        "",
    );
    let Some(view) = open(MAIN) else {
        return give_up(SCENARIO, "src/prices.rs opens in an editor");
    };
    check(
        "the command works for code",
        offered(mtm, &view) && select(&view, OLD),
        "",
    );
    rewrite(&view);
    when(
        "the panel opens under the selection with the keyboard in its field and names the model",
        |shown| {
            shown.focused
                && shown.inside
                && !shown.covers
                && shown.model.contains("stub-model")
                && shown.model.contains("Stub")
                && shown.offers == (false, false, false)
        },
        move |view| {
            let typed = send(&view, FIRST);
            let Some(window) = view.window() else {
                return give_up(SCENARIO, "the editor is in a window");
            };
            check("Return in the field sends the instruction", typed, "");
            helpers::when_sheet_settled(window.clone(), move |ok| {
                check(
                    "the first request to a provider outside the Mac asks, and nothing went out before the answer",
                    ok && fixture.requests().is_empty(),
                    format!("{} requests", fixture.requests().len()),
                );
                let Some(sheet) = window.attachedSheet() else {
                    return give_up(SCENARIO, "the question for consent shows");
                };
                let mut texts = Vec::new();
                if let Some(content) = sheet.contentView() {
                    helpers::texts_in(&content, &mut texts);
                }
                let says = texts.join("\n");
                check(
                    "the question names the provider, what goes there and the check for secrets",
                    says.contains(&tf("Text zum Umschreiben an {} senden?", &["Stub"])) && says.contains("gitleaks"),
                    says,
                );
                helpers::sheet_picture(&window, "editor-rewrite-consent");
                window.endSheet_returnCode(&sheet, NSAlertFirstButtonReturn);
                streams(fixture);
            });
        },
    );
}

fn streams(fixture: Fixture) {
    when(
        "the answer comes in as a diff that can be stopped, and lines it has not reached do not show as removed",
        |shown| shown.offers == (false, true, false) && shown.proposal.contains("+     prices.iter().sum()"),
        move |view| {
            check(
                "the document stays untouched while the answer comes in",
                text_of(&view).contains(OLD) && !view.document().is_dirty(),
                "",
            );
            picture(&view, "editor-rewrite-streaming", move || proposed(fixture));
        },
    );
}

fn proposed(fixture: Fixture) {
    when(
        "the whole proposal shows, can be taken, and the field asks for changes to it",
        |shown| {
            shown.offers == (false, false, true)
                && shown.proposal.contains("−     let mut sum = 0;")
                && shown.instruction.is_empty()
                && shown.placeholder == t("Sag, was am Vorschlag anders sein soll")
        },
        move |view| {
            let requests = fixture.requests();
            let sent = requests.first().cloned().unwrap_or_default();
            check(
                "one request went out, with the instruction, the path in the project, the selection and what is around it",
                requests.len() == 1
                    && [FIRST, MAIN, OLD, "The prices of an order.", "STEP_80"]
                        .iter()
                        .all(|part| sent.contains(part))
                    && !sent.contains(&helpers::root(PROJECT).display().to_string()),
                sent,
            );
            check(
                "the proposal is not in the document",
                text_of(&view).contains(OLD) && !view.document().is_dirty(),
                "",
            );
            picture(&view.clone(), "editor-rewrite", move || {
                dark(&view, move || refines(fixture))
            });
        },
    );
}

/// The picture of the proposal in dark appearance.
fn dark(view: &EditorTextView, then: impl FnOnce() + 'static) {
    let Some(window) = view.window() else {
        return give_up(SCENARIO, "the editor is in a window");
    };
    let dark = NSAppearance::appearanceNamed(constant!(NSAppearanceNameDarkAqua));
    window.setAppearance(dark.as_deref());
    picture(view, "editor-rewrite-dark", move || {
        window.setAppearance(None);
        then();
    });
}

fn refines(fixture: Fixture) {
    let Some(view) = main_view() else {
        return give_up(SCENARIO, "src/prices.rs is open in an editor");
    };
    check("a further instruction goes out", send(&view, SECOND), "");
    when(
        "a further instruction refines the proposal without asking for consent again",
        |shown| shown.offers == (false, false, true) && shown.proposal.contains("+ /// What `prices` cost together."),
        move |view| {
            let sent = fixture.requests().last().cloned().unwrap_or_default();
            check(
                "the request holds the instruction before and the proposal it led to",
                [FIRST, SECOND, NEW, OLD].iter().all(|part| sent.contains(part)),
                sent,
            );
            let took = probe::press_command_return(&view);
            let text = text_of(&view);
            check(
                "⌘↩ puts the proposal in the selection's place and closes the panel",
                took && text.starts_with(&format!("{BEFORE}{NEWER}\npub const STEP_1"))
                    && probe::shown(&view).is_none(),
                text.lines().take(8).collect::<Vec<_>>().join("\n"),
            );
            let keyboard = view.window().and_then(|window| window.firstResponder());
            let back = keyboard.is_some_and(|first| std::ptr::addr_eq(&raw const *first, &raw const *view));
            check("the keyboard is back in the editor", back, "");
            undo(&view);
            check(
                "one undo brings the old text back",
                text_of(&view).starts_with(&format!("{BEFORE}{OLD}\npub const STEP_1")),
                "",
            );
            edited_above(&view, fixture);
        },
    );
}

fn undo(view: &EditorTextView) {
    let sender: Option<&AnyObject> = None;
    // SAFETY: The editor answers undo:, which returns nothing, with an optional sender.
    let () = unsafe { objc2::msg_send![view, undo: sender] };
}

/// Has the function rewritten once more and calls `next` with the proposal, as the check `name`.
fn propose(view: &EditorTextView, name: &'static str, next: impl FnOnce(Retained<EditorTextView>) + 'static) {
    let ready = select(view, OLD);
    rewrite(view);
    check("the panel opens again and sends", ready && send(view, FIRST), "");
    when(name, |shown| shown.offers == (false, false, true), next);
}

fn edited_above(view: &EditorTextView, fixture: Fixture) {
    propose(view, "a second rewriting brings a proposal", move |view| {
        helpers::type_at(&view, NSRange::new(0, 0), "// First.\n");
        let took = probe::press_command_return(&view);
        let text = text_of(&view);
        check(
            "an edit above leaves the proposal, which goes where its passage went",
            took && text.starts_with(&format!("// First.\n{BEFORE}{NEW}\npub const STEP_1")),
            text.lines().take(8).collect::<Vec<_>>().join("\n"),
        );
        undo(&view);
        edited_inside(&view, fixture);
    });
}

fn edited_inside(view: &EditorTextView, fixture: Fixture) {
    propose(view, "a third rewriting brings a proposal", move |view| {
        let inside = helpers::utf16_offset_of(&view, "let mut sum", 0).unwrap_or(0);
        helpers::type_at(&view, NSRange::new(inside, 0), "/* here */ ");
        when(
            "an edit in the passage ends the proposal and says so",
            |shown| {
                !shown.offers.2
                    && shown.proposal.is_empty()
                    && shown.note == t("Der Text wurde inzwischen geändert, deshalb ist der Vorschlag verfallen.")
            },
            move |view| dropped(&view, fixture),
        );
    });
}

/// Esc in the editor and in the field closes the panel; stopping ends the request.
fn dropped(view: &EditorTextView, fixture: Fixture) {
    let text = text_of(view);
    // SAFETY: A selector of the standard key bindings, which the text view answers, as a key press would send it.
    unsafe { view.doCommandBySelector(sel!(cancelOperation:)) };
    check("Esc in the editor closes the panel", probe::shown(view).is_none(), "");
    let last = helpers::utf16_offset_of(view, "pub const STEP_80", 0).unwrap_or(0);
    view.setSelectedRange(NSRange::new(last, 0));
    rewrite(view);
    let asks = t("Beschreib den Text, der hier entstehen soll");
    let sent = send(view, FIRST);
    when(
        "without a selection it asks for the text to write, whole on screen at the end of the file",
        move |shown| shown.inside && shown.placeholder == asks && shown.offers.1,
        move |view| {
            check("the instruction goes out at the caret", sent, "");
            probe::press_stop(&view);
            check(
                "the button stops the request and the panel says so",
                shown().note == t("Gestoppt.") && !shown().offers.1,
                format!("{:?}", shown()),
            );
            picture(&view.clone(), "editor-rewrite-end", move || {
                let pressed = probe::press_in_field(&view, sel!(cancelOperation:));
                check(
                    "Esc in the field closes the panel and leaves the text as it was",
                    pressed && probe::shown(&view).is_none() && text_of(&view) == text,
                    "",
                );
                secret(fixture);
            });
        },
    );
}

fn secret(fixture: Fixture) {
    let Some(view) = open(KEYS) else {
        return give_up(SCENARIO, "src/keys.rs opens in an editor");
    };
    let before = fixture.requests().len();
    let ready = select(&view, OLD);
    rewrite(&view);
    let sent = send(&view, FIRST);
    let looked = view.clone();
    let note = move || probe::shown(&looked).map(|shown| shown.note).unwrap_or_default();
    let expected = tf(
        "Nichts gesendet: Möglicherweise ein Secret in {} ({}).",
        &[&format!("{KEYS}:1"), "aws-access-token"],
    );
    let says = note.clone();
    wait_until(
        move || says() == expected,
        move |ok| {
            check(
                "a secret beside the passage sends nothing and names file and line",
                ready && sent && ok && fixture.requests().len() == before,
                note(),
            );
            probe::press_in_field(&view, sel!(cancelOperation:));
            settings();
        },
    );
}

fn settings() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::probe::show_agents(mtm);
    wait_until(
        || ide_ui_settings::probe::rewriting_allowed().is_some(),
        |ok| {
            let allowed = ide_ui_settings::probe::rewriting_allowed();
            check(
                "the settings of the agents name the provider allowed for rewriting",
                ok && allowed.as_ref().is_some_and(|(text, on)| text.contains("Stub") && *on),
                format!("{allowed:?}"),
            );
            let reach = ide_ui_settings::probe::rewriting_reach();
            check(
                "the part about rewriting stays inside the column of its page",
                reach.is_some_and(|(reach, column)| reach <= column + 0.5),
                format!("{reach:?}"),
            );
            check(
                "every editor is saved before quitting",
                ide_ui_editor::probe::save_all(&editors()),
                format!("{} unsaved", ide_ui_editor::probe::dirty_count(&editors())),
            );
            let Some(window) = ide_ui_settings::probe::window() else {
                return give_up(SCENARIO, "the settings window is open");
            };
            wait_drawn(&window.clone(), move || {
                snapshot(&window, "editor-rewrite-settings");
                window.close();
                finish(SCENARIO);
            });
        },
    );
}
