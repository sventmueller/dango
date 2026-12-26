//! The toolchains of the user that installed tools are built with or run on: which Ruby, .NET or Go the login shell
//! has, whether it is recent enough, and the environment a tool needs to find it.

use std::fs;
use std::path::{Path, PathBuf};

use ide_process::tool::{self, Helper};
use ide_tools::{Origin, Tool};

/// Prints the version of Ruby, then what a compiled gem is compiled for.
const RUBY_KIND: &str = r#"print RUBY_VERSION, " ", RbConfig::CONFIG["ruby_version"], "-", RUBY_PLATFORM"#;

/// A toolchain that is recent enough for a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) program: PathBuf,
    /// Names the toolchain among others where the tool is installed for each, such as `3.4.0-arm64-darwin27`.
    pub(crate) variant: Option<String>,
}

/// The toolchain `tool` needs as `job`'s environment has it in the folder `dir`, where a version manager may pick
/// another one; `None` when it is missing or too old.
pub(crate) fn find(job: &Helper, tool: Tool, dir: &Path) -> Option<Found> {
    let name = tool.pin().toolchain?.program;
    let path = tool::var(job.env, "PATH");
    // Homebrew leaves its ruby off the PATH, as macOS brings one, which is too old.
    let homebrew = tool::which("brew", path)
        .and_then(|brew| Some(brew.parent()?.parent()?.join("opt").join(name).join("bin").join(name)))
        .filter(|program| tool::is_executable(program));
    tool::which(name, path)
        .into_iter()
        .chain(homebrew)
        .find_map(|program| recent(job, tool, program, dir))
}

/// What `program` answers to `args` in `dir`, if it ends well; one that could not be asked is reported, as it is then
/// taken for missing.
pub(crate) fn asked(job: &Helper, program: &Path, args: &[&str], dir: &Path) -> Option<tool::Output> {
    match job.run(program, args, dir, &mut |_| {}) {
        Ok(output) => Some(output).filter(tool::Output::succeeded),
        Err(tool::RunError::Cancelled) => None,
        Err(error) => {
            ide_core::diag::report(
                "looking for a language server's program",
                format_args!("{}: {error}", program.display()),
            );
            None
        }
    }
}

/// `program` as the toolchain of `tool`, when it is recent enough.
fn recent(job: &Helper, tool: Tool, program: PathBuf, dir: &Path) -> Option<Found> {
    let pin = tool.pin();
    let needed = pin.toolchain?;
    let ask = |args: &[&str]| asked(job, &program, args, dir).map(|output| output.stdout);
    let variant = match pin.origin {
        Origin::Gems(_) => {
            let answer = ask(&["-e", RUBY_KIND])?;
            let (version, kind) = answer.trim().split_once(' ')?;
            let named = !kind.is_empty()
                && !kind.starts_with('.')
                && kind.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
            if !named || version_of(version)? < needed.at_least {
                return None;
            }
            Some(kind.to_string())
        }
        Origin::Nuget { .. } => {
            if !runtimes(&ask(&["--list-runtimes"])?).any(|version| version >= needed.at_least) {
                return None;
            }
            None
        }
        // An older go fetches the one the module asks for, or says why not.
        _ => None,
    };
    Some(Found { program, variant })
}

/// Major and minor of a version such as `3.4.1`.
fn version_of(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The versions of .NET itself in the answer of `dotnet --list-runtimes`, which lists those of ASP.NET as well.
fn runtimes(list: &str) -> impl Iterator<Item = (u32, u32)> {
    list.lines()
        .filter_map(|line| line.strip_prefix("Microsoft.NETCore.App "))
        .filter_map(version_of)
}

/// Sets `key` to `value` in `env`, in place of any value it had.
pub(crate) fn set(env: &mut Vec<(String, String)>, key: &str, value: impl Into<String>) {
    env.retain(|(k, _)| k != key);
    env.push((key.to_string(), value.into()));
}

/// Adds where the runtime of the `dotnet` on the PATH lies to `env`, unless it says so: a program from `dotnet tool
/// install` looks only in /usr/local/share/dotnet without `DOTNET_ROOT`, which Homebrew's `dotnet`, a script, sets for
/// itself alone.
pub(crate) fn find_dotnet(env: &mut Vec<(String, String)>) {
    if tool::var(env, "DOTNET_ROOT").is_some() {
        return;
    }
    if let Some(root) = tool::which("dotnet", tool::var(env, "PATH")).and_then(|program| dotnet_root(&program)) {
        env.push(("DOTNET_ROOT".into(), root.display().to_string()));
    }
}

/// The folder of the .NET installation whose `dotnet` is `program`: the folder of the real program behind links,
/// or the `libexec` beside Homebrew's script.
fn dotnet_root(program: &Path) -> Option<PathBuf> {
    let real = fs::canonicalize(program).ok()?;
    let dir = real.parent()?;
    [dir.to_path_buf(), dir.parent()?.join("libexec")]
        .into_iter()
        .find(|root| root.join("host/fxr").is_dir())
}

/// Lets `ruby` run with `env` and find the gems installed in `gems`, beside those it has.
pub(crate) fn find_gems(env: &mut Vec<(String, String)>, ruby: &Path, gems: &Path) {
    if let Some(bin) = ruby.parent()
        && tool::which("ruby", tool::var(env, "PATH")).as_deref() != Some(ruby)
    {
        let path = tool::var(env, "PATH").unwrap_or_default().to_string();
        set(env, "PATH", format!("{}:{path}", bin.display()));
    }
    // An empty last entry stands for Ruby's own folders.
    let before = tool::var(env, "GEM_PATH").unwrap_or_default().to_string();
    set(env, "GEM_PATH", format!("{}:{before}", gems.display()));
}

/// The name of the empty Gemfile in an installation of ruby-lsp.
const GEMFILE: &str = "Gemfile";

/// Writes the empty Gemfile of the ruby-lsp installed in `gems`.
pub(crate) fn write_gemfile(gems: &Path) -> std::io::Result<()> {
    fs::write(gems.join(GEMFILE), "")
}

/// The environment of the ruby-lsp that `ruby` runs from `gems` for the project at `root`: with a Gemfile named, it neither
/// composes a bundle of its own in the project nor updates itself from the network.
pub(crate) fn ruby_lsp_env(env: &mut Vec<(String, String)>, ruby: &Path, gems: &Path, root: &Path) {
    find_gems(env, ruby, gems);
    let own = root.join(GEMFILE);
    let gemfile = if own.is_file() { own } else { gems.join(GEMFILE) };
    set(env, "BUNDLE_GEMFILE", gemfile.display().to_string());
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ide_process::Supervisor;

    use super::*;
    use crate::installed::tests::script;

    fn found(dir: &Path, tool: Tool) -> Option<Found> {
        let env = [("PATH".to_string(), format!("{}:/usr/bin:/bin", dir.display()))];
        let supervisor = Supervisor::new();
        let job = Helper {
            supervisor: &supervisor,
            env: &env,
            timeout: Duration::from_secs(20),
            cancel: None,
        };
        find(&job, tool, dir)
    }

    #[test]
    fn ruby_counts_from_the_oldest_version_ruby_lsp_runs_on_and_tells_what_gems_are_compiled_for() {
        let dir = ide_core::testing::scratch("lsp-toolchain-ruby");
        script(&dir.join("ruby"), "printf '3.4.1 3.4.0-arm64-darwin27'");
        let ruby = found(&dir, Tool::RubyLsp).unwrap();
        assert_eq!(ruby.program, dir.join("ruby"));
        assert_eq!(ruby.variant.as_deref(), Some("3.4.0-arm64-darwin27"));
        script(&dir.join("ruby"), "printf '2.6.10 2.6.0-universal.arm64e-darwin27'");
        assert_eq!(found(&dir, Tool::RubyLsp), None, "the Ruby of macOS is too old");
        script(&dir.join("brew/bin/brew"), "");
        let keg = dir.join("brew/opt/ruby/bin/ruby");
        script(&keg, "printf '4.0.1 4.0.0-arm64-darwin27'");
        let env = [(
            "PATH".to_string(),
            format!("{}:{}:/bin", dir.display(), dir.join("brew/bin").display()),
        )];
        let supervisor = Supervisor::new();
        let job = Helper {
            supervisor: &supervisor,
            env: &env,
            timeout: Duration::from_secs(20),
            cancel: None,
        };
        assert_eq!(find(&job, Tool::RubyLsp, &dir).map(|ruby| ruby.program), Some(keg));
        script(&dir.join("ruby"), "printf '3.4.1 ../../elsewhere'");
        assert_eq!(found(&dir, Tool::RubyLsp), None);
    }

    #[test]
    fn dotnet_counts_with_a_runtime_of_net_itself() {
        let dir = ide_core::testing::scratch("lsp-toolchain-dotnet");
        let answer = |list: &str| script(&dir.join("dotnet"), &format!("echo '{list}'"));
        answer("Microsoft.NETCore.App 11.0.1 [/x]");
        assert_eq!(found(&dir, Tool::CsharpLs).map(|f| f.variant), Some(None));
        answer("Microsoft.AspNetCore.App 11.0.1 [/x]\nMicrosoft.NETCore.App 9.0.4 [/x]");
        assert_eq!(found(&dir, Tool::CsharpLs), None);
    }

    #[test]
    fn ruby_lsp_reads_the_projects_gemfile_and_else_an_empty_one() {
        let dir = ide_core::testing::scratch("lsp-toolchain-gemfile");
        let (gems, root) = (dir.join("gems"), dir.join("root"));
        fs::create_dir_all(&gems).unwrap();
        fs::create_dir_all(&root).unwrap();
        write_gemfile(&gems).unwrap();
        let mut env = vec![("GEM_PATH".to_string(), "/own".to_string())];
        ruby_lsp_env(&mut env, &dir.join("bin/ruby"), &gems, &root);
        assert_eq!(tool::var(&env, "GEM_PATH"), Some(&*format!("{}:/own", gems.display())));
        let path = tool::var(&env, "PATH").unwrap();
        assert!(path.starts_with(&format!("{}:", dir.join("bin").display())), "{path}");
        assert_eq!(tool::var(&env, "BUNDLE_GEMFILE"), gems.join("Gemfile").to_str());
        fs::write(root.join("Gemfile"), "").unwrap();
        let mut env = vec![];
        ruby_lsp_env(&mut env, &dir.join("bin/ruby"), &gems, &root);
        assert_eq!(tool::var(&env, "GEM_PATH"), Some(&*format!("{}:", gems.display())));
        assert_eq!(tool::var(&env, "BUNDLE_GEMFILE"), root.join("Gemfile").to_str());
    }
}
