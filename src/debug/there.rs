//! The server of a remote workspace as its debugger reaches it (E216): scripts and the adapter's socket through the
//! workspace's master connection, paths through its copy.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use ide_remote::Connection;

/// The server of one remote workspace, as the workspace had it when a session started.
struct Server {
    connection: Arc<Connection>,
    paths: Arc<dyn ide_git::Server>,
    /// The copy's folder as the workspace names it.
    base: PathBuf,
    /// The same folder as the window names it, which may be with its links resolved, as `/private/var` for `/var`.
    root: PathBuf,
}

impl ide_dap::There for Server {
    fn there(&self, path: &Path) -> Option<PathBuf> {
        let path = match path.strip_prefix(&self.root) {
            Ok(rest) if self.root != self.base => self.base.join(rest),
            _ => path.to_path_buf(),
        };
        // Without the separator `join` leaves after the folder itself.
        Some(self.paths.there(&path)?.components().collect())
    }

    /// The file of the copy as the window names it, so that the editor's breakpoints and the paused line meet.
    fn here(&self, path: &Path) -> Option<PathBuf> {
        let here = self.paths.here(path)?;
        match here.strip_prefix(&self.base) {
            Ok(rest) if self.root != self.base => Some(self.root.join(rest)),
            _ => Some(here),
        }
    }

    fn shell(&self, script: &str) -> Command {
        self.connection.command(script)
    }

    fn dial(&self, socket: &str) -> Command {
        self.connection.forward().stdio_to(socket)
    }

    /// The self-test's tools folder there, from `IDE_REMOTE_TOOLS`, which also takes what Go and Delve write for
    /// themselves, so that a run against the test machine leaves nothing outside its folder (E218).
    fn tools(&self) -> Option<String> {
        #[cfg(feature = "selftest")]
        if let Some(tools) = std::env::var_os("IDE_REMOTE_TOOLS") {
            return Some(format!("'{}'", tools.to_string_lossy().replace('\'', r"'\''")));
        }
        None
    }
}

/// The server of the remote workspace whose copy `root` is; `None` for a folder of this Mac.
pub(crate) fn server_of(root: &Path) -> Option<Arc<dyn ide_dap::There>> {
    let remote = ide_ui_remote::remote_of(root)?;
    let same = |a: &Path, b: &Path| a == b || (a.canonicalize().ok().is_some_and(|a| b.canonicalize().ok() == Some(a)));
    let root = if same(root, &remote.base) {
        root.to_path_buf()
    } else {
        remote.base.clone()
    };
    Some(Arc::new(Server {
        connection: remote.connection(),
        paths: remote.mirror().git_server(),
        base: remote.base.clone(),
        root,
    }))
}

/// Whether the remote workspace whose copy `root` is may run programs on its server; `None` for a folder of this
/// Mac.
pub(crate) fn runs_there(root: &Path) -> Option<bool> {
    ide_ui_remote::remote_of(root).map(|remote| remote.mirror().runs_there() == Some(true))
}

#[cfg(test)]
mod tests {
    use ide_dap::There;
    use ide_remote::Target;

    use super::*;

    /// The paths of a copy at `/Caches/k/app` whose folder there is `/srv/app`.
    struct Paths;

    impl ide_git::Server for Paths {
        fn there(&self, path: &Path) -> Option<PathBuf> {
            Some(Path::new("/srv/app/").join(path.strip_prefix("/Caches/k/app").ok()?))
        }

        fn here(&self, path: &Path) -> Option<PathBuf> {
            Some(Path::new("/Caches/k/app").join(path.strip_prefix("/srv/app").ok()?))
        }

        fn run(&self, _job: &ide_git::Job<'_>) -> std::io::Result<ide_git::Ran> {
            Err(std::io::Error::other("no jobs"))
        }

        fn changed(&self) {}
    }

    fn server(root: &str) -> Server {
        let target = Target {
            host: "server.invalid".into(),
            port: None,
            user: Some("dev".into()),
            folder: "/srv/app".into(),
        };
        Server {
            connection: Connection::with_options(
                target,
                PathBuf::from("/tmp/ide-test-socket"),
                Vec::new(),
                Vec::new(),
                None,
            ),
            paths: Arc::new(Paths),
            base: PathBuf::from("/Caches/k/app"),
            root: PathBuf::from(root),
        }
    }

    #[test]
    fn paths_of_the_copy_as_the_window_names_them_map_to_the_folder_there_and_back() {
        let server = server("/private/Caches/k/app");
        assert_eq!(
            server.there(Path::new("/private/Caches/k/app/cmd/main.go")),
            Some(PathBuf::from("/srv/app/cmd/main.go"))
        );
        assert_eq!(
            server.there(Path::new("/private/Caches/k/app")),
            Some(PathBuf::from("/srv/app"))
        );
        assert_eq!(
            server.there(Path::new("/Caches/k/app/cmd/main.go")),
            Some(PathBuf::from("/srv/app/cmd/main.go"))
        );
        assert_eq!(server.there(Path::new("/elsewhere/main.go")), None);
        assert_eq!(
            server.here(Path::new("/srv/app/cmd/main.go")),
            Some(PathBuf::from("/private/Caches/k/app/cmd/main.go"))
        );
        assert_eq!(server.here(Path::new("/opt/go/src/fmt/print.go")), None);
    }

    #[test]
    fn a_window_that_names_the_copy_as_the_workspace_does_keeps_its_paths() {
        let server = server("/Caches/k/app");
        assert_eq!(
            server.there(Path::new("/Caches/k/app/main.go")),
            Some(PathBuf::from("/srv/app/main.go"))
        );
        assert_eq!(
            server.here(Path::new("/srv/app/main.go")),
            Some(PathBuf::from("/Caches/k/app/main.go"))
        );
    }

    #[test]
    fn scripts_and_the_adapters_socket_go_through_the_master_connection() {
        let server = server("/Caches/k/app");
        let words = |command: &Command| -> Vec<String> {
            command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        };
        let shell = server.shell("dlv version");
        assert_eq!(shell.get_program(), ide_remote::SSH);
        let args = words(&shell);
        assert!(args.iter().any(|arg| arg.contains("/tmp/ide-test-socket")), "{args:?}");
        assert!(args.contains(&"dev@server.invalid".to_string()), "{args:?}");
        // The script goes as base64 of `dlv version`, so no shell on the way reads it.
        assert!(
            args.last().is_some_and(|last| last.contains("ZGx2IHZlcnNpb24=")),
            "{args:?}"
        );

        let dial = server.dial("/tmp/dlv.sock");
        assert_eq!(dial.get_program(), ide_remote::SSH);
        let args = words(&dial);
        let at = args.iter().position(|arg| arg == "-W").unwrap();
        assert_eq!(args[at + 1], "/tmp/dlv.sock");
        assert_eq!(args.last().map(String::as_str), Some("dev@server.invalid"));
        if std::env::var_os("IDE_REMOTE_TOOLS").is_none() {
            assert_eq!(server.tools(), None);
        }
    }

    #[test]
    fn only_a_remote_workspaces_copy_has_a_server_which_runs_nothing_before_the_users_yes() {
        let dir = ide_core::testing::scratch("debug-there-server");
        let workspace = crate::remote::testing::Workspace::new(&dir, "/srv/app");
        let base = workspace.remote.base.clone();
        let server = server_of(&base).expect("the copy's server");
        assert_eq!(
            server.there(&base.join("main.go")),
            None,
            "the copy does not know the folder there yet"
        );
        assert!(server_of(&base.join("cmd")).is_some());
        assert!(server_of(&dir.join("elsewhere")).is_none());
        assert_eq!(runs_there(&base), Some(false));
        assert_eq!(runs_there(&dir.join("elsewhere")), None);
    }
}
