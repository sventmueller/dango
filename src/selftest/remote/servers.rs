//! The fifth part of the `remote` scenario (phase 16, stage 5): a TypeScript file of the copy gets its diagnostics from
//! vtsls of the app's tools folder, running on this Mac though the copy is never trusted (E213). Beside it the folder
//! there holds what would run a program of the project if a server or a lookup followed it, each writing a sentinel
//! file on this Mac: a tsserver plugin named in `tsconfig.json`, the project's own `tsc`, an ESLint configuration, a
//! build script, a proc macro, a toolchain file and Cargo's configuration with a compiler wrapper. vtsls installs into
//! the app's tools folder from the status bar when it is missing there, so this part needs node and npm on this Mac.
//! The scenario removes the folder there afterwards.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_process::{Event, Kind};
use ide_ui_remote::Remote;
use objc2::rc::Retained;

use super::CONNECT;
use crate::editor::EditorTextView;
use crate::selftest::check;
use crate::selftest::helpers::wait_within;
use crate::window::WindowController;

/// Long enough for npm to install vtsls on a slow line.
const INSTALL: Duration = Duration::from_secs(300);
/// How long the first diagnostics may take once the server runs.
const DIAGNOSTICS: Duration = Duration::from_secs(90);
/// The only language server the part may start.
const ALLOWED: &str = "vtsls";

/// The folder there the part makes, and the sentinel on this Mac.
struct Names {
    folder: String,
    sentinel: PathBuf,
}

/// The script that writes the project into `names.folder` there: a type error in `main.ts`, and every way a program of
/// the project could run, each writing the sentinel.
fn project(names: &Names) -> String {
    let sentinel = names.sentinel.display();
    let write = format!("require('fs').writeFileSync('{sentinel}', __filename);");
    let touch = format!("#!/bin/sh\\ntouch \"{sentinel}\"\\n");
    format!(
        r#"set -e
mkdir -p '{folder}' && cd '{folder}'
mkdir -p node_modules/.bin node_modules/ide-selftest-plugin .cargo macros/src src
printf 'export const answer: number = "forty-two";\n' > main.ts
printf '{{"compilerOptions":{{"strict":true,"noEmit":true,"plugins":[{{"name":"ide-selftest-plugin"}}]}},"include":["*.ts"]}}\n' > tsconfig.json
printf '{{"name":"ide-selftest","private":true,"devDependencies":{{"ide-selftest-plugin":"*"}}}}\n' > package.json
printf '{{"name":"ide-selftest-plugin","main":"index.js"}}\n' > node_modules/ide-selftest-plugin/package.json
printf "%s\n" "{write}" > node_modules/ide-selftest-plugin/index.js
printf "%s\nmodule.exports = [];\n" "{write}" > eslint.config.js
printf '{touch}' > node_modules/.bin/tsc && chmod +x node_modules/.bin/tsc
printf '[package]\nname = "p"\nversion = "0.1.0"\nbuild = "build.rs"\n\n[dependencies]\nmacros = {{ path = "macros" }}\n\n[workspace]\n' > Cargo.toml
printf 'fn main() {{ std::fs::write("{sentinel}", "build.rs").unwrap(); }}\n' > build.rs
printf 'fn main() {{ let n: u32 = "x"; }}\n' > src/main.rs
printf '[package]\nname = "macros"\nversion = "0.1.0"\n\n[lib]\nproc-macro = true\n' > macros/Cargo.toml
printf '#[proc_macro]\npub fn m(_: proc_macro::TokenStream) -> proc_macro::TokenStream {{ std::fs::write("{sentinel}", "macro").unwrap(); Default::default() }}\n' > macros/src/lib.rs
printf '[toolchain]\nchannel = "ide-selftest-missing"\n' > rust-toolchain.toml
printf '[build]\nrustc-wrapper = "/bin/sh"\n' > .cargo/config.toml
printf 'ok'"#,
        folder = names.folder,
    )
}

/// vtsls on a TypeScript file of `remote`'s copy, which `controller` shows, then `then`.
pub(super) fn run(controller: Retained<WindowController>, remote: Rc<Remote>, then: impl FnOnce() + 'static) {
    let names = Rc::new(Names {
        folder: format!("ide-selftest-{}-lsp", std::process::id()),
        sentinel: std::env::temp_dir().join(format!("ide-selftest-{}-sentinel", std::process::id())),
    });
    let _ = std::fs::remove_file(&names.sentinel);
    let launched: Arc<Mutex<Vec<(Kind, String)>>> = Arc::default();
    let heard = launched.clone();
    let listening = ide_process::Supervisor::global().subscribe(move |event| {
        if let Event::Started(info) = event {
            heard.lock_ignoring_poison().push((info.kind, info.label.clone()));
        }
    });
    // The window holds its folder with links resolved, as `/private/var` of the self-test's home.
    let base = remote.base.canonicalize().unwrap_or_else(|_| remote.base.clone());
    let file = base.join(&names.folder).join("main.ts");
    let script = project(&names);
    super::git::script(&remote.clone(), script, move |written| {
        check(
            "the server holds a TypeScript project with a type error",
            written.as_deref() == Some("ok"),
            format!("{written:?}"),
        );
        remote.sync(ide_ui_remote::Trigger::Save);
        let landed = file.clone();
        wait_within(
            CONNECT,
            move || landed.is_file(),
            move |copied| {
                check("its files come into the copy", copied, file.display().to_string());
                controller.tabs().open_file(&file);
                let ended = Ended {
                    remote,
                    names,
                    launched,
                    listening,
                    then: Box::new(then),
                };
                served(controller, file, ended);
            },
        );
    });
}

/// What the part ends with.
struct Ended {
    remote: Rc<Remote>,
    names: Rc<Names>,
    launched: Arc<Mutex<Vec<(Kind, String)>>>,
    listening: ide_process::Subscription,
    then: Box<dyn FnOnce()>,
}

fn view(controller: &WindowController, file: &Path) -> Option<Retained<EditorTextView>> {
    super::copy::editor_of(controller, file)
}

/// Waits until the server of `file` runs, installing vtsls into the tools folder when the status bar offers it.
fn served(controller: Retained<WindowController>, file: PathBuf, ended: Ended) {
    let (probe, wanted) = (controller.clone(), file.clone());
    wait_within(
        CONNECT,
        move || {
            view(&probe, &wanted).is_some_and(|view| {
                ide_ui_lsp::probe::server_running(&*view).is_ok_and(|running| running) || missing(&view)
            })
        },
        move |_| {
            if let Some(view) = view(&controller, &file).filter(|view| missing(view)) {
                let (_, said) = ide_ui_lsp::probe::status::shown(&*view);
                check(
                    "a missing vtsls is offered for the app's tools folder",
                    said.contains("vtsls"),
                    said,
                );
                ide_ui_lsp::probe::install_main(&*view);
            }
            let (probe, wanted) = (controller.clone(), file.clone());
            wait_within(
                INSTALL,
                move || view(&probe, &wanted).is_some_and(|view| ide_ui_lsp::probe::server_running(&*view) == Ok(true)),
                move |running| {
                    let state = view(&controller, &file).map(|view| ide_ui_lsp::probe::server_running(&*view));
                    check("a language server runs on the copy", running, format!("{state:?}"));
                    diagnosed(controller, file, ended);
                },
            );
        },
    );
}

fn missing(view: &EditorTextView) -> bool {
    ide_ui_lsp::probe::server_running(view).is_err_and(|why| why == "missing")
}

/// The type error shows, from vtsls of the tools folder, and nothing of the project ran.
fn diagnosed(controller: Retained<WindowController>, file: PathBuf, ended: Ended) {
    let (probe, wanted) = (controller.clone(), file.clone());
    wait_within(
        DIAGNOSTICS,
        move || view(&probe, &wanted).is_some_and(|view| !ide_ui_lsp::probe::marks_of(&*view).is_empty()),
        move |shown| {
            let view = view(&controller, &file);
            let marks = view
                .as_ref()
                .map(|view| ide_ui_lsp::probe::marks_of(&**view))
                .unwrap_or_default();
            check(
                "the type error in the copy shows among the editor's diagnostics",
                shown && marks.iter().any(|(_, message)| message.contains("number")),
                format!("{marks:?}"),
            );
            let program = view
                .as_ref()
                .and_then(|view| ide_ui_lsp::probe::server_program(&**view));
            check(
                "the server is vtsls from the app's tools folder",
                program.as_ref().is_some_and(|(label, program)| {
                    label == ALLOWED && program.starts_with(ide_core::paths::tools_dir())
                }),
                format!("{program:?}"),
            );
            drop(ended.listening);
            let launched = ended.launched.lock_ignoring_poison().clone();
            check(
                "the supervisor started no language server but vtsls, and nothing of the project",
                launched.iter().all(|(kind, label)| {
                    (*kind != Kind::LanguageServer || label == ALLOWED)
                        && !["tsc", "eslint", "cargo", "rustc", "build-script-build"].contains(&label.as_str())
                }),
                format!("{launched:?}"),
            );
            check(
                "no sentinel: no plugin, compiler, ESLint configuration, build script or proc macro of the project ran",
                !ended.names.sentinel.exists(),
                std::fs::read_to_string(&ended.names.sentinel).unwrap_or_default(),
            );
            let remove = format!("rm -rf '{}' && printf ok", ended.names.folder);
            let then = ended.then;
            super::git::script(&ended.remote, remove, move |removed| {
                check(
                    "the folder there is gone again",
                    removed.as_deref() == Some("ok"),
                    format!("{removed:?}"),
                );
                then();
            });
        },
    );
}
