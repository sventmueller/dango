//! Build tasks in the language of the project: the app bundle, its signature, the selftest and the release with its
//! disk image, update feed and Homebrew Cask. The Makefile names the entry points.

// Only `compare`, `displays` and `packing` reach into macOS through FFI; they allow unsafe code module by module.
#![deny(unsafe_code)]

mod affected;
mod app_build;
mod baseline;
mod block_list;
mod bundle;
mod cask;
mod ceilings;
mod ci;
mod claude_latest;
mod committed;
mod companion;
mod compare;
mod compat;
mod coverage;
mod cycles;
mod delta;
mod deploy;
mod deps;
mod detached;
mod disk_image;
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "CoreGraphics' virtual displays and display configuration")]
mod displays;
mod files;
mod focus_guard;
mod fuzz;
mod ghostty_vt;
mod git;
mod github;
mod homebrew_tap;
mod icloud;
mod icon;
mod integration;
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "a signal handler")]
mod interrupt;
mod job_build;
mod licenses;
mod linux_server;
mod mac_programs;
mod notary;
#[expect(
    unsafe_code,
    reason = "Apple's Compression framework, which packs the renderer's scripts"
)]
mod packing;
mod perf;
mod phone_first;
mod platforms;
mod release;
mod released;
mod remote_testbed;
mod render_page;
mod rules;
mod scenario_report;
mod screen;
mod seal;
mod seed;
mod selftest;
mod shape;
mod shared;
mod shell;
mod source;
mod structure;
mod sweep;
mod thread_locals;
mod time_limit;
mod toolchain;
mod tools;
mod updates;
mod usage;
mod versions;
mod workspace;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

pub(crate) use app_build::Build;
pub(crate) use bundle::*;
pub(crate) use icon::*;
pub(crate) use licenses::*;
pub(crate) use mac_programs::*;
pub(crate) use platforms::*;
pub(crate) use scenario_report::*;
pub(crate) use selftest::*;
pub(crate) use shell::{Shell, System, run, stdout};
pub(crate) use usage::{USAGE, flags};
pub(crate) use versions::{following, following_major, following_minor, is_version, version};
pub(crate) use workspace::*;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = task(&args);
    // Notify a local cache manager without making the build depend on it.
    if matches!(
        args.first().map(String::as_str),
        Some("coverage" | "deploy" | "release" | "ci" | "dmg" | "appstore")
    ) && let Some(home) = std::env::home_dir()
        && home.join(".cargo/svenos/cargo_build_gc.py").is_file()
    {
        let _ = std::fs::File::create(home.join("Library/Caches/svenos-cargo/request"));
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn task(args: &[String]) -> Result<(), String> {
    let (task, rest) = args.split_first().ok_or(USAGE)?;
    match task.as_str() {
        "bundle" => {
            let [release, selftest, cloud, production] =
                flags(rest, ["--release", "--selftest", "--icloud", "--icloud-production"])?;
            let app = icloud_or(release, selftest, cloud, production)?;
            println!("{}", app.display());
            Ok(())
        }
        "run" => {
            let [release, cloud, production] = flags(rest, ["--release", "--icloud", "--icloud-production"])?;
            let app = icloud_or(release, false, cloud, production)?;
            println!("{}", app.display());
            run(Command::new("open").arg("-n").arg(&app))
        }
        "selftest" => selftest_task(rest),
        "selftest-accept" => match rest.split_first() {
            Some((scenario, pictures)) if is_scenario(scenario) && pictures.iter().all(|p| is_scenario(p)) => {
                baseline::accept(scenario, pictures)
            }
            _ => Err(format!("selftest-accept needs a scenario and picture names\n{USAGE}")),
        },
        "perf-clear" | "perf-compare" | "perf-accept" => {
            flags(rest, [])?;
            match task.as_str() {
                "perf-clear" => perf::clear(),
                "perf-compare" => perf::compare(),
                _ => perf::accept(),
            }
        }
        "integration" => integration::integration(rest),
        "companion" => companion::companion(rest),
        "claude-latest" => claude_latest::claude_latest(rest),
        "compare" => compare::compare(rest).map_err(|e| {
            if e.starts_with("unknown argument") {
                format!("{e}\n{USAGE}")
            } else {
                e
            }
        }),
        "fuzz" => fuzz::fuzz(rest),
        "ghostty-vt" => ghostty_vt::build(rest),
        "coverage" => coverage::coverage(rest),
        "ci" => ci::ci(rest),
        "seal" => seal::seal(rest),
        "deploy" => deploy::deploy(rest),
        "compat" => compat::compat(rest),
        "block-list" => block_list::block_list(rest),
        "connectors-check" => connectors_check(rest),
        "tap" => homebrew_tap::main(),
        "release" => {
            let [notarize, layout, deltas] = flags(rest, ["--notarize", "--layout", "--deltas"])?;
            let out = release::release(release::Options {
                notarize,
                layout: layout || notarize,
                deltas: if deltas { delta::SOURCES } else { 0 },
            })?;
            println!("{}", out.display());
            Ok(())
        }
        "mac-programs" => {
            flags(rest, [])?;
            let features = Build::Distribution(Processor::AppleSilicon).features();
            build_mac_programs(&mut System, PACKAGE, &[PROGRAM], &features)?;
            for processor in Processor::ALL {
                println!("{}", mac_program(processor, PROGRAM).display());
            }
            Ok(())
        }
        "linux-server" => flags(rest, []).and_then(|_| linux_server::announce(&mut System)),
        "acknowledgements" => {
            flags(rest, [])?;
            let file = target_dir().join(ACKNOWLEDGEMENTS);
            files::write(
                &file,
                acknowledgements(&Build::Distribution(Processor::AppleSilicon).features(), None)?,
            )?;
            println!("{}", file.display());
            Ok(())
        }
        "icon" => {
            flags(rest, [])?;
            compile_icon()
        }
        "thread-locals" | "structure" | "rules" | "toolchain" => source_check(task, rest),
        "versions" => versions::versions(rest),
        "sweep" => sweep::sweep(rest),
        "test-affected" => affected::test_affected(rest),
        "limited-test" => time_limit::limited_test(rest),
        "seed" => seed::seed(rest),
        "tools" => tools::tools(rest),
        "remote-testbed" => remote_testbed::remote_testbed(rest),
        _ => Err(USAGE.into()),
    }
}

/// Whether the services of the recipes are still what they were, as an example of their crate sees it.
fn connectors_check(args: &[String]) -> Result<(), String> {
    flags(args, ["--accept"])?;
    let mut check = Command::new("cargo");
    check.args([
        "run",
        "--quiet",
        "--package",
        "ide-connectors",
        "--example",
        "check",
        "--",
    ]);
    run(check.args(args).current_dir(root()))
}

/// The checks of the sources, and what two of them do instead when asked.
fn source_check(task: &str, rest: &[String]) -> Result<(), String> {
    match task {
        "structure" if rest == ["--cycles"] => return cycles::print(),
        "rules" if rest == ["--places"] => return rules::print_places(),
        "rules" if rest == ["--lower"] => return rules::lower(),
        _ => drop(flags(rest, [])?),
    }
    match task {
        "thread-locals" => thread_locals::check(),
        "structure" => structure::check(),
        "rules" => rules::check(),
        _ => toolchain::check(),
    }
}

/// The bundle of `bundle` and `run`: the debug app signed for iCloud with `--icloud`, else the usual one.
fn icloud_or(release: bool, selftest: bool, cloud: bool, production: bool) -> Result<PathBuf, String> {
    if cloud && production {
        return Err(format!("choose one CloudKit environment\n{USAGE}"));
    }
    match (cloud || production, release || selftest) {
        (true, true) => Err(format!("the CloudKit options sign only the debug app\n{USAGE}")),
        (true, false) => bundle_with_icloud(production),
        (false, _) => bundle(Build::of(release, selftest)),
    }
}

/// `cargo xtask selftest`: the debug app unless `--release` is among `args`.
fn selftest_task(args: &[String]) -> Result<(), String> {
    let release = args.iter().any(|arg| arg == "--release");
    let names: Vec<String> = args.iter().filter(|arg| *arg != "--release").cloned().collect();
    selftest(&scenarios(&names)?, release)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_task_with_an_option_it_does_not_know_does_nothing_but_explain() {
        assert_eq!(task(&[]).unwrap_err(), USAGE);
        assert_eq!(task(&strings(&["no-such-task"])).unwrap_err(), USAGE);
        assert_eq!(task(&strings(&["seal"])).unwrap_err(), USAGE);
        assert_eq!(task(&strings(&["seal", "mint"])).unwrap_err(), USAGE);
        for args in [
            &["bundle", "--fast"][..],
            &["run", "--selftest"],
            &["claude-latest", "--paid"],
            &["coverage", "--html"],
            &["ci", "--fast"],
            &["deploy", "--force"],
            &["seal", "fingerprint", "--tree"],
            &["seal", "explain", "x"],
            &["release", "--upload"],
            &["mac-programs", "--release"],
            &["acknowledgements", "x"],
            &["linux-server", "x"],
            &["icon", "x"],
            &["thread-locals", "x"],
            &["structure", "x"],
            &["rules", "x"],
            &["versions", "--thaw"],
            &["sweep", "--force"],
            &["tools", "--fix"],
        ] {
            let refused = task(&strings(args)).unwrap_err();
            assert!(refused.starts_with("unknown argument "), "{args:?}: {refused}");
            assert!(refused.ends_with(USAGE), "{args:?}");
        }
        assert!(
            task(&strings(&["selftest", "../escape"]))
                .unwrap_err()
                .contains("is no scenario name")
        );
        assert!(task(&strings(&["integration", "--only"])).is_err());
        assert!(
            task(&strings(&["fuzz", "no-such-target"]))
                .unwrap_err()
                .contains("no fuzz target")
        );
        assert_eq!(task(&strings(&["thread-locals"])), Ok(()));
    }
}
