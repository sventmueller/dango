//! The programs an extension starts, itself or as a language server: which one a name means, and the right it needs
//! (E551).

use std::path::{Path, PathBuf};

use ide_process::{order_env, tool};

use crate::error::Reason;
use crate::folder::Folder;
use crate::rights::Right;

/// Where programs are looked for.
pub(crate) struct Programs<'a> {
    /// The extension's own folder.
    pub(crate) folder: &'a Folder,
    /// The project, from which nothing starts (E16).
    pub(crate) workspace: &'a Path,
    /// The login shell's environment.
    pub(crate) env: &'a [(String, String)],
}

impl Programs<'_> {
    fn on_path(&self, name: &str) -> Option<PathBuf> {
        tool::which_outside(name, tool::var(self.env, "PATH"), self.workspace)
    }

    /// The program called `name` on the PATH, and the right it needs.
    pub(crate) fn which(&self, name: &str) -> Option<(PathBuf, Right)> {
        let plain = !name.is_empty() && !name.contains(['/', '\0']) && name != "." && name != "..";
        let path = plain.then(|| self.on_path(name)).flatten()?;
        Some((path, Right::Program(name.to_string())))
    }

    /// The file `program` means, a name, a path or a path in the extension's folder, and the right it needs.
    pub(crate) fn find(&self, program: &str) -> Result<(PathBuf, Right), Reason> {
        if !program.contains('/') {
            return self
                .which(program)
                .ok_or_else(|| Reason(format!("{program} is not on the PATH")));
        }
        let path = self.folder.root().join(program);
        if !tool::is_executable(&path) {
            return Err(Reason(format!("{} is no program", path.display())));
        }
        let real = std::fs::canonicalize(&path)?;
        // The file itself decides: a path out of the folder and back, or a link, is not the folder's.
        if real.starts_with(self.folder.root()) {
            return Ok((path, Right::OwnPrograms));
        }
        if tool::lies_in(&real, self.workspace) || tool::lies_in(&path, self.workspace) {
            return Err(Reason(format!(
                "{} lies in the project, from which nothing starts",
                path.display()
            )));
        }
        let name = path.file_name().and_then(|name| name.to_str()).map(str::to_string);
        let on_path = name.and_then(|name| Some((self.on_path(&name)?, name)));
        if let Some((found, name)) = on_path
            && std::fs::canonicalize(found).is_ok_and(|found| found == real)
        {
            return Ok((path, Right::Program(name)));
        }
        Ok((path, Right::Program(real.to_string_lossy().into_owned())))
    }
}

/// The login shell's environment as extensions see it and their programs get it: without what is named like a
/// credential.
pub(crate) fn environment(login: &[(String, String)]) -> Vec<(String, String)> {
    login
        .iter()
        .filter(|(name, _)| !order_env::is_secret(name))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::{scratch, script};
    use std::os::unix::fs::symlink;

    #[test]
    fn a_program_needs_the_right_for_where_it_really_is() {
        let dir = scratch("programs");
        for folder in ["bin", "work", "project", "else"] {
            std::fs::create_dir(dir.join(folder)).unwrap();
        }
        script(&dir.join("bin"), "tool", "true");
        script(&dir.join("work"), "own", "true");
        script(&dir.join("project"), "theirs", "true");
        script(&dir.join("else"), "tool", "true");
        symlink(dir.join("bin/tool"), dir.join("work/link")).unwrap();
        let folder = Folder::new(&dir.join("work")).unwrap();
        let path = format!("{}:{}", dir.join("project").display(), dir.join("bin").display());
        let env = [("PATH".to_string(), path)];
        let programs = Programs {
            folder: &folder,
            workspace: &dir.join("project"),
            env: &env,
        };
        let right = |program: &str| programs.find(program).map(|(_, right)| right);
        let absolute = |path: &str| dir.join(path).display().to_string();
        assert_eq!(right("tool"), Ok(Right::Program("tool".into())));
        assert_eq!(right(&absolute("bin/tool")), Ok(Right::Program("tool".into())));
        assert_eq!(right("./own"), Ok(Right::OwnPrograms));
        assert_eq!(right(&absolute("work/own")), Ok(Right::OwnPrograms));
        let other = Right::Program(absolute("else/tool"));
        assert_eq!(
            right(&absolute("else/tool")),
            Ok(other.clone()),
            "another file of that name"
        );
        assert_eq!(right("../else/tool"), Ok(other), "dots do not make it the folder's");
        assert_eq!(
            right("./link"),
            Ok(Right::Program(absolute("bin/tool"))),
            "nor does a link"
        );
        assert!(right("theirs").is_err() && right(&absolute("project/theirs")).is_err());
        assert!(right("missing").is_err() && right("./missing").is_err() && right("").is_err());
        assert_eq!(programs.which("../bin/tool"), None);
    }

    #[test]
    fn credentials_stay_out_of_the_environment() {
        let login = [("PATH", "/bin"), ("API_KEY", "x"), ("SSH_AUTH_SOCK", "x")].map(|(k, v)| (k.into(), v.into()));
        assert_eq!(environment(&login), [("PATH".to_string(), "/bin".to_string())]);
    }
}
