//! Builds `widget/Reload.swift` into a static library for the iPhone app, which calls WidgetKit's Swift-only reload
//! through it; the Mac's own build of the crate, which runs its tests, needs none.

use std::env;
use std::fmt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

/// Why the library could not be built.
enum Failure {
    /// Cargo left out a variable it sets for build scripts.
    Variable(env::VarError),
    /// A tool could not be started.
    Start(&'static str, std::io::Error),
    /// A tool ran and failed.
    Failed(&'static str),
    /// A tool printed what is no UTF-8.
    Output(std::string::FromUtf8Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Variable(error) => write!(f, "OUT_DIR: {error}"),
            Failure::Start(tool, error) => write!(f, "{tool}: {error}"),
            Failure::Failed(what) => write!(f, "{what} failed"),
            Failure::Output(error) => write!(f, "xcrun: {error}"),
        }
    }
}

fn main() -> ExitCode {
    println!("cargo:rerun-if-changed=widget/Reload.swift");
    println!("cargo:rerun-if-env-changed=IPHONEOS_DEPLOYMENT_TARGET");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios") {
        return ExitCode::SUCCESS;
    }
    match reload_library() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn reload_library() -> Result<(), Failure> {
    let simulator = env::var("TARGET").is_ok_and(|target| target.ends_with("-sim"));
    let (sdk, suffix) = if simulator {
        ("iphonesimulator", "-simulator")
    } else {
        ("iphoneos", "")
    };
    let minimum = env::var("IPHONEOS_DEPLOYMENT_TARGET").unwrap_or_else(|_| "18.0".into());
    let out = PathBuf::from(env::var("OUT_DIR").map_err(Failure::Variable)?);
    let sdk_path = xcrun(&["--sdk", sdk, "--show-sdk-path"])?;
    let swiftc = PathBuf::from(xcrun(&["--sdk", sdk, "-f", "swiftc"])?);
    let status = Command::new(&swiftc)
        .args(["-parse-as-library", "-emit-library", "-static", "-O"])
        .args(["-module-name", "DangoReload", "-sdk", &sdk_path])
        .args(["-target", &format!("arm64-apple-ios{minimum}{suffix}")])
        .arg("-o")
        .arg(out.join("libdangoreload.a"))
        .arg("widget/Reload.swift")
        .status()
        .map_err(|e| Failure::Start("swiftc", e))?;
    if !status.success() {
        return Err(Failure::Failed("swiftc on widget/Reload.swift"));
    }
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=dangoreload");
    // The Swift object names its runtime libraries itself; the linker needs to know where they are.
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    if let Some(toolchain) = swiftc.parent().and_then(|bin| bin.parent()) {
        let libraries = toolchain.join("lib/swift").join(sdk);
        println!("cargo:rustc-link-search=native={}", libraries.display());
    }
    Ok(())
}

fn xcrun(args: &[&str]) -> Result<String, Failure> {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .map_err(|e| Failure::Start("xcrun", e))?;
    if !output.status.success() {
        return Err(Failure::Failed("xcrun"));
    }
    let text = String::from_utf8(output.stdout).map_err(Failure::Output)?;
    Ok(text.trim().to_owned())
}
