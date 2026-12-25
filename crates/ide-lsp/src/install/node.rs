//! Tools from npm: packages as their lock file fixes them, installed without running their scripts, and the ESLint
//! server, which is compiled here from its source as nobody publishes it built (E132).

use std::fs;
use std::path::Path;

use ide_net::install::{InstallError, Step};
use ide_net::node::Node;
use ide_tools::File;

use super::archive::untar;
use super::{Installer, Run};
use crate::installed::Staging;

type Env = Vec<(String, String)>;

/// Installs exactly what the lock file beside `package.json` names, checked against its hashes.
const CI: [&str; 4] = ["ci", "--ignore-scripts", "--no-fund", "--no-audit"];

impl Installer {
    /// Installs the packages of `lock` for `manifest` into `made`; the environment their programs run with.
    pub(super) fn npm(
        &self,
        manifest: &str,
        lock: &str,
        without_optional_from: Option<u32>,
        made: &Path,
        run: &mut Run,
    ) -> Result<Env, InstallError> {
        let (npm, node) = self.npm_and_node(run)?;
        let env = node.env(&self.env);
        fs::write(made.join("package.json"), manifest)?;
        fs::write(made.join("package-lock.json"), lock)?;
        let mut args = CI.to_vec();
        if let Some(from) = without_optional_from
            && self.node.major_found(&self.env).is_some_and(|major| major >= from)
        {
            args.push("--omit=optional");
        }
        run.step(Step::Running);
        self.command(&env, &npm, &args, made, run)?;
        Ok(env)
    }

    /// Downloads the source of the ESLint server, checks it and compiles it in `made` with the packages of its own lock
    /// files, of which only those the server runs with stay.
    pub(super) fn source(
        &self,
        file: &File,
        staging: &Staging,
        made: &Path,
        run: &mut Run,
    ) -> Result<Env, InstallError> {
        let (npm, node) = self.npm_and_node(run)?;
        let env = node.env(&self.env);
        let packed = staging.0.join("download");
        self.download_checked(file.url, file.sha256, &packed, run)?;
        run.step(Step::Unpacking);
        untar(&packed, made, file.top, run.cancel)?;
        let server = made.join("server");
        run.step(Step::Running);
        self.command(&env, &npm, &CI, made, run)?;
        self.command(&env, &npm, &CI, &server, run)?;
        let compile = ["node_modules/typescript/bin/tsc", "-b", "./server/tsconfig.json"];
        self.command(&env, &node.node, &compile, made, run)?;
        fs::remove_dir_all(made.join("node_modules"))?;
        let prune = ["prune", "--omit=dev", "--ignore-scripts", "--no-fund", "--no-audit"];
        self.command(&env, &npm, &prune, &server, run)?;
        Ok(env)
    }

    /// npm and the node found, or the pinned one, downloaded where that is allowed.
    fn npm_and_node(&self, run: &mut Run) -> Result<(std::path::PathBuf, Node), InstallError> {
        let node = match self.node.find(&self.env) {
            Some(node) => node,
            None if self.load_node => self
                .node
                .find_or_install(&self.env, &*self.net, run.cancel, run.progress)?,
            None => return Err(InstallError::Missing("node")),
        };
        let npm = node.npm.clone().ok_or(InstallError::Missing("npm"))?;
        Ok((npm, node))
    }
}
