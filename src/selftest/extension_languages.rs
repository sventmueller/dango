//! The `extension-languages` scenario (E549): packages of the real gallery are installed, their files get colours from
//! the package's grammar and a language server the package looks for itself, once the user allowed what it asks for.
//! Dart and Elixir need a toolchain of the user's; without it they have to say so.

use std::path::PathBuf;
use std::time::Duration;

use ide_ui_editor::EditorTextView;
use ide_ui_lsp::PackagedStanding;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSScrollView, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::helpers::{self, alert_texts, wait_within};
use super::{check, finish, snapshot};
use crate::window;

const SCENARIO: &str = "extension-languages";
const PROJECT: &str = "extension-languages-project";

struct Case {
    id: &'static str,
    version: &'static str,
    /// The package's name.
    name: &'static str,
    language: &'static str,
    file: &'static str,
    text: &'static str,
    /// Two words the grammar colours apart.
    words: [&'static str; 2],
    /// What a server's finding about the text says; none where the server needs what this Mac may lack.
    finding: Option<&'static str>,
    needs_toolchain: bool,
}

const CASES: &[Case] = &[
    Case {
        id: "terraform",
        version: "0.1.9",
        name: "Terraform",
        language: "Terraform",
        file: "main.tf",
        text: "variable \"region\" {\n  default = 12\n}\n\nvariable {\n}\n",
        words: ["\"region\"", "12"],
        finding: Some("variable"),
        needs_toolchain: false,
    },
    Case {
        id: "vue",
        version: "0.4.1",
        name: "Vue",
        language: "Vue.js",
        file: "App.vue",
        text: "<script setup lang=\"ts\">\nconst count: number = 'x'\n</script>\n\n<template>\n  <p>{{ count }}</p>\n</template>\n",
        words: ["const", "'x'"],
        finding: Some("not assignable"),
        needs_toolchain: false,
    },
    Case {
        id: "kotlin",
        version: "0.3.5",
        name: "Kotlin",
        language: "Kotlin",
        file: "Main.kt",
        text: "fun main() {\n    val answer: Int = \"x\"\n}\n",
        words: ["fun", "\"x\""],
        finding: None,
        needs_toolchain: false,
    },
    Case {
        id: "dart",
        version: "0.4.1",
        name: "Dart",
        language: "Dart",
        file: "main.dart",
        text: "void main() {\n  final answer = 'x';\n}\n",
        words: ["final", "'x'"],
        finding: None,
        needs_toolchain: true,
    },
    Case {
        id: "elixir",
        version: "0.7.1",
        name: "Elixir",
        language: "Elixir",
        file: "a.ex",
        text: "defmodule A do\n  def b, do: \"x\"\nend\n",
        words: ["defmodule", "\"x\""],
        finding: None,
        needs_toolchain: true,
    },
];

pub(crate) fn uses_gallery(scenario: &str) -> bool {
    scenario == SCENARIO
}

pub(crate) fn run() {
    // Vue's server knows types only through TypeScript's, which the app loads by itself as for a user.
    if let Err(error) = ide_core::settings::Settings::load_user().set(&ide_ui_lsp::keys::INSTALL_ON_OPEN, &true) {
        crate::diag::report("turning the installation of tools on for the self-test", error);
    }
    let files: Vec<(&str, &str)> = CASES.iter().map(|case| (case.file, case.text)).collect();
    helpers::open_project(SCENARIO, PROJECT, &files, |_| install(CASES));
}

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn install(cases: &'static [Case]) {
    if let Some((case, rest)) = cases.split_first() {
        return install_one(case, rest);
    }
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        ide_ui_settings::probe::show_servers(mtm);
    }
    helpers::wait_windows_drawn(|| {
        // The languages of extensions stand below the app's own.
        let page = ide_ui_settings::probe::selected_page().and_then(ide_ui_settings::probe::page_view);
        if let Some(document) = page.and_then(|page| scroll_view(&page)?.documentView()) {
            let height = document.bounds().size.height;
            let end = if document.isFlipped() { height - 1.0 } else { 0.0 };
            document.scrollRectToVisible(NSRect::new(NSPoint::new(0.0, end), NSSize::new(1.0, 1.0)));
        }
        helpers::wait_windows_drawn(|| {
            if let Some(window) = ide_ui_settings::probe::window() {
                snapshot(&window, "extension-languages-page");
            }
            finish(SCENARIO);
        });
    });
}

fn scroll_view(view: &NSView) -> Option<Retained<NSScrollView>> {
    let own = view.enclosingScrollView();
    own.or_else(|| view.subviews().iter().find_map(|child| scroll_view(&child)))
}

fn install_one(case: &'static Case, rest: &'static [Case]) {
    ide_ui_extensions::probe::install_from_gallery(window::app().extensions(), case.id, case.version);
    wait_within(
        Duration::from_secs(120),
        || standing(case).is_some(),
        move |there| {
            check("an extension is installed from the gallery", there, case.id);
            if let Some(controller) = window::for_project(&root()) {
                controller.tabs().open_file(&root().join(case.file));
            }
            coloured(case, rest);
        },
    );
}

fn coloured(case: &'static Case, rest: &'static [Case]) {
    let painted = || {
        editor(case).is_some_and(|view| {
            let [one, other] = case.words.map(|word| {
                let at = helpers::utf16_offset_of(&view, word, 1)?;
                ide_ui_editor::probe::styled_at(&view, at).map(|(colour, _)| colour)
            });
            one.is_some() && one != other
        })
    };
    wait_within(Duration::from_secs(60), painted, move |painted| {
        check(
            "the extension's grammar colours its file",
            painted,
            format!("{}: {:?}", case.id, standing(case)),
        );
        served(case, rest);
    });
}

fn served(case: &'static Case, rest: &'static [Case]) {
    let ended = || {
        allow();
        matches!(
            standing(case),
            Some(PackagedStanding::Running | PackagedStanding::Failed(_))
        )
    };
    wait_within(Duration::from_secs(300), ended, move |_| {
        let standing = standing(case);
        let running = standing == Some(PackagedStanding::Running);
        let explained = matches!(&standing, Some(PackagedStanding::Failed(why)) if !why.is_empty());
        check(
            "the extension's server runs, or says what it needs",
            running || (case.needs_toolchain && explained),
            format!("{}: {standing:?}, {:?}", case.id, alert_texts()),
        );
        found(case, rest);
    });
}

fn found(case: &'static Case, rest: &'static [Case]) {
    let Some(finding) = case.finding else {
        return pictured(case, rest);
    };
    let said = move || {
        allow();
        findings(case).iter().any(|text| text.contains(finding))
    };
    wait_within(Duration::from_secs(120), said, move |said| {
        check(
            "the extension's server finds the mistake",
            said,
            format!("{}: {:?}", case.id, findings(case)),
        );
        pictured(case, rest);
    });
}

fn pictured(case: &'static Case, rest: &'static [Case]) {
    helpers::when_drawn(root(), move |root| {
        if let Some(window) = window::for_project(&root).and_then(|controller| controller.window()) {
            snapshot(&window, &format!("extension-{}", case.id));
        }
        install(rest);
    });
}

fn standing(case: &Case) -> Option<PackagedStanding> {
    let languages = ide_ui_lsp::packaged_languages();
    let language = languages.into_iter().find(|language| language.name == case.language)?;
    Some(language.standing)
}

fn editor(case: &Case) -> Option<Retained<EditorTextView>> {
    helpers::editor(&*window::for_project(&root())?, case.file)
}

fn findings(case: &Case) -> Vec<String> {
    let marks = editor(case).map(|view| ide_ui_lsp::probe::marks_of(&*view));
    marks.into_iter().flatten().map(|(_, text)| text).collect()
}

/// Allows what the open dialog of an extension asks for, once its button takes a press.
fn allow() {
    let asks = CASES
        .iter()
        .any(|case| alert_texts().contains(&tf("Darf die Erweiterung „{}“ das?", &[case.name])));
    let sheet = window::for_project(&root())
        .and_then(|controller| controller.window())
        .and_then(|window| window.attachedSheet());
    if let (true, Some(content)) = (asks, sheet.and_then(|sheet| sheet.contentView())) {
        press(&content, t("Erlauben"));
    }
}

fn press(view: &NSView, title: &str) -> bool {
    if let Some(button) = view.downcast_ref::<NSButton>()
        && button.title().to_string() == title
        && button.isEnabled()
    {
        // SAFETY: A press as the user makes it, without a sender.
        unsafe { button.performClick(None) };
        return true;
    }
    view.subviews().iter().any(|child| press(&child, title))
}
