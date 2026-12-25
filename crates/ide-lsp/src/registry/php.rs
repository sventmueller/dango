//! The server of PHP: Intelephense, which the app installs after the user accepted its license, or the free Phpactor,
//! which runs on an installed PHP (E556).

use std::path::Path;

use ide_process::tool;

use super::{Launch, NotFound, Registry, Source};
use crate::choices::{INTELEPHENSE, PhpServer};
use crate::language::Language;

pub(super) const PHPACTOR: &str = "phpactor";

/// Where Phpactor lies in the home folder when its documented installation or Composer put it there.
const PHPACTOR_DIRS: &[&str] = &[".local/bin", ".composer/vendor/bin", ".config/composer/vendor/bin"];

/// The installation Phpactor's documentation names.
const INSTALL_PHPACTOR: &str = "mkdir -p ~/.local/bin && curl -Lo ~/.local/bin/phpactor https://github.com/phpactor/phpactor/releases/latest/download/phpactor.phar && chmod +x ~/.local/bin/phpactor";

impl Registry {
    /// The server of PHP that `choice` names for the project at `root`, which lies in a trusted folder.
    pub fn php(&self, choice: &PhpServer, root: &Path) -> Result<Launch, NotFound> {
        match choice {
            PhpServer::Intelephense => match self.intelephense_on_path() {
                Some(found) => Ok(found),
                None => self.our_intelephense(root),
            },
            PhpServer::Phpactor => self.phpactor(),
            PhpServer::Automatic | PhpServer::Other(_) => {
                if let Some(found) = self.intelephense_on_path() {
                    return Ok(found);
                }
                let phpactor = self.phpactor();
                if let Ok(found) = &phpactor
                    && tool::which(PHPACTOR, self.path()).as_ref() == Some(&found.program)
                {
                    return phpactor;
                }
                self.our_intelephense(root)
                    .or_else(|missing| phpactor.map_err(|_| missing))
            }
        }
    }

    fn intelephense_on_path(&self) -> Option<Launch> {
        let program = tool::which(INTELEPHENSE, self.path())?;
        Some(Registry::launch(Language::Php, program, &["--stdio"], Source::Path))
    }

    fn our_intelephense(&self, root: &Path) -> Result<Launch, NotFound> {
        let tool = ide_tools::Tool::Intelephense;
        self.ours(&Language::Php, tool, (INTELEPHENSE, &["--stdio"]), root)
    }

    fn phpactor(&self) -> Result<Launch, NotFound> {
        let missing = NotFound::new(&Language::Php, PHPACTOR, None);
        if tool::which("php", self.path()).is_none() {
            return Err(NotFound {
                missing: Some("php"),
                hint: Some("brew install php"),
                ..missing
            });
        }
        let home = self.home();
        let program = tool::which(PHPACTOR, self.path()).or_else(|| {
            PHPACTOR_DIRS
                .iter()
                .map(|dir| home.join(dir).join(PHPACTOR))
                .find(|program| tool::is_executable(program))
        });
        match program {
            Some(program) => Ok(Registry::launch(
                Language::Php,
                program,
                &["language-server"],
                Source::Path,
            )),
            None => Err(NotFound {
                hint: Some(INSTALL_PHPACTOR),
                ..missing
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_process::Supervisor;
    use ide_tools::Tool;

    use super::*;
    use crate::install::Install;
    use crate::installed::tests::{put, script};

    #[test]
    fn automatic_takes_the_server_that_is_there_and_a_choice_only_the_chosen_one() {
        let dir = ide_core::testing::scratch("lsp-php");
        let env = vec![
            ("PATH".to_string(), dir.join("path").display().to_string()),
            ("HOME".to_string(), dir.join("home").display().to_string()),
        ];
        let registry = Registry::with_tools(&Supervisor::new(), env, dir.join("tools"));
        let find = |choice: PhpServer| registry.php(&choice, &dir);
        script(&dir.join("path/node"), "echo v22.0.0");
        let missing = find(PhpServer::Automatic).unwrap_err();
        assert_eq!(missing.install, Some(Install::Tool(Tool::Intelephense)));
        let no_php = find(PhpServer::Phpactor).unwrap_err();
        assert_eq!((no_php.missing, no_php.hint), (Some("php"), Some("brew install php")));

        script(&dir.join("path/php"), "");
        assert_eq!(find(PhpServer::Phpactor).unwrap_err().hint, Some(INSTALL_PHPACTOR));
        script(&dir.join("home/.local/bin/phpactor"), "");
        assert_eq!(find(PhpServer::Automatic).unwrap().label, "phpactor");
        assert!(find(PhpServer::Intelephense).is_err(), "the chosen one is not there");

        put(&dir.join("tools"), Tool::Intelephense, "");
        assert_eq!(find(PhpServer::Automatic).unwrap().source, Source::Tools);
        script(&dir.join("path/phpactor"), "");
        assert_eq!(find(PhpServer::Automatic).unwrap().program, dir.join("path/phpactor"));
        script(&dir.join("path/intelephense"), "");
        assert_eq!(find(PhpServer::Automatic).unwrap().source, Source::Path);
        assert_eq!(find(PhpServer::Phpactor).unwrap().label, "phpactor");
    }
}
