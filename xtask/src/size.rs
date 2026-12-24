//! The size of the distribution as a ratchet: `cargo xtask size` measures the bundle for each processor and the dSYMs of
//! its programs into `target/size/size-<arch>.json` and holds it against the checked-in `xtask/perf/size-<arch>.json`, the
//! release does so right after building the bundles and only warns, `cargo xtask ci` fails, and `size-accept` takes the last measurements as the new baselines. See
//! docs/development.md, "Size budget".

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::*;

/// How much a part of the bundle may grow over its baseline before it fails: 3 %.
const PART_TOLERANCE: f64 = 1.03;

/// How many bytes of code a crate may gain before it fails.
const CRATE_TOLERANCE: u64 = 100 * 1024;

/// Crates with less code stay out of the record; one that grows past the tolerance from there still fails.
const RECORDED_CRATE: u64 = 8 * 1024;

/// Changes of a crate's code below this are not worth a line of the report.
const REPORTED_CHANGE: u64 = 16 * 1024;

/// How many of the largest crates a measurement without a baseline of crates lists.
const LISTED_CRATES: usize = 20;

/// A named size in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    name: String,
    bytes: u64,
}

/// One measurement of a bundle: its parts, and the code of each crate in its programs.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Sizes {
    version: Option<String>,
    parts: Vec<Entry>,
    crates: Vec<Entry>,
}

fn dir() -> PathBuf {
    target_dir().join("size")
}

/// The folder of the accepted baselines.
fn baselines() -> PathBuf {
    root().join("xtask/perf")
}

/// The file name of a measurement and of its baseline.
fn file_name(processor: Processor) -> String {
    format!("size-{}.json", processor.arch())
}

/// `cargo xtask size [--if-built] [--app <bundle>] [--dsyms <folder>]`, with `--if-built` nothing without a bundle: the distribution's bundle for each
/// processor and the dSYMs of its last build unless one is named, such as a release's `dist/<name>-<version>-<arch>-dSYMs`.
pub(crate) fn size(args: &[String]) -> Result<(), String> {
    let (mut app, mut dsyms, mut if_built) = (None, None, false);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let target = match arg.as_str() {
            "--app" => &mut app,
            "--dsyms" => &mut dsyms,
            "--if-built" => {
                if_built = true;
                continue;
            }
            _ => return Err(format!("unknown argument {arg}\n{USAGE}")),
        };
        *target = Some(PathBuf::from(
            rest.next().ok_or_else(|| format!("{arg} needs a path\n{USAGE}"))?,
        ));
    }
    if dsyms.is_some() && app.is_none() {
        return Err(format!("--dsyms needs the --app they are of\n{USAGE}"));
    }
    let apps = app.map_or_else(
        || {
            Processor::ALL
                .map(|processor| Build::Distribution(processor).app())
                .into()
        },
        |app| vec![app],
    );
    let mut grown = Vec::new();
    for app in apps {
        if if_built && !app.exists() {
            println!("size: no {} to measure", app.display());
        } else if let Err(why) = check(&app, dsyms.as_deref()) {
            grown.push(why);
        }
    }
    if grown.is_empty() {
        Ok(())
    } else {
        Err(grown.join("\n"))
    }
}

/// Measures `app` with the dSYMs in `dsyms` (else those of its last build), writes the measurement to `target/size/` and
/// fails for a part or crate that grew past its tolerance.
pub(crate) fn check(app: &Path, dsyms: Option<&Path>) -> Result<(), String> {
    check_against(&mut System, app, dsyms, &dir(), &baselines())
}

/// `check` with the measurement written into `dir` and held against the baseline in `baselines`.
fn check_against(
    sh: &mut dyn Shell,
    app: &Path,
    dsyms: Option<&Path>,
    dir: &Path,
    baselines: &Path,
) -> Result<(), String> {
    let (processor, sizes) = measure(sh, app, dsyms)?;
    files::create_dir_all(dir)?;
    let measured = dir.join(file_name(processor));
    let file = &baselines.join(file_name(processor));
    write(&measured, &sizes)?;
    let baseline = if file.exists() { read(file)? } else { Sizes::default() };
    let (lines, grown) = comparison(&sizes, &baseline);
    for line in lines {
        println!("{line}");
    }
    if grown.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "larger than {} allows: {}; if that is meant, cargo xtask size-accept takes {} as the new baseline",
            file.display(),
            grown.join(", "),
            measured.display()
        ))
    }
}

/// Takes the last measurements in `target/size/` as the baselines in `xtask/perf/`.
pub(crate) fn accept() -> Result<(), String> {
    for processor in Processor::ALL {
        let name = file_name(processor);
        accept_into(&dir().join(&name), &baselines().join(&name))?;
    }
    Ok(())
}

/// `accept` of the measurement `measured` as the baseline `file`.
fn accept_into(measured: &Path, file: &Path) -> Result<(), String> {
    let sizes = read(measured).map_err(|e| format!("{e}; cargo xtask size or a release measures it"))?;
    write(file, &sizes)?;
    println!(
        "{}: {} parts and {} crates of {}",
        file.display(),
        sizes.parts.len(),
        sizes.crates.len(),
        sizes.version.as_deref().unwrap_or("?")
    );
    Ok(())
}

fn read(file: &Path) -> Result<Sizes, String> {
    serde_json::from_str(&files::read_to_string(file)?).map_err(|e| format!("{}: {e}", file.display()))
}

fn write(file: &Path, sizes: &Sizes) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(sizes).map_err(|e| e.to_string())?;
    text.push('\n');
    files::write(file, text)
}

/// The sizes of `app` and the processor its program is for.
fn measure(sh: &mut dyn Shell, app: &Path, dsyms: Option<&Path>) -> Result<(Processor, Sizes), String> {
    if !app.is_dir() {
        return Err(format!(
            "no bundle at {}; cargo xtask release builds one",
            app.display()
        ));
    }
    let contents = app.join("Contents");
    let version = sh
        .stdout(
            Command::new("plutil")
                .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
                .arg(contents.join("Info.plist")),
        )
        .ok()
        .map(|v| v.trim().to_string());
    let mut parts = vec![Entry {
        name: "bundle".into(),
        bytes: folder_bytes(app)?,
    }];
    let program = executable(app);
    let (processor, bytes) = match slices(&files::read(&program)?)?.as_slice() {
        [(arch, bytes)] => Processor::ALL
            .into_iter()
            .find(|processor| processor.arch() == *arch)
            .map(|processor| (processor, *bytes)),
        _ => None,
    }
    .ok_or_else(|| format!("{} is not built for one processor alone", program.display()))?;
    parts.push(Entry {
        name: "program".into(),
        bytes,
    });
    for service in SERVICES {
        parts.push(Entry {
            name: format!("service {}", service.name),
            bytes: folder_bytes(&service.bundle(app))?,
        });
    }
    for (name, folder) in [
        ("resources", "Resources"),
        ("resources/js", "Resources/js"),
        ("frameworks", "Frameworks"),
    ] {
        parts.push(Entry {
            name: name.into(),
            bytes: folder_bytes(&contents.join(folder))?,
        });
    }
    let mut crates = Vec::new();
    for name in std::iter::once(PROGRAM).chain(SERVICES.iter().map(|service| service.program)) {
        let dsym = dsyms.map_or_else(|| mac_dsym(processor, name), |dir| dir.join(format!("{name}.dSYM")));
        let file = relocations(&dsym, processor, name);
        if !file.exists() {
            println!("size: no {}, so no crates of {name}", file.display());
            continue;
        }
        crates.extend(
            by_crate(&files::read_to_string(&file)?)
                .into_iter()
                .filter(|(_, bytes)| *bytes >= RECORDED_CRATE)
                .map(|(krate, bytes)| Entry {
                    name: format!("{name}: {krate}"),
                    bytes,
                }),
        );
    }
    crates.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    Ok((processor, Sizes { version, parts, crates }))
}

/// The relocation map dsymutil writes into a dSYM, with the address and size of every function of the program.
fn relocations(dsym: &Path, processor: Processor, program: &str) -> PathBuf {
    // dsymutil names the folder after the architecture as LLVM does, the first part of cargo's target.
    let arch = processor.target().split('-').next().unwrap_or_default();
    // rustc names the object after the crate, whose name has underscores where the program's has hyphens.
    dsym.join("Contents/Resources/Relocations")
        .join(arch)
        .join(format!("{}.yml", program.replace('-', "_")))
}

/// The bytes of the files below `folder` without their code signatures, which only the signed bundle carries.
fn folder_bytes(folder: &Path) -> Result<u64, String> {
    if !folder.exists() {
        return Ok(0);
    }
    let mut total = 0;
    for entry in files::read_dir(folder)?.flatten() {
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| format!("{}: {e}", path.display()))?;
        if entry.file_name() == "_CodeSignature" || kind.is_symlink() {
            continue;
        }
        total += if kind.is_dir() {
            folder_bytes(&path)?
        } else {
            let bytes = files::read(&path)?;
            match slices(&bytes) {
                Ok(slices) if !slices.is_empty() => slices.iter().map(|(_, size)| size).sum(),
                _ => bytes.len() as u64,
            }
        };
    }
    Ok(total)
}

const FAT_MAGIC: u32 = 0xCAFE_BABE;
const MACHO_MAGIC_64: u32 = 0xFEED_FACF;
const LC_CODE_SIGNATURE: u32 = 0x1D;

/// The architectures of a Mach-O file with the bytes of each before its code signature; none for another file.
fn slices(bytes: &[u8]) -> Result<Vec<(&'static str, u64)>, String> {
    let be = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    if be(0) != Some(FAT_MAGIC) {
        return Ok(thin(bytes).into_iter().collect());
    }
    let count = be(4).ok_or("a fat header without its count")?;
    (0..count as usize)
        .map(|i| {
            let at = 8 + i * 20;
            let (offset, size) = (be(at + 8), be(at + 12));
            let (Some(offset), Some(size)) = (offset, size) else {
                return Err("a fat header cut short".to_string());
            };
            let slice = bytes
                .get(offset as usize..offset as usize + size as usize)
                .ok_or("a slice beyond the end of the file")?;
            thin(slice).ok_or_else(|| "a slice that is no 64-bit Mach-O".to_string())
        })
        .collect()
}

/// The architecture of a 64-bit Mach-O and its bytes before the code signature.
fn thin(bytes: &[u8]) -> Option<(&'static str, u64)> {
    let le = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if le(0)? != MACHO_MAGIC_64 {
        return None;
    }
    let arch = match le(4)? {
        0x0100_000C => "arm64",
        0x0100_0007 => "x86_64",
        _ => "other",
    };
    let mut at = 32;
    for _ in 0..le(16)? {
        let (command, size) = (le(at)?, le(at + 4)?);
        if command == LC_CODE_SIGNATURE {
            return Some((arch, u64::from(le(at + 8)?)));
        }
        at += size as usize;
    }
    Some((arch, bytes.len() as u64))
}

/// The bytes of code of each crate in a relocation map, each function counted once at its address.
fn by_crate(map: &str) -> BTreeMap<String, u64> {
    let mut seen = HashSet::new();
    let mut sizes = BTreeMap::new();
    // C objects carry no crate in their symbols' names; a recognised symbol names the library of those after it.
    let mut library: Option<String> = None;
    for line in map.lines() {
        let (Some(name), Some(address), Some(size)) = (
            field(line, "symName: "),
            field(line, "symBinAddr: 0x"),
            field(line, "symSize: 0x"),
        ) else {
            continue;
        };
        let owner = if name.starts_with("_OUTLINED_FUNCTION_") {
            "[outlined]".to_string()
        } else if let Some(krate) = rust_crate(name) {
            library = None;
            krate.to_string()
        } else {
            if let Some(found) = c_library(name) {
                library = Some(found);
            }
            library.clone().unwrap_or_else(|| "[C]".into())
        };
        if !seen.insert(address) {
            continue;
        }
        let size = u64::from_str_radix(size, 16).unwrap_or(0);
        *sizes.entry(owner).or_insert(0) += size;
    }
    sizes
}

/// The value after `key` in a line of the relocation map, up to the next comma or brace.
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = line.split_once(key)?;
    Some(rest.split([',', ' ', '}']).next()?.trim())
}

/// The library a C symbol belongs to, for those that hint at it.
fn c_library(symbol: &str) -> Option<String> {
    let name = symbol.strip_prefix('_').unwrap_or(symbol);
    if let Some(language) = name.strip_prefix("tree_sitter_") {
        let language = language.split("_external_scanner").next().unwrap_or(language);
        return Some(format!("tree-sitter-{language} (C)"));
    }
    let library = match name {
        _ if name.starts_with("sqlite3") => "sqlite3 (C)",
        _ if name.starts_with("ring_core_") => "ring (C)",
        _ if name.starts_with("ggml_") || name.starts_with("whisper_") => "whisper.cpp (C)",
        _ if name == "ts_malloc_default" || name.starts_with("ts_subtree_") || name.starts_with("ts_parser_") => {
            "tree-sitter (C)"
        }
        _ => return None,
    };
    Some(library.into())
}

/// The crate a Rust symbol's path starts in: of a v0 name (`_R…`), the first crate root, which for a method is the
/// crate of its impl and for a generic function the crate that defines it; of a legacy name its first segment.
fn rust_crate(symbol: &str) -> Option<&str> {
    let name = symbol.strip_prefix('_').unwrap_or(symbol);
    if let Some(path) = name.strip_prefix("_R") {
        return v0_crate(path.as_bytes()).and_then(|range| path.get(range));
    }
    let legacy = name.strip_prefix("_ZN")?;
    // C++ shares the prefix; only Rust ends its names in `17h<16 hex digits>E`.
    let hash = legacy.get(legacy.len().checked_sub(20)?..)?;
    let hashed = hash.starts_with("17h") && hash.ends_with('E') && hash[3..19].bytes().all(|b| b.is_ascii_hexdigit());
    if !hashed {
        return None;
    }
    let digits = legacy.bytes().take_while(u8::is_ascii_digit).count();
    let length: usize = legacy[..digits].parse().ok()?;
    legacy.get(digits..digits + length)
}

/// Where the identifier of the first crate root lies in a v0 path, following the leftmost path of nested names,
/// generic arguments and impls (https://doc.rust-lang.org/rustc/symbol-mangling/v0.html).
fn v0_crate(path: &[u8]) -> Option<std::ops::Range<usize>> {
    let mut at = 0;
    let skip_disambiguator = |at: usize| {
        if path.get(at) == Some(&b's') {
            path[at..].iter().position(|&b| b == b'_').map(|end| at + end + 1)
        } else {
            Some(at)
        }
    };
    loop {
        match path.get(at)? {
            b'N' => at += 2,
            b'I' | b'Y' => at += 1,
            b'M' | b'X' => at = skip_disambiguator(at + 1)?,
            b'C' => {
                at = skip_disambiguator(at + 1)?;
                let digits = path[at..].iter().take_while(|b| b.is_ascii_digit()).count();
                let length: usize = std::str::from_utf8(&path[at..at + digits]).ok()?.parse().ok()?;
                at += digits;
                if path.get(at) == Some(&b'_') {
                    at += 1;
                }
                return (at + length <= path.len()).then_some(at..at + length);
            }
            _ => return None,
        }
    }
}

/// The report of `measured` against `baseline`, a line each, and the names of what grew past its tolerance.
fn comparison(measured: &Sizes, baseline: &Sizes) -> (Vec<String>, Vec<String>) {
    let mut lines = vec![format!(
        "size: {} against the baseline of {}",
        measured.version.as_deref().unwrap_or("this bundle"),
        baseline.version.as_deref().unwrap_or("none")
    )];
    let mut grown = Vec::new();
    for part in &measured.parts {
        let accepted = baseline.parts.iter().find(|a| a.name == part.name);
        let (mark, base) = match accepted {
            None => ("new", String::new()),
            Some(a) if part.bytes as f64 > a.bytes as f64 * PART_TOLERANCE => {
                grown.push(part.name.clone());
                (
                    "LARGER",
                    format!(" (baseline {}, {})", megabytes(a.bytes), change(part.bytes, a.bytes)),
                )
            }
            Some(a) => (
                "ok",
                format!(" (baseline {}, {})", megabytes(a.bytes), change(part.bytes, a.bytes)),
            ),
        };
        lines.push(format!(
            "  {mark:<7} {:>10}  {}{base}",
            megabytes(part.bytes),
            part.name
        ));
    }
    if baseline.crates.is_empty() {
        for krate in measured.crates.iter().take(LISTED_CRATES) {
            lines.push(format!("  new     {:>10}  {}", kilobytes(krate.bytes), krate.name));
        }
        return (lines, grown);
    }
    let names: std::collections::BTreeSet<&str> = measured
        .crates
        .iter()
        .chain(&baseline.crates)
        .map(|c| c.name.as_str())
        .collect();
    let bytes_of = |list: &[Entry], name: &str| list.iter().find(|c| c.name == name).map_or(0, |c| c.bytes);
    let mut changes: Vec<(&str, u64, u64)> = names
        .into_iter()
        .map(|name| (name, bytes_of(&measured.crates, name), bytes_of(&baseline.crates, name)))
        .filter(|(_, now, before)| now.abs_diff(*before) >= REPORTED_CHANGE)
        .collect();
    changes.sort_by_key(|(_, now, before)| std::cmp::Reverse(now.abs_diff(*before)));
    for (name, now, before) in changes {
        let mark = if now > before + CRATE_TOLERANCE {
            grown.push(name.to_string());
            "LARGER"
        } else {
            "changed"
        };
        lines.push(format!(
            "  {mark:<7} {:>10}  {name} (baseline {}, {})",
            kilobytes(now),
            kilobytes(before),
            change(now, before)
        ));
    }
    if measured.crates.is_empty() && !baseline.crates.is_empty() {
        lines.push("  crates unmeasured: no relocation map in the dSYMs".into());
    }
    (lines, grown)
}

fn megabytes(bytes: u64) -> String {
    format!("{:.2} MB", bytes as f64 / 1e6)
}

fn kilobytes(bytes: u64) -> String {
    format!("{:.0} KB", bytes as f64 / 1e3)
}

fn change(now: u64, before: u64) -> String {
    let sign = if now >= before { "+" } else { "-" };
    let percent = if before == 0 {
        String::new()
    } else {
        format!(", {sign}{:.1} %", now.abs_diff(before) as f64 * 100.0 / before as f64)
    };
    format!("{sign}{}{percent}", kilobytes(now.abs_diff(before)))
}

#[cfg(test)]
#[path = "size_tests.rs"]
mod tests;
