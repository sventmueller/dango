//! The `dictation` scenario, built with dictation and with a microphone and an engine of the self-test behind
//! lowspeak's seam: the key question and taking Lowspeak's key over, text at the cursor of the editor and of the
//! composer as one undo step, a dictation that keeps its field while the focus moves, the menu item, Esc while
//! recording and while transcribing, a failure in the interface language, the states of the controls and the settings
//! tab, in light and dark.

use std::path::PathBuf;
use std::time::Duration;

use lowspeak::dictation::{Failure, Target};
use lowspeak::models::ApiProvider;
use lowspeak::transcription::error::TranscriptionError;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSModalResponse,
    NSStandardKeyBindingResponding, NSTextView,
};
use objc2_foundation::NSRange;
use splat_i18n::t;

use super::helpers::{dictations, editor_in, next_turn, stays, wait_drawn, wait_until};
use super::{check, give_up, helpers, snapshot};
use crate::util::{constant, main_on_run_loop};
use crate::window::{self, WindowController};
use ide_ui_agent::AgentKey;
use ide_ui_dictation::probe::{self as dictation, Answer};

const SCENARIO: &str = "dictation";
const NOTES: &str = "notes.md";
const TEXT: &str = "Notiz: \n";
/// Long enough for a picture of the spinner.
const SLOW: Duration = Duration::from_millis(1500);
const QUICK: Duration = Duration::from_millis(200);

const PROJECT: &str = "dictation-project";
/// How long the dropped transcription would take to arrive, with a margin.
const DROPPED_TEXT: Duration = SLOW.saturating_add(Duration::from_millis(800));

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn controller() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn editor() -> Option<Retained<crate::editor::EditorTextView>> {
    editor_in(&*controller()?, &root().join(NOTES))
}

fn editor_target() -> Option<Target> {
    let view = editor()?;
    dictation::target_of(&dictations(), &view)
}

fn focused_text() -> Option<Retained<NSTextView>> {
    let responder = controller()?.window()?.firstResponder()?;
    responder.downcast::<NSTextView>().ok()
}

/// Esc in the field with the focus, as the key's binding sends it.
fn escape() {
    if let Some(text) = focused_text() {
        // SAFETY: `cancelOperation:` is a command of the standard key bindings, which take the sender only.
        unsafe { text.doCommandBySelector(objc2::sel!(cancelOperation:)) };
    }
}

/// Answers the next alert with `response` as soon as it shows, after checking that it offers to take Lowspeak's key
/// over and taking a picture of it.
fn answer_key_question(picture: &'static str, response: NSModalResponse) {
    helpers::when_alert_shows(None, move |alert| {
        let texts = super::helpers::alert_texts();
        let question = splat_i18n::tf(
            "Lowspeak hat einen Schlüssel für {}. Für {} übernehmen?",
            &[ApiProvider::OpenAi.display_name(), ide_product::NAME],
        );
        check(
            "a dictation without the app's key offers to take Lowspeak's over",
            texts.contains(&question),
            texts.join(" | "),
        );
        alert.display();
        snapshot(alert, picture);
        helpers::answer_alert(response);
    });
}

pub(crate) fn run() {
    helpers::open_project(SCENARIO, PROJECT, &[(NOTES, TEXT)], |controller| {
        controller.tabs().open_file(&root().join(NOTES));
        wait_for_editor_target();
    });
}

fn wait_for_editor_target() {
    wait_until(
        || editor_target().is_some(),
        |ok| {
            check("an editor has a microphone in its status bar", ok, "");
            if !ok {
                return give_up(SCENARIO, "an editor has a microphone in its status bar");
            }
            first_dictation();
        },
    );
}

/// The first dictation asks for the missing key: Lowspeak has one, and taking it over keeps a copy of the app's own.
fn first_dictation() {
    let (Some(view), Some(target)) = (editor(), editor_target()) else {
        return give_up(SCENARIO, "the editor is open and dictates into it");
    };
    let seen = dictation::seen(&dictations(), target);
    check(
        "the microphone starts a dictation",
        !seen.recording && seen.label == t("Diktat starten"),
        format!("{seen:?}"),
    );
    view.setSelectedRange(NSRange::new(TEXT.encode_utf16().count() - 1, 0));
    dictation::answer([Answer {
        after: SLOW,
        result: Ok("mit Diktat".into()),
    }]);
    answer_key_question("dictation-key-question", NSAlertFirstButtonReturn);
    main_on_run_loop(move || dictation::click(&dictations(), target));
    wait_until(
        move || dictation::seen(&dictations(), target).listening,
        move |ok| editor_listening(ok, target),
    );
}

fn editor_listening(ok: bool, target: Target) {
    check(
        "the key Lowspeak keeps is taken over once and kept as the app's own",
        ide_ui_dictation::has_key(&dictations(), ApiProvider::OpenAi),
        "",
    );
    let seen = dictation::seen(&dictations(), target);
    check(
        "a listening editor says so, with a button that ends the dictation and tells VoiceOver",
        ok && seen.line == t("Höre zu …") && seen.label == t("Diktat beenden") && seen.value == seen.line,
        format!("{seen:?}"),
    );
    let Some(window) = controller().and_then(|c| c.window()) else {
        return give_up(SCENARIO, "the editor's window shows");
    };
    wait_drawn(&window, move || {
        helpers::picture_of(&root(), "dictation-editor-listening");
        if let Some(window) = controller().and_then(|c| c.window()) {
            window.makeFirstResponder(None);
        }
        dictation::click(&dictations(), target);
        wait_until(
            move || dictation::seen(&dictations(), target).spinning,
            move |ok| editor_transcribing(ok, target),
        );
    });
}

fn editor_transcribing(ok: bool, target: Target) {
    let seen = dictation::seen(&dictations(), target);
    check(
        "while it transcribes, the editor shows a spinner and says so",
        ok && seen.transcribing && seen.line == t("Transkribiere …"),
        format!("{seen:?}"),
    );
    helpers::picture_of(&root(), "dictation-editor-transcribing");
    let expected = TEXT.replace(": ", ": mit Diktat");
    wait_until(
        move || editor().is_some_and(|v| v.document().text().to_string() == TEXT.replace(": ", ": mit Diktat")),
        move |ok| {
            let text = editor().map(|v| v.document().text().to_string()).unwrap_or_default();
            check(
                "the text goes in at the editor's cursor, though the focus left it",
                ok,
                format!("{text:?}, expected {expected:?}"),
            );
            undone();
        },
    );
}

fn undone() {
    let Some(view) = editor() else {
        return give_up(SCENARIO, "the editor is open");
    };
    if let Some(undo) = view.undoManager() {
        undo.undo();
    }
    let text = view.document().text().to_string();
    check("one undo takes the dictation back", text == TEXT, format!("{text:?}"));
    composer();
}

/// The menu item dictates into the composer that has the focus.
fn composer() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(controller) = controller() else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let Some(tab) = ide_ui_agent::probe::open_replay(&controller) else {
        return give_up(SCENARIO, "an AI tab opens");
    };
    tab.focus_composer();
    ide_ui_agent::probe::tab(&tab).type_in_composer("Bitte ");
    let Some(target) = focused_text()
        .as_deref()
        .and_then(|text| dictation::target_of(&dictations(), text))
    else {
        return give_up(SCENARIO, "the composer has a microphone");
    };
    let (title, enabled) = dictation::menu_item(&dictations(), mtm);
    check(
        "the menu offers to start a dictation in the field with the focus",
        enabled && title == t("Diktat starten"),
        title,
    );
    dictation::answer([Answer {
        after: QUICK,
        result: Ok("prüfe das".into()),
    }]);
    dictation::menu(&dictations(), mtm);
    let key = tab.key;
    wait_until(
        move || dictation::seen(&dictations(), target).listening,
        move |ok| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let (title, _) = dictation::menu_item(&dictations(), mtm);
            check(
                "while it records, the menu item ends it",
                ok && title == t("Diktat beenden"),
                title,
            );
            helpers::picture_of(&root(), "dictation-composer-listening");
            dictation::menu(&dictations(), mtm);
            wait_until(
                move || {
                    super::agent::tab_of(key)
                        .is_some_and(|t| ide_ui_agent::probe::tab(&t).composer_text() == "Bitte prüfe das")
                },
                move |ok| {
                    let text = super::agent::tab_of(key)
                        .map(|t| ide_ui_agent::probe::tab(&t).composer_text())
                        .unwrap_or_default();
                    check("the text goes in at the composer's cursor", ok, format!("{text:?}"));
                    escape_recording(target, key);
                },
            );
        },
    );
}

/// Esc in the field ends a recording without text.
fn escape_recording(target: Target, key: AgentKey) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if let Some(controller) = controller() {
        super::agent::appearance(&controller, constant!(NSAppearanceNameDarkAqua));
    }
    dictation::menu(&dictations(), mtm);
    wait_until(
        move || dictation::seen(&dictations(), target).listening,
        move |ok| {
            helpers::picture_of(&root(), "dictation-composer-listening-dark");
            escape();
            let seen = dictation::seen(&dictations(), target);
            check(
                "Esc ends a recording",
                ok && !seen.recording && seen.line.is_empty(),
                format!("{seen:?}"),
            );
            // A microphone still closing makes the next start wait and retry until it is free.
            next_turn(move || escape_transcription(target, key));
        },
    );
}

/// Esc while the recording is transcribed drops its text.
fn escape_transcription(target: Target, key: AgentKey) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    dictation::answer([Answer {
        after: SLOW,
        result: Ok("verworfen".into()),
    }]);
    dictation::menu(&dictations(), mtm);
    wait_until(
        move || dictation::seen(&dictations(), target).listening,
        move |_| {
            let Some(mtm) = MainThreadMarker::new() else { return };
            dictation::menu(&dictations(), mtm);
            wait_until(
                move || dictation::seen(&dictations(), target).transcribing,
                move |_| {
                    escape();
                    let composer = move || {
                        super::agent::tab_of(key)
                            .map(|t| ide_ui_agent::probe::tab(&t).composer_text())
                            .unwrap_or_default()
                    };
                    stays(
                        DROPPED_TEXT,
                        move || composer() == "Bitte prüfe das",
                        move |_| {
                            let text = composer();
                            let seen = dictation::seen(&dictations(), target);
                            check(
                                "Esc while it transcribes drops the text",
                                text == "Bitte prüfe das" && !seen.transcribing,
                                format!("{text:?}, {seen:?}"),
                            );
                            send_recording(target, key);
                        },
                    );
                },
            );
        },
    );
}

/// The send button while it records ends the recording and sends its text with what was typed.
fn send_recording(target: Target, key: AgentKey) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(tab) = super::agent::tab_of(key) else {
        return give_up(SCENARIO, "the AI tab is open");
    };
    ide_ui_agent::probe::tab(&tab).type_in_composer("");
    let before = ide_ui_agent::probe::tab(&tab).send_enabled();
    dictation::answer([Answer {
        after: QUICK,
        result: Ok("gleich abschicken".into()),
    }]);
    dictation::menu(&dictations(), mtm);
    wait_until(
        move || dictation::seen(&dictations(), target).listening,
        move |ok| {
            let Some(tab) = super::agent::tab_of(key) else {
                return helpers::gone();
            };
            check(
                "the send button takes a click while it records into an empty composer",
                ok && !before && ide_ui_agent::probe::tab(&tab).send_enabled(),
                format!("before: {before}"),
            );
            helpers::picture_of(&root(), "dictation-composer-send");
            tab.send_or_stop();
            let queued = move || {
                super::agent::tab_of(key)
                    .map(|t| ide_ui_agent::probe::tab(&t).queued())
                    .unwrap_or_default()
            };
            wait_until(
                move || queued() == ["gleich abschicken"],
                move |ok| {
                    let left = super::agent::tab_of(key).map(|t| ide_ui_agent::probe::tab(&t).composer_text());
                    check(
                        "the send button ends the recording and sends its text",
                        ok && left.as_deref() == Some(""),
                        format!("{:?}, left {left:?}", queued()),
                    );
                    failure();
                },
            );
        },
    );
}

/// A failed transcription says why in the interface language, in lowspeak's words.
fn failure() {
    if let Some(controller) = controller() {
        controller.tabs().open_file(&root().join(NOTES));
    }
    let Some(target) = editor_target() else {
        return give_up(SCENARIO, "the editor is a dictation target");
    };
    dictation::answer([Answer {
        after: QUICK,
        result: Err(TranscriptionError::InvalidResponse),
    }]);
    dictation::click(&dictations(), target);
    wait_until(
        move || dictation::seen(&dictations(), target).listening,
        move |_| {
            dictation::click(&dictations(), target);
            let expected = dictation::failure_text(&Failure::Transcription(TranscriptionError::InvalidResponse));
            let language = objc2_foundation::NSBundle::mainBundle()
                .preferredLocalizations()
                .firstObject()
                .map_or_else(|| "en".to_string(), |l| l.to_string());
            let lowspeak = lowspeak::dictation::texts_for_locale(&language).invalid_response;
            wait_until(
                move || {
                    !dictation::seen(&dictations(), target).line.is_empty()
                        && !dictation::seen(&dictations(), target).transcribing
                },
                move |ok| {
                    let seen = dictation::seen(&dictations(), target);
                    check(
                        "a failure shows under the field in the interface language",
                        ok && seen.line == expected && expected == lowspeak,
                        format!("{seen:?}, {language}: {lowspeak:?}"),
                    );
                    helpers::picture_of(&root(), "dictation-editor-failed-dark");
                    super::dictation_fn::run(target, settings);
                },
            );
        },
    );
}

fn settings() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if let Some(controller) = controller() {
        super::agent::appearance(&controller, constant!(objc2_app_kit::NSAppearanceNameAqua));
    }
    ide_ui_settings::probe::show_dictation(mtm);
    let expected = || ide_ui_settings::probe::dictation_keys() == ["OpenAI: im Schlüsselbund", "Groq: in Lowspeak"];
    wait_until(expected, |ok| {
        check(
            "the settings tell the key taken over from the one Lowspeak still keeps",
            ok,
            ide_ui_settings::probe::dictation_keys().join(" | "),
        );
        settings_pictures();
    });
}

fn settings_pictures() {
    helpers::wait_for(ide_ui_settings::probe::window, move |window| {
        if let Some(window) = window {
            snapshot(&window, "dictation-settings");
            window.setAppearance(NSAppearance::appearanceNamed(constant!(NSAppearanceNameDarkAqua)).as_deref());
            wait_drawn(&window, move || {
                if let Some(window) = ide_ui_settings::probe::window() {
                    snapshot(&window, "dictation-settings-dark");
                }
                super::dictation_failures::settings_buttons();
            });
        } else {
            super::dictation_failures::settings_buttons();
        }
    });
}
