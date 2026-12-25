//! Tools the user's own toolchain builds or unpacks: a Go module, gems and a .NET tool, all of fixed versions.

use std::fs;
use std::path::Path;

use ide_net::install::{InstallError, Step};
use ide_tools::Gem;

use super::{Installer, Run};
use crate::installed::Staging;
use crate::toolchain::{self, set};

type Env = Vec<(String, String)>;

/// Runs the arguments as `gem` does, with the ruby that will run the tool rather than the one the program `gem` on the
/// PATH belongs to.
const GEM: &str = r#"require "rubygems/gem_runner"; Gem::GemRunner.new.run ARGV.clone"#;

impl Installer {
    /// Builds `module` in `version` with `go` into `made`, from modules with exactly the hashes `sums`.
    pub(super) fn go(
        &self,
        go: &Path,
        module: &str,
        version: &str,
        sums: &[(&str, &str, &str)],
        made: &Path,
        run: &mut Run,
    ) -> Result<(), InstallError> {
        let mut env = self.env.clone();
        set(&mut env, "GOBIN", made.display().to_string());
        run.step(Step::Running);
        self.command(&env, go, &["install", &format!("{module}@{version}")], made, run)?;
        run.step(Step::Verifying);
        let program = made.join(module.rsplit('/').next().unwrap_or(module));
        let program = program.display().to_string();
        let built = self.command(&env, go, &["version", "-m", &program], made, run)?;
        check_modules(&built, (module, version), sums)
    }

    /// Downloads `gems`, checks them and installs them with `ruby` into `made`; the environment their programs run with.
    pub(super) fn gems(
        &self,
        ruby: &Path,
        gems: &[Gem],
        staging: &Staging,
        made: &Path,
        run: &mut Run,
    ) -> Result<Env, InstallError> {
        let downloads = staging.dir("gems")?;
        let mut files = Vec::new();
        for gem in gems {
            let path = downloads.join(gem.file());
            self.download_checked(&gem.url(), gem.sha256, &path, run)?;
            files.push(path.display().to_string());
        }
        let mut env = self.env.clone();
        env.retain(|(key, _)| !["RUBYOPT", "RUBYLIB", "BUNDLE_GEMFILE", "GEM_HOME"].contains(&key.as_str()));
        toolchain::find_gems(&mut env, ruby, made);
        let (folder, bin) = (made.display().to_string(), made.join("bin").display().to_string());
        let mut args = vec![
            "-e",
            GEM,
            "--",
            "install",
            "--norc",
            "--local",
            "--ignore-dependencies",
            "--no-document",
            "--env-shebang",
            "--install-dir",
            &folder,
            "--bindir",
            &bin,
        ];
        args.extend(files.iter().map(String::as_str));
        run.step(Step::Running);
        self.command(&env, ruby, &args, &downloads, run)?;
        toolchain::write_gemfile(made)?;
        Ok(env)
    }

    /// Downloads the .NET tool `package` in a version with its SHA-256, checks it and lets `dotnet` install it from
    /// there alone into `made`; the environment it runs with.
    pub(super) fn nuget(
        &self,
        dotnet: &Path,
        (package, version, sha256): (&str, &str, &str),
        staging: &Staging,
        made: &Path,
        run: &mut Run,
    ) -> Result<Env, InstallError> {
        let feed = staging.dir("feed")?;
        let url = format!("https://api.nuget.org/v3-flatcontainer/{package}/{version}/{package}.{version}.nupkg");
        let file = feed.join(format!("{package}.{version}.nupkg"));
        self.download_checked(&url, sha256, &file, run)?;
        let config = staging.0.join("nuget.config");
        fs::write(
            &config,
            "<configuration><packageSources><clear /><add key=\"pinned\" value=\"feed\" /></packageSources></configuration>\n",
        )?;
        let mut env = self.env.clone();
        set(
            &mut env,
            "NUGET_PACKAGES",
            staging.0.join("packages").display().to_string(),
        );
        set(&mut env, "DOTNET_CLI_TELEMETRY_OPTOUT", "1");
        set(&mut env, "DOTNET_NOLOGO", "1");
        toolchain::find_dotnet(&mut env);
        let (folder, config) = (made.display().to_string(), config.display().to_string());
        run.step(Step::Running);
        self.command(
            &env,
            dotnet,
            &[
                "tool",
                "install",
                package,
                "--version",
                version,
                "--tool-path",
                &folder,
                "--configfile",
                &config,
            ],
            &staging.0,
            run,
        )?;
        Ok(env)
    }
}

/// Whether what `go version -m` tells of a program, `built`, is the module `main` and only modules with the hashes
/// `sums`.
fn check_modules(built: &str, main: (&str, &str), sums: &[(&str, &str, &str)]) -> Result<(), InstallError> {
    let mut found_main = false;
    for line in built.lines() {
        let mut words = line.split_whitespace();
        let kind = words.next().unwrap_or_default();
        let (module, version) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        match kind {
            "mod" => found_main |= (module, version) == main,
            "dep" | "=>" => {}
            _ => continue,
        }
        let actual = format!("{module} {version} {}", words.next().unwrap_or_default());
        let pinned = sums.iter().find(|(name, ..)| *name == module);
        let expected = pinned.map_or_else(String::new, |(name, version, sum)| format!("{name} {version} {sum}"));
        if actual != expected {
            return Err(InstallError::Checksum { expected, actual });
        }
    }
    if found_main {
        Ok(())
    } else {
        Err(InstallError::Unusable(format!("{} {} was not built", main.0, main.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &[(&str, &str, &str)] = &[("x.org/tool", "v1.0.0", "h1:aa="), ("x.org/dep", "v0.2.0", "h1:bb=")];

    #[test]
    fn a_go_program_is_built_from_the_pinned_modules_alone() {
        let check = |built: &str| check_modules(built, ("x.org/tool", "v1.0.0"), SUMS);
        let good = "/x/tool: go1.26\n\tpath\tx.org/tool\n\tmod\tx.org/tool\tv1.0.0\th1:aa=\n\tdep\tx.org/dep\tv0.2.0\th1:bb=\n\tbuild\t-compiler=gc\n";
        check(good).unwrap();
        for bad in [
            good.replace("h1:bb=", "h1:cc="),
            good.replace("v0.2.0", "v0.3.0"),
            good.replace("x.org/dep", "x.org/other"),
            format!("{good}\t=>\tx.org/fork\tv0.2.0\th1:bb=\n"),
        ] {
            assert!(matches!(check(&bad), Err(InstallError::Checksum { .. })), "{bad}");
        }
        assert!(matches!(check("tool: go1.26\n"), Err(InstallError::Unusable(_))));
    }
}
