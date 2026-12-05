//! Folders the supervisor starts nothing in but the programs their fence lets through (E215): a remote workspace's
//! folder on this Mac, where only ssh and the stand-ins of its agents may run, and the language servers the app chose
//! for its copy (E213).

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::repair::Locked;

use super::{Kind, Supervisor};

/// The fenced folders of a supervisor, and the language servers that may start in a fenced one.
#[derive(Debug, Default)]
pub(super) struct Fences(Vec<Fence>, Vec<Servers>);

/// The language servers that may start in a fenced folder: exactly these programs, started as a language server.
#[derive(Debug)]
struct Servers {
    folder: PathBuf,
    programs: Vec<PathBuf>,
}

#[derive(Debug)]
struct Fence {
    folder: PathBuf,
    /// The programs started there anyway: each such program itself, or any program directly in such a folder.
    through: Vec<PathBuf>,
}

impl Fences {
    /// Puts `fence` in place of the one of its folder in a single step, so that a panic never leaves the folder
    /// unfenced in between.
    fn set(&mut self, fence: Fence) {
        match self.0.iter_mut().find(|known| known.folder == fence.folder) {
            Some(known) => *known = fence,
            None => self.0.push(fence),
        }
    }

    /// Why `command`, started as `kind`, may not start: its working folder is in a fenced one that does not let its
    /// program through.
    pub(super) fn refusal(&self, command: &Command, kind: Kind) -> Option<io::Error> {
        let cwd = command.get_current_dir()?;
        let program = Path::new(command.get_program());
        let fence = self.0.iter().find(|fence| cwd.starts_with(&fence.folder))?;
        let through = fence
            .through
            .iter()
            .any(|allowed| program == allowed || program.parent() == Some(allowed.as_path()));
        let server = kind == Kind::LanguageServer
            && self
                .1
                .iter()
                .filter(|servers| servers.folder == fence.folder)
                .flat_map(|servers| &servers.programs)
                .any(|allowed| program == allowed);
        (!through && !server).then(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} does not start in {}: a remote workspace runs nothing on this Mac",
                    program.display(),
                    fence.folder.display()
                ),
            )
        })
    }
}

impl Supervisor {
    /// Refuses from now on to start a program whose working folder is `folder` or below it, except those `through`
    /// names, as a program or as the folder it is in; another call for `folder` replaces the list.
    pub fn fence(&self, folder: &Path, through: &[PathBuf]) {
        let fence = Fence {
            folder: folder.to_path_buf(),
            through: through.to_vec(),
        };
        let (lock, _) = &*self.register;
        lock.locked().fences.set(fence);
    }

    /// Lets the language server `program` start in the fenced `folder` from now on, as [`Kind::LanguageServer`] and by
    /// exactly that path, beside those let through before, such as a server of the app's tools folder on a remote
    /// workspace's copy (E213). It outlasts `fence` and `unfence` of the folder; `stop_servers` takes it back.
    pub fn let_server_through(&self, folder: &Path, program: &Path) {
        let (lock, _) = &*self.register;
        let servers = &mut lock.locked().fences.1;
        match servers.iter_mut().find(|servers| servers.folder == folder) {
            Some(servers) if servers.programs.iter().any(|known| known == program) => {}
            Some(servers) => servers.programs.push(program.to_path_buf()),
            None => servers.push(Servers {
                folder: folder.to_path_buf(),
                programs: vec![program.to_path_buf()],
            }),
        }
    }

    /// Lets no language server through the fence of `folder` any more.
    pub fn stop_servers(&self, folder: &Path) {
        let (lock, _) = &*self.register;
        lock.locked().fences.1.retain(|servers| servers.folder != folder);
    }

    /// Starts programs in `folder` again as anywhere else.
    pub fn unfence(&self, folder: &Path) {
        let (lock, _) = &*self.register;
        lock.locked().fences.0.retain(|fence| fence.folder != folder);
    }

    /// Whether `folder` lies in a fenced folder, also where one of them is named with its links resolved.
    pub fn is_fenced(&self, folder: &Path) -> bool {
        let (lock, _) = &*self.register;
        let fenced: Vec<PathBuf> = lock
            .locked()
            .fences
            .0
            .iter()
            .map(|fence| fence.folder.clone())
            .collect();
        let real = folder.canonicalize().ok();
        fenced.iter().any(|fence| {
            folder.starts_with(fence)
                || real.as_deref().is_some_and(|real| {
                    real.starts_with(fence) || fence.canonicalize().is_ok_and(|fence| real.starts_with(fence))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;
    use std::time::Duration;

    use super::*;
    use crate::Kind;

    fn command(program: &str, cwd: &Path) -> Command {
        let mut command = Command::new(program);
        command.arg("-c").arg("exit 0").current_dir(cwd).stdin(Stdio::null());
        command
    }

    #[test]
    fn a_fenced_folder_starts_only_what_its_fence_lets_through() {
        let supervisor = Supervisor::new();
        let base = std::env::temp_dir().join(format!("ide-fence-{}", std::process::id()));
        let inside = base.join("project/src");
        std::fs::create_dir_all(&inside).unwrap();
        let bin = PathBuf::from("/bin");
        supervisor.fence(&base.join("project"), &[PathBuf::from("/usr/bin/true"), bin]);
        assert!(supervisor.is_fenced(&inside));
        let real = inside.canonicalize().unwrap();
        assert!(
            supervisor.is_fenced(&real),
            "{}: also with its links resolved",
            real.display()
        );
        assert!(!supervisor.is_fenced(&base));
        let refused = supervisor.spawn(command("/usr/bin/env", &inside), Kind::Tool, "env");
        assert_eq!(
            refused.err().map(|error| error.kind()),
            Some(io::ErrorKind::PermissionDenied),
            "a program of this Mac in the folder"
        );
        assert!(
            supervisor.spawn(command("sh", &inside), Kind::Tool, "sh").is_err(),
            "a bare name is no program the fence names"
        );
        for allowed in ["/bin/sh", "/usr/bin/true"] {
            let spawned = supervisor
                .spawn(command(allowed, &inside), Kind::Tool, allowed)
                .unwrap();
            assert!(supervisor.wait(spawned.id, Duration::from_secs(10)).is_some());
        }
        let beside = supervisor
            .spawn(command("/usr/bin/env", &base), Kind::Tool, "env")
            .unwrap();
        assert!(supervisor.wait(beside.id, Duration::from_secs(10)).is_some());
        supervisor.unfence(&base.join("project"));
        assert!(!supervisor.is_fenced(&inside));
        let again = supervisor
            .spawn(command("/usr/bin/env", &inside), Kind::Tool, "env")
            .unwrap();
        assert!(supervisor.wait(again.id, Duration::from_secs(10)).is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_fenced_folder_starts_only_the_language_servers_let_through() {
        let supervisor = Supervisor::new();
        let base = std::env::temp_dir().join(format!("ide-fence-servers-{}", std::process::id()));
        let copy = base.join("copy");
        let servers = base.join("tools/bin");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::create_dir_all(&servers).unwrap();
        let server = servers.join("server");
        std::fs::write(&server, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&server, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let program = server.display().to_string();
        let refused = |kind: Kind| {
            supervisor
                .spawn(command(&program, &copy), kind, "server")
                .err()
                .map(|error| error.kind())
        };
        supervisor.fence(&copy, &[]);
        assert_eq!(refused(Kind::LanguageServer), Some(io::ErrorKind::PermissionDenied));
        supervisor.let_server_through(&copy, &server);
        supervisor.let_server_through(&copy, &server);
        supervisor.fence(&copy, &[PathBuf::from("/usr/bin/ssh")]);
        assert_eq!(
            refused(Kind::Tool),
            Some(io::ErrorKind::PermissionDenied),
            "the same program as a tool"
        );
        let spawned = supervisor
            .spawn(command(&program, &copy), Kind::LanguageServer, "server")
            .unwrap();
        assert!(supervisor.wait(spawned.id, Duration::from_secs(10)).is_some());
        let beside = servers.join("other");
        std::fs::copy(&server, &beside).unwrap();
        assert!(
            supervisor
                .spawn(
                    command(&beside.display().to_string(), &copy),
                    Kind::LanguageServer,
                    "other"
                )
                .is_err(),
            "another program in the same folder"
        );
        supervisor.stop_servers(&copy);
        assert_eq!(refused(Kind::LanguageServer), Some(io::ErrorKind::PermissionDenied));
        let _ = std::fs::remove_dir_all(&base);
    }
}
