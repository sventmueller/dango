//! The programs the disk images carry, built for Apple Silicon and for Intel (E16, E558).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::*;

/// The cargo profile of the distributed programs, in `Cargo.toml`.
const PROFILE: &str = "dist";

/// Builds the release of the programs `names` of `package` with `features` for each processor, where
/// `mac_program` finds them, through rustup with the toolchain rust-toolchain.toml names, since Homebrew's Rust ships
/// the standard library for the host processor alone.
pub(crate) fn build_mac_programs(
    sh: &mut dyn Shell,
    package: &str,
    names: &[&str],
    features: &[&str],
) -> Result<(), String> {
    for processor in Processor::ALL {
        let mut build = cargo_for(sh, processor)?;
        build.args([
            "build",
            "--locked",
            "--profile",
            PROFILE,
            "--package",
            package,
            "--target",
            processor.target(),
        ]);
        for name in names {
            build.args(["--bin", name]);
        }
        if !features.is_empty() {
            build.args(["--features", &features.join(",")]);
        }
        sh.run(&mut build)?;
    }
    Ok(())
}

/// Where `build_mac_programs` leaves the program `name` for `processor`.
pub(crate) fn mac_program(processor: Processor, name: &str) -> PathBuf {
    programs_dir().join(processor.target()).join(PROFILE).join(name)
}

/// Where `build_mac_programs` leaves the debug symbols of the program `name` for `processor`.
pub(crate) fn mac_dsym(processor: Processor, name: &str) -> PathBuf {
    mac_program(processor, &format!("{name}.dSYM"))
}

/// The distributed programs build in a target folder of their own: whisper-rs-sys, under dictation, hands the `GGML_*`
/// settings to whisper.cpp but does not rebuild when they change, so other builds for these targets must not share
/// its output.
fn programs_dir() -> PathBuf {
    target_dir().join("mac-programs")
}

/// cargo of rust-toolchain.toml with what a build of the distributed program for `target` needs, as Lowspeak's.
fn cargo_for(sh: &mut dyn Shell, processor: Processor) -> Result<Command, String> {
    let mut cargo = rustup_cargo(sh)?;
    cargo
        .env("CARGO_TARGET_DIR", programs_dir())
        // whisper.cpp otherwise tunes itself for the processor it is built on, which other Macs may lack.
        .env("GGML_NATIVE", "OFF");
    if processor == Processor::Intel {
        // Every Intel Mac that runs macOS 14 has these.
        for flag in [
            "GGML_SSE42",
            "GGML_AVX",
            "GGML_AVX2",
            "GGML_BMI2",
            "GGML_FMA",
            "GGML_F16C",
        ] {
            cargo.env(flag, "ON");
        }
    }
    Ok(cargo)
}

/// cargo of the toolchain rust-toolchain.toml names, with its targets.
pub(crate) fn rustup_cargo(sh: &mut dyn Shell) -> Result<Command, String> {
    let root = root();
    let rustup = rustup(sh)?;
    sh.run(Command::new(&rustup).current_dir(&root).args(["toolchain", "install"]))?;
    let mut tool = |name: &str| {
        sh.stdout(Command::new(&rustup).current_dir(&root).args(["which", name]))
            .map(|path| path.trim().to_string())
    };
    let mut cargo = Command::new(tool("cargo")?);
    // Cargo would otherwise run the rustc first on the PATH, which may be Homebrew's.
    cargo.current_dir(&root).env("RUSTC", tool("rustc")?);
    Ok(cargo)
}

/// rustup from the PATH, or from Homebrew, which keeps it off the PATH beside its own Rust.
fn rustup(sh: &mut dyn Shell) -> Result<PathBuf, String> {
    let on_path = sh
        .output(Command::new("rustup").arg("--version"))
        .is_ok_and(|out| out.status.success());
    if on_path {
        return Ok("rustup".into());
    }
    sh.stdout(Command::new("brew").args(["--prefix", "rustup"]))
        .map(|prefix| Path::new(prefix.trim()).join("bin/rustup"))
        .ok()
        .filter(|path| path.exists())
        .ok_or_else(|| "this needs rustup; install it with `brew install rustup`".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::{Fake, env};

    /// rustup's answers on a Mac that has it on the PATH.
    fn rustup_answer(line: &str) -> (i32, String) {
        match line {
            "rustup which cargo" => (0, "/tc/bin/cargo\n".into()),
            "rustup which rustc" => (0, "/tc/bin/rustc\n".into()),
            _ => (0, String::new()),
        }
    }

    #[test]
    fn each_processor_is_built_with_rustups_toolchain_into_a_folder_of_its_own() {
        let mut builds = Vec::new();
        let mut sh = Fake::new(|cmd: &Command, line: &str| {
            if line.starts_with("/tc/bin/cargo") {
                let flags = ["GGML_NATIVE", "GGML_AVX2", "RUSTC", "CARGO_TARGET_DIR"].map(|key| env(cmd, key));
                builds.push(flags);
            }
            rustup_answer(line)
        });
        build_mac_programs(&mut sh, PACKAGE, &["ide", "ide-decoder"], &["dictation"]).unwrap();
        let dir = programs_dir();
        let built: Vec<&str> = sh.of("/tc/bin/cargo");
        assert_eq!(
            built[0],
            "/tc/bin/cargo build --locked --profile dist --package ide-app --target aarch64-apple-darwin --bin ide --bin \
             ide-decoder --features dictation"
        );
        assert!(built[1].contains("--target x86_64-apple-darwin"));
        assert_eq!(sh.of("rustup")[..2], ["rustup --version", "rustup toolchain install"]);
        assert_eq!(
            mac_program(Processor::AppleSilicon, "ide"),
            dir.join("aarch64-apple-darwin/dist/ide")
        );
        assert_eq!(
            mac_dsym(Processor::Intel, "ide-decoder"),
            dir.join("x86_64-apple-darwin/dist/ide-decoder.dSYM")
        );
        drop(sh);
        let dir = Some(dir.display().to_string());
        let off = Some("OFF".to_string());
        let rustc = Some("/tc/bin/rustc".to_string());
        assert_eq!(builds[0], [off.clone(), None, rustc.clone(), dir.clone()]);
        assert_eq!(builds[1], [off, Some("ON".to_string()), rustc, dir]);
    }

    #[test]
    fn without_rustup_on_the_path_homebrews_is_looked_for() {
        let mut sh = Fake::new(|_: &Command, line: &str| match line {
            "rustup --version" => (127, String::new()),
            "brew --prefix rustup" => (0, "/nowhere/rustup\n".into()),
            _ => (0, String::new()),
        });
        let missing = build_mac_programs(&mut sh, PACKAGE, &["ide"], &[]).unwrap_err();
        assert_eq!(missing, "this needs rustup; install it with `brew install rustup`");
        assert_eq!(sh.commands, ["rustup --version", "brew --prefix rustup"]);
    }

    #[test]
    fn the_toolchain_file_names_both_processors() {
        let toolchain = files::read_to_string(root().join("rust-toolchain.toml")).unwrap();
        for target in Processor::ALL.map(Processor::target) {
            assert!(toolchain.contains(&format!("\"{target}\"")), "{target}");
        }
    }
}
