//! Finding a debug adapter on the server: Delve, lldb-dap and debugpy as the user installed them there, js-debug in
//! the tools folder there, where the app puts the pinned release it checked on this Mac.

use std::io::{self, Read};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_net::Cancel;
use ide_process::tool::Output;
use ide_process::{Ending, Kind};

use super::LOOK_TIMEOUT;
use crate::adapter::{Adapter, AdapterKind, Transport};
use crate::discover::{Adapters, Install, Missing};
use crate::js_debug::{JS_DEBUG, js_debug_server};
use crate::prepare::StartError;
use crate::there::scripts::{self, Launch, quote};
use crate::there::{There, value, values};

/// How long copying js-debug to the server may take.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// What a look found there: the adapter's words, and the Python it needs.
#[derive(Debug)]
pub(super) struct Found {
    pub(super) adapter: Adapter,
    pub(super) python: Option<String>,
}

impl Adapters {
    /// The adapter of `kind` for the copy at `root`, on the server `there`, ready to start; js-debug is copied there
    /// from the tools folder of this Mac first when the tools folder there lacks it. Blocks while it looks, so call
    /// it off the main thread. The caller has decided that the workspace may run programs there.
    pub(super) fn find_there(
        &self,
        kind: AdapterKind,
        root: &Path,
        there: &Arc<dyn There>,
        cancel: &Cancel,
    ) -> Result<Found, StartError> {
        let folder = folder(there.as_ref(), root)?;
        let tools = there.tools();
        let look = |script: &str| -> Result<Vec<(String, String)>, StartError> {
            let mut full = scripts::prelude(tools.as_deref());
            full.push_str(&format!("cd {} 2>/dev/null\n", quote(&folder)));
            full.push_str(script);
            let output = super::run(self, there.as_ref(), &full, LOOK_TIMEOUT, Some(cancel), &mut |_| {})
                .map_err(|error| StartError::Io(error.into()))?;
            let found = values(&output.stdout);
            // Every look prints a value even when it finds nothing, so none at all means that it did not run.
            if found.is_empty() {
                return Err(StartError::Io(not_looked(&output)));
            }
            Ok(found)
        };
        let (launch, label, python) = match kind {
            AdapterKind::Go => {
                let found = look(scripts::FIND_DELVE)?;
                let dlv =
                    value(&found, "dlv").ok_or_else(|| there_lacks(missing_delve(value(&found, "go").is_none())))?;
                let words = vec![quote(dlv), "dap".into(), "--listen=unix:\"$S/s\"".into()];
                (Launch { words, listens: true }, "Delve".to_string(), None)
            }
            AdapterKind::JsDebug => {
                let found = look(&scripts::find_js_debug())?;
                let node = value(&found, "node").ok_or_else(|| there_lacks(missing_js_debug(Some("node"))))?;
                let server = match value(&found, "server") {
                    Some(server) => server.to_string(),
                    None => self.upload_js_debug(there.as_ref(), cancel)?,
                };
                let words = vec![quote(node), quote(&server), "\"$S/s\"".into()];
                (
                    Launch { words, listens: true },
                    format!("js-debug {}", JS_DEBUG.version),
                    None,
                )
            }
            AdapterKind::Lldb => {
                let found = look(scripts::FIND_LLDB)?;
                let lldb = value(&found, "lldb").ok_or_else(|| there_lacks(missing_lldb()))?;
                let label = Path::new(lldb)
                    .file_name()
                    .map_or_else(|| "lldb-dap".to_string(), |n| n.to_string_lossy().into_owned());
                (
                    Launch {
                        words: vec![quote(lldb)],
                        listens: false,
                    },
                    label,
                    None,
                )
            }
            AdapterKind::Python => {
                let found = look(scripts::FIND_PYTHON)?;
                let python = value(&found, "python").ok_or_else(|| there_lacks(missing_debugpy(None)))?;
                if value(&found, "debugpy").is_none() {
                    return Err(there_lacks(missing_debugpy(Some(python))));
                }
                let words = vec![quote(python), "-m".into(), "debugpy.adapter".into()];
                (
                    Launch { words, listens: false },
                    "debugpy".to_string(),
                    Some(python.to_string()),
                )
            }
            #[cfg(any(test, feature = "testing"))]
            AdapterKind::Fake => {
                let words = vec!["\"$IDE_DAP_FAKE\"".to_string()];
                (Launch { words, listens: false }, "fake".to_string(), None)
            }
        };
        let script = scripts::adapter(tools.as_deref(), &folder, &launch);
        let adapter = Adapter {
            kind,
            label,
            transport: Transport::There {
                command: there.shell(&script),
                listens: launch.listens,
            },
            record: None,
            there: Some(there.clone()),
        };
        Ok(Found { adapter, python })
    }

    /// Copies the pinned js-debug of this Mac's tools folder into the tools folder there and returns its server
    /// there; without it on this Mac the app offers to install it here first.
    fn upload_js_debug(&self, there: &dyn There, cancel: &Cancel) -> Result<String, StartError> {
        let local = js_debug_server(self.tools());
        if !local.is_file() {
            // Installed on this Mac first, after the user agreed, then copied.
            return Err(StartError::Missing(missing_js_debug(None)));
        }
        let failed = StartError::Io;
        let mut tar = Command::new("/usr/bin/tar");
        tar.args(["-czf", "-", "-C"])
            .arg(self.tools())
            .arg(format!("js-debug-{}", JS_DEBUG.version))
            .env_clear()
            .env("COPYFILE_DISABLE", "1")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let script = scripts::unpack_js_debug(there.tools().as_deref());
        let output = self.piped(tar, there.shell(&script), cancel).map_err(failed)?;
        let found = values(&output);
        value(&found, "server")
            .map(str::to_string)
            .ok_or_else(|| failed(io::Error::other("the server did not unpack js-debug")))
    }

    /// Runs `from` on this Mac into the standard input of `into`, which runs there, and returns what `into` printed.
    fn piped(&self, from: Command, into: Command, cancel: &Cancel) -> io::Result<String> {
        let supervisor = self.supervisor();
        let source = supervisor.spawn_awaited(from, Kind::Tool, "tar")?;
        let sink = match supervisor.spawn_awaited(into, Kind::Tool, "ssh") {
            Ok(sink) => sink,
            Err(error) => {
                supervisor.stop(source.id, Duration::ZERO);
                supervisor.release(source.id);
                return Err(error);
            }
        };
        let (Some(mut bytes), Some(mut input), Some(mut output)) = (source.stdout, sink.stdin, sink.stdout) else {
            return Err(io::Error::other("the pipes are missing"));
        };
        let copying = std::thread::Builder::new()
            .name("dap-upload".into())
            .spawn(move || io::copy(&mut bytes, &mut input));
        let reading = std::thread::Builder::new()
            .name("dap-upload-answer".into())
            .spawn(move || {
                let mut text = String::new();
                output.read_to_string(&mut text).map(|_| text)
            });
        let (copying, reading) = match (copying, reading) {
            (Ok(copying), Ok(reading)) => (copying, reading),
            (Err(error), _) | (_, Err(error)) => {
                supervisor.stop(sink.id, Duration::ZERO);
                supervisor.stop(source.id, Duration::ZERO);
                supervisor.release(sink.id);
                supervisor.release(source.id);
                return Err(error);
            }
        };
        let deadline = Instant::now() + UPLOAD_TIMEOUT;
        let ending = loop {
            if let Some(ending) = supervisor.wait(sink.id, Duration::from_millis(200)) {
                break ending;
            }
            if cancel.is_cancelled() || Instant::now() >= deadline {
                supervisor.stop(sink.id, Duration::ZERO);
                supervisor.stop(source.id, Duration::ZERO);
                let _ = supervisor.wait(sink.id, Duration::from_secs(5));
                supervisor.release(source.id);
                return Err(io::Error::new(io::ErrorKind::TimedOut, "copying js-debug stopped"));
            }
        };
        let _ = supervisor.wait(source.id, Duration::from_secs(5));
        supervisor.release(source.id);
        let ended = |_| io::Error::other("a thread that copied js-debug ended early");
        if ending != Ending::Code(0) {
            // A broken pipe only says that the other side stopped first.
            if copying.is_finished()
                && let Err(error) = copying.join().map_err(ended)?
                && error.kind() != io::ErrorKind::BrokenPipe
            {
                return Err(error);
            }
            return Err(io::Error::other(format!(
                "unpacking js-debug there ended with {ending:?}"
            )));
        }
        reading.join().map_err(ended)?
    }
}

/// Why a look printed nothing: what the connection said, or how it ended.
fn not_looked(output: &Output) -> io::Error {
    let said = output.stderr.trim();
    if said.is_empty() {
        io::Error::other(format!("the look on the server ended with {:?}", output.ending))
    } else {
        io::Error::other(said.to_string())
    }
}

/// The folder there of the copy at `root`, once the connection knows it.
pub(super) fn folder(there: &dyn There, root: &Path) -> Result<String, StartError> {
    there
        .there(root)
        .map(|folder| clean(&folder).to_string_lossy().into_owned())
        .ok_or_else(|| StartError::Io(io::Error::other("the folder on the server is not known yet")))
}

/// `path` without a separator at its end or doubled, as `join` with an empty path leaves one.
pub(super) fn clean(path: &Path) -> std::path::PathBuf {
    path.components().collect()
}

/// A missing adapter there, as the start says it.
fn there_lacks(missing: Missing) -> StartError {
    StartError::MissingThere(missing)
}

fn missing_delve(no_go: bool) -> Missing {
    Missing {
        kind: AdapterKind::Go,
        program: "dlv",
        needs: no_go.then_some("go"),
        install: None,
        command: Some("go install github.com/go-delve/delve/cmd/dlv@latest".into()),
    }
}

fn missing_js_debug(needs: Option<&'static str>) -> Missing {
    Missing {
        kind: AdapterKind::JsDebug,
        program: "js-debug",
        needs,
        install: needs.is_none().then_some(Install::JsDebug),
        command: None,
    }
}

fn missing_lldb() -> Missing {
    Missing {
        kind: AdapterKind::Lldb,
        program: "lldb-dap",
        needs: None,
        install: None,
        command: Some("apt install lldb".into()),
    }
}

fn missing_debugpy(python: Option<&str>) -> Missing {
    Missing {
        kind: AdapterKind::Python,
        program: "debugpy",
        needs: python.is_none().then_some("python3"),
        install: None,
        command: python.map(|python| format!("{} -m pip install debugpy", quote(python))),
    }
}
