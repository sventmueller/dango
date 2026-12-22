//! libghostty-vt for the differential fuzzing of `ide-vt`: the pinned tag cloned into a cache folder and built as a
//! static library with the Zig it names; `crates/ide-terminal-fuzz` links it from there and skips the comparison
//! without it.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::flags;
use crate::shell::{Shell, System};

/// The tag the comparison was set up against; the grid API is complete from `vt-1.0.x` on.
const TAG: &str = "vt-1.0.1";

/// The cache folder below the home folder; `crates/ide-terminal-fuzz/build.rs` looks for `out/lib` in it.
pub(crate) const FOLDER: &str = ".cache/ghostty-vt";

/// Clones the tag if needed, fetches its Zig packages and builds the library into `out` of [`FOLDER`].
pub(crate) fn build(args: &[String]) -> Result<(), String> {
    flags(args, [])?;
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let out = build_in(&mut System, &PathBuf::from(home).join(FOLDER))?;
    println!("ghostty-vt: built {TAG} into {}", out.display());
    Ok(())
}

/// Builds the library in the cache folder `tools` with `sh` and returns the folder it went to.
fn build_in(sh: &mut impl Shell, tools: &Path) -> Result<PathBuf, String> {
    let source = tools.join("src");
    if !source.join("build.zig").is_file() {
        sh.run(
            Command::new("git")
                .args([
                    "clone",
                    "--depth",
                    "1",
                    "--branch",
                    TAG,
                    "https://github.com/ghostty-org/ghostty",
                ])
                .arg(&source),
        )?;
    }
    let packages = tools.join("zig-offline");
    sh.run(
        Command::new("sh")
            .current_dir(&source)
            .env("ZIG_GLOBAL_CACHE_DIR", &packages)
            .args(["nix/build-support/fetch-zig-cache.sh", "deps/libghostty-vt.txt"]),
    )?;
    let out = tools.join("out");
    sh.run(
        Command::new("zig")
            .current_dir(&source)
            .env("ZIG_GLOBAL_CACHE_DIR", tools.join("zig-build"))
            .arg("build")
            .arg("--system")
            .arg(packages.join("p"))
            .args([
                "-Demit-lib-vt",
                "-Demit-xcframework=false",
                "-Doptimize=ReleaseFast",
                "--prefix",
            ])
            .arg(&out),
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::shell::fake::{Fake, env, scratch};

    #[test]
    fn a_missing_checkout_is_cloned_at_the_tag_then_its_packages_fetched_and_the_library_built_into_out() {
        let tools = scratch("ghostty-vt-fresh");
        let mut seen = Vec::new();
        let mut sh = Fake::new(|cmd: &Command, _: &str| {
            seen.push((
                cmd.get_current_dir().map(Path::to_path_buf),
                env(cmd, "ZIG_GLOBAL_CACHE_DIR"),
            ));
            (0, String::new())
        });
        let out = build_in(&mut sh, &tools).unwrap();
        let commands = sh.commands.clone();
        drop(sh);

        assert_eq!(out, tools.join("out"));
        let source = tools.join("src");
        assert_eq!(
            commands,
            [
                format!(
                    "git clone --depth 1 --branch vt-1.0.1 https://github.com/ghostty-org/ghostty {}",
                    source.display()
                ),
                "sh nix/build-support/fetch-zig-cache.sh deps/libghostty-vt.txt".to_string(),
                format!(
                    "zig build --system {} -Demit-lib-vt -Demit-xcframework=false -Doptimize=ReleaseFast --prefix {}",
                    tools.join("zig-offline/p").display(),
                    tools.join("out").display()
                ),
            ]
        );
        assert_eq!(
            seen,
            [
                (None, None),
                (
                    Some(source.clone()),
                    Some(tools.join("zig-offline").display().to_string())
                ),
                (Some(source), Some(tools.join("zig-build").display().to_string())),
            ]
        );
        let _ = std::fs::remove_dir_all(&tools);
    }

    #[test]
    fn a_checkout_that_is_there_is_not_cloned_again_and_a_failing_step_stops_the_build() {
        let tools = scratch("ghostty-vt-again");
        std::fs::create_dir_all(tools.join("src")).unwrap();
        std::fs::write(tools.join("src/build.zig"), "").unwrap();
        let mut sh = Fake::new(|_: &Command, line: &str| {
            if line.starts_with("sh ") {
                (1, String::new())
            } else {
                (0, String::new())
            }
        });
        let failed = build_in(&mut sh, &tools).unwrap_err();
        assert!(failed.contains("fetch-zig-cache.sh"), "{failed}");
        assert_eq!(sh.of("git"), Vec::<&str>::new());
        assert_eq!(sh.of("zig"), Vec::<&str>::new());
        assert_eq!(sh.commands.len(), 1);
        let _ = std::fs::remove_dir_all(&tools);
    }

    #[test]
    fn an_unknown_argument_is_refused_before_anything_runs() {
        let refused = build(&["--fast".to_string()]).unwrap_err();
        assert!(refused.starts_with("unknown argument --fast"), "{refused}");
    }
}
