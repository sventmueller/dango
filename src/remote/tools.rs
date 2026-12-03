//! What a remote workspace's tools need of the app (E216, stage 6): a page a dev server or container serves on the
//! server's loopback opens in the window's browser tab through a port forwarded to this Mac's 127.0.0.1.

use std::ffi::OsString;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_project::prettier::Outcome;

use objc2::{MainThreadMarker, MainThreadOnly};
use splat_i18n::tf;

use crate::context::AppContext;
use crate::window::WindowController;

/// The user let the remote workspace `base` run programs on its server, or that became known: its tests, containers
/// and CI look again.
pub(super) fn runs_there_changed(cx: &Rc<AppContext>, base: &Path) {
    crate::tests_panel::trust_changed(cx, base);
    crate::containers_panel::trust_changed(cx, base);
    crate::ci_panel::trust_changed(cx, base);
}

/// Opens `url` in the browser tab of `controller`'s window; in a remote workspace, an address of the server's own
/// loopback, such as `http://localhost:5173`, goes through a forwarded port, since the page is served there.
pub(crate) fn open_page(controller: &WindowController, url: &str) {
    let Some(remote) = crate::window::remote_of(controller) else {
        crate::browser::open_tab(controller, Some(url));
        return;
    };
    let Some((scheme, port, rest)) = loopback(url) else {
        crate::browser::open_tab(controller, Some(url));
        return;
    };
    let window = dispatch2::MainThreadBound::new(objc2::rc::Weak::from(controller), controller.mtm());
    let url = url.to_string();
    remote.forward(port, move |forwarded| {
        let Some(controller) = MainThreadMarker::new().and_then(|mtm| window.get(mtm).load()) else {
            return;
        };
        match forwarded {
            Ok(local) => crate::browser::open_tab(&controller, Some(&format!("{scheme}://127.0.0.1:{local}{rest}"))),
            Err(why) => ide_ui_common::alert::warn(
                controller.mtm(),
                &tf("{} lässt sich nicht weiterleiten", &[&url]),
                &why.0,
            ),
        }
    });
}

/// Prettier on the server of the remote workspace whose copy `root` is, once the user let it run programs there; it
/// runs there with the project's own Prettier and configuration, which never run on this Mac (E216).
pub(crate) fn prettier_there(root: &Path) -> Option<Arc<dyn ide_ui_lsp::FormatThere>> {
    match ide_ui_remote::git_place(root) {
        ide_git::Where::There(server) => Some(Arc::new(Prettier {
            server,
            root: root.to_path_buf(),
        })),
        ide_git::Where::Here | ide_git::Where::Waits => None,
    }
}

/// Prettier through the jobs of a remote workspace's server.
struct Prettier {
    server: Arc<dyn ide_git::Server>,
    root: std::path::PathBuf,
}

impl ide_ui_lsp::FormatThere for Prettier {
    fn format(&self, file: &Path, text: &str, limit: Duration) -> Outcome {
        let (Some(root), Some(there)) = (self.server.there(&self.root), self.server.there(file)) else {
            return Outcome::Failed("the file is not in the workspace's copy".into());
        };
        let args: Vec<OsString> = vec![
            "-c".into(),
            ide_project::prettier::THERE.into(),
            "sh".into(),
            root.clone().into(),
            there.into(),
        ];
        let job = ide_git::Job {
            dir: &root,
            program: "/bin/sh",
            args: &args,
            env: &[],
            input: Some(text.as_bytes()),
            limit: Some(limit),
            cancel: None,
            long: false,
            trace: false,
            forward_agent: false,
        };
        match self.server.run(&job) {
            Ok(ran) => ide_project::prettier::outcome(Some(ran.code), ran.stdout, &ran.stderr),
            Err(error) => Outcome::Failed(error.to_string()),
        }
    }
}

/// The scheme, port and what follows the port of `url` when it names the loopback or every address of the machine it
/// runs on.
fn loopback(url: &str) -> Option<(&'static str, u16, String)> {
    let (scheme, rest) = match url.split_once("://")? {
        ("http", rest) => ("http", rest),
        ("https", rest) => ("https", rest),
        _ => return None,
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (host, port) = authority.rsplit_once(':')?;
    let local = matches!(
        host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]" | "[::]"
    );
    let port = port.parse().ok().filter(|port| *port > 0)?;
    local.then(|| (scheme, port, tail.to_string()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use ide_core::LockIgnoringPoison;
    use ide_ui_lsp::FormatThere;

    use super::*;

    /// A server whose folder `/srv/app` the copy `/copy` stands for; it answers each job with `answer`.
    struct Server {
        answer: fn() -> std::io::Result<ide_git::Ran>,
        jobs: Mutex<Vec<Seen>>,
    }

    /// A job as the server got it.
    struct Seen {
        dir: PathBuf,
        program: String,
        args: Vec<OsString>,
        input: Option<Vec<u8>>,
        limit: Option<Duration>,
    }

    impl ide_git::Server for Server {
        fn there(&self, path: &Path) -> Option<PathBuf> {
            let rest = path.strip_prefix("/copy").ok()?;
            // As the real copy answers: its own folder without a trailing slash, which `join("")` would add.
            Some(if rest.as_os_str().is_empty() {
                PathBuf::from("/srv/app")
            } else {
                Path::new("/srv/app").join(rest)
            })
        }

        fn here(&self, path: &Path) -> Option<PathBuf> {
            Some(Path::new("/copy").join(path.strip_prefix("/srv/app").ok()?))
        }

        fn run(&self, job: &ide_git::Job<'_>) -> std::io::Result<ide_git::Ran> {
            self.jobs.lock_ignoring_poison().push(Seen {
                dir: job.dir.to_path_buf(),
                program: job.program.to_string(),
                args: job.args.to_vec(),
                input: job.input.map(<[u8]>::to_vec),
                limit: job.limit,
            });
            (self.answer)()
        }

        fn changed(&self) {}
    }

    fn bench(answer: fn() -> std::io::Result<ide_git::Ran>) -> (Prettier, Arc<Server>) {
        let server = Arc::new(Server {
            answer,
            jobs: Mutex::new(Vec::new()),
        });
        let prettier = Prettier {
            server: server.clone(),
            root: PathBuf::from("/copy"),
        };
        (prettier, server)
    }

    fn ran(code: i32, stdout: &str, stderr: &str) -> std::io::Result<ide_git::Ran> {
        Ok(ide_git::Ran {
            code,
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
            trace: None,
        })
    }

    #[test]
    fn prettier_there_formats_the_file_there_with_the_text_of_the_editor() {
        let (prettier, server) = bench(|| ran(0, "let a = 1;\n", ""));
        let limit = Duration::from_secs(5);
        let outcome = prettier.format(Path::new("/copy/src/a.ts"), "let a=1", limit);
        assert_eq!(outcome, Outcome::Formatted("let a = 1;\n".into()));
        let jobs = server.jobs.lock_ignoring_poison();
        let seen = &jobs[0];
        assert_eq!(seen.dir, Path::new("/srv/app"));
        assert_eq!(seen.program, "/bin/sh");
        let args: Vec<&str> = seen.args.iter().map(|arg| arg.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "-c",
                ide_project::prettier::THERE,
                "sh",
                "/srv/app",
                "/srv/app/src/a.ts"
            ]
        );
        assert_eq!(seen.input.as_deref(), Some(&b"let a=1"[..]));
        assert_eq!(seen.limit, Some(limit));
    }

    #[test]
    fn prettier_there_fails_with_its_message_its_servers_error_or_outside_the_copy() {
        let limit = Duration::from_secs(5);
        let (prettier, _) = bench(|| ran(127, "", "[error] Prettier is not installed on the server\n"));
        assert_eq!(
            prettier.format(Path::new("/copy/a.ts"), "", limit),
            Outcome::Failed("[error] Prettier is not installed on the server".into())
        );
        let (prettier, _) = bench(|| Err(std::io::Error::other("the connection is closed")));
        assert_eq!(
            prettier.format(Path::new("/copy/a.ts"), "", limit),
            Outcome::Failed("the connection is closed".into())
        );
        let (prettier, server) = bench(|| ran(0, "", ""));
        assert_eq!(
            prettier.format(Path::new("/elsewhere/a.ts"), "", limit),
            Outcome::Failed("the file is not in the workspace's copy".into())
        );
        assert!(server.jobs.lock_ignoring_poison().is_empty());
    }

    #[test]
    fn prettier_runs_there_only_for_a_copy_whose_user_let_it_run_programs_there() {
        let dir = ide_core::testing::scratch("remote-prettier-there");
        let workspace = crate::remote::testing::Workspace::new(&dir, "/srv/app");
        assert!(
            prettier_there(&workspace.remote.base).is_none(),
            "nothing runs there before the user's yes"
        );
        assert!(
            prettier_there(&dir.join("elsewhere")).is_none(),
            "a folder of this Mac formats here"
        );
    }

    #[test]
    fn only_a_loopback_address_with_its_port_goes_through_a_forward() {
        assert_eq!(loopback("http://localhost:5173/"), Some(("http", 5173, "/".into())));
        assert_eq!(
            loopback("http://0.0.0.0:8080/app?x=1"),
            Some(("http", 8080, "/app?x=1".into()))
        );
        assert_eq!(loopback("http://[::1]:3000"), Some(("http", 3000, String::new())));
        assert_eq!(
            loopback("https://127.0.0.1:8443#top"),
            Some(("https", 8443, "#top".into()))
        );
        assert_eq!(loopback("http://example.com:8080/"), None);
        assert_eq!(loopback("http://localhost/"), None);
        assert_eq!(loopback("http://localhost:0/"), None);
        assert_eq!(loopback("file:///tmp/a.html"), None);
    }
}
