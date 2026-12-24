//! Sparkle's delta updates from the last published versions, which an installed copy downloads in
//! place of the whole image; Sparkle falls back to the image when none starts from the installed version.
//!
//! Not made with Sparkle's `generate_appcast`, which writes the whole feed itself, while the deploy checks the feed
//! `updates::appcast` writes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ide_product::NAME;

use crate::github::{REPOSITORY, gh};
use crate::*;

/// From how many published versions before it `cargo xtask release --deltas` makes deltas; a deploy makes one, which
/// is done about when Apple is with the image.
pub(crate) const SOURCES: usize = 3;

/// A published version and its disk image for one processor on this Mac.
pub(crate) struct Source {
    pub(crate) version: String,
    pub(crate) image: PathBuf,
}

/// A delta update made and checked.
#[derive(Debug)]
pub(crate) struct Delta {
    pub(crate) from: String,
    pub(crate) file: PathBuf,
    /// The feed attributes `sign_update` printed; in a dry run a placeholder with the real length.
    pub(crate) signature: String,
}

/// What `create` makes the deltas to and with.
pub(crate) struct Made<'a> {
    pub(crate) version: &'a str,
    pub(crate) processor: Processor,
    /// The unpacked Sparkle release, whose `BinaryDelta` makes the deltas and `sign_update` signs them.
    pub(crate) sparkle: &'a Path,
    pub(crate) sign: bool,
    /// A folder of the processor's own, since the deltas for both are made at the same time.
    pub(crate) work: &'a Path,
}

fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(str::parse::<u64>);
    let numbers = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    parts.next().is_none().then_some(numbers)
}

/// The `count` newest of `versions` before `version`, newest first.
pub(crate) fn latest_before(versions: &[String], version: &str, count: usize) -> Vec<String> {
    let Some(release) = numbers(version) else {
        return Vec::new();
    };
    let mut earlier: Vec<(u64, u64, u64)> = versions
        .iter()
        .filter_map(|other| numbers(other))
        .filter(|other| *other < release)
        .collect();
    earlier.sort_unstable_by(|a, b| b.cmp(a));
    earlier.dedup();
    earlier
        .into_iter()
        .take(count)
        .map(|(major, minor, build)| format!("{major}.{minor}.{build}"))
        .collect()
}

/// The `count` versions `version` gets deltas from, with their images for `processor`. A notarized run takes the published releases and their
/// images from GitHub and runs before the long build, so a missing image stops it early; a dry run asks GitHub nothing
/// and takes the images `dist` keeps.
pub(crate) fn sources(
    sh: &mut dyn Shell,
    version: &str,
    count: usize,
    dry_run: bool,
    processor: Processor,
    (dist, work): (&Path, &Path),
) -> Result<Vec<Source>, String> {
    if !dry_run {
        return latest_before(&published(sh)?, version, count)
            .into_iter()
            .map(|from| {
                let image = published_image(sh, &from, processor, dist, work)?;
                Ok(Source { version: from, image })
            })
            .collect();
    }
    let kept: Vec<String> = files::read_dir(dist)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(&format!("{}-", NAME.replace(' ', "-")))?;
            let version = rest
                .strip_suffix(&format!("-{}.dmg", processor.arch()))
                .or_else(|| rest.strip_suffix(".dmg"))?;
            is_version(version).then(|| version.to_string())
        })
        .collect();
    let chosen = latest_before(&kept, version, count);
    if chosen.is_empty() {
        println!(
            "dry run without deltas for {}: {} holds no image of a version before {version}",
            processor.arch(),
            dist.display()
        );
    } else {
        println!(
            "dry run with deltas for {} from {}, as {} keeps them",
            processor.arch(),
            chosen.join(", "),
            dist.display()
        );
    }
    chosen
        .into_iter()
        .map(|from| {
            let own = dist.join(updates::image_name(&from, processor));
            let image = if own.exists() {
                own
            } else {
                own_copy(&dist.join(updates::universal_image_name(&from)), work)?
            };
            Ok(Source { version: from, image })
        })
        .collect()
}

/// A copy in `work` of a disk image for both processors, which `hdiutil` could not mount for the deltas of both at once.
fn own_copy(image: &Path, work: &Path) -> Result<PathBuf, String> {
    let copy = work
        .join("downloads")
        .join(image.file_name().ok_or("an image without a name")?);
    files::create_dir_all(copy.parent().ok_or("no downloads folder")?)?;
    files::copy(image, &copy)?;
    Ok(copy)
}

/// The versions of the published releases, without drafts.
fn published(sh: &mut dyn Shell) -> Result<Vec<String>, String> {
    let listed = sh.stdout(&mut gh(&[
        "release",
        "list",
        "--repo",
        REPOSITORY,
        "--limit",
        "1000",
        "--json",
        "tagName,isDraft",
        "--jq",
        ".[] | select(.isDraft | not) | .tagName",
    ]))?;
    Ok(listed
        .lines()
        .filter_map(|tag| tag.trim().strip_prefix('v'))
        .filter(|version| is_version(version))
        .map(str::to_string)
        .collect())
}

/// The published image of `version` for `processor`, or the one for both a version before the split has, from `dist` if it holds that very file and downloaded otherwise: `dist` may hold
/// another build of it, which a notarized run without a deploy leaves there, and a delta from that would not apply to
/// the installed copies.
fn published_image(
    sh: &mut dyn Shell,
    version: &str,
    processor: Processor,
    dist: &Path,
    work: &Path,
) -> Result<PathBuf, String> {
    let (own, universal) = (
        updates::image_name(version, processor),
        updates::universal_image_name(version),
    );
    let tag = format!("v{version}");
    let query = format!(r#".assets[] | select(.name == "{own}" or .name == "{universal}") | "\(.name) \(.digest)""#);
    let listed = sh.stdout(&mut gh(&[
        "release", "view", &tag, "--repo", REPOSITORY, "--json", "assets", "--jq", &query,
    ]))?;
    let digest = |name: &str| {
        listed
            .lines()
            .find_map(|line| line.strip_prefix(name)?.trim().strip_prefix("sha256:"))
    };
    let (name, wanted) = digest(&own)
        .map(|wanted| (&own, wanted))
        .or_else(|| digest(&universal).map(|wanted| (&universal, wanted)))
        .ok_or_else(|| format!("GitHub names no SHA-256 of {own} or {universal} in the release {tag}"))?;
    let local = dist.join(name);
    if local.is_file() && updates::sha256(sh, &local)? == wanted {
        return if *name == universal {
            own_copy(&local, work)
        } else {
            Ok(local)
        };
    }
    let downloads = work.join("downloads");
    files::create_dir_all(&downloads)?;
    println!("downloading {name} from the release {tag}");
    sh.run(
        gh(&[
            "release",
            "download",
            &tag,
            "--repo",
            REPOSITORY,
            "--pattern",
            name,
            "--clobber",
            "--dir",
        ])
        .arg(&downloads),
    )?;
    let fetched = downloads.join(name);
    let actual = updates::sha256(sh, &fetched)?;
    if actual != wanted {
        return Err(format!(
            "{name} of {tag} downloaded with SHA-256 {actual}, GitHub names {wanted}"
        ));
    }
    Ok(fetched)
}

/// The deltas from each of `sources` to the app in `image`, each checked by applying it and signed unless a dry run.
pub(crate) fn create(sh: &mut dyn Shell, image: &Path, sources: &[Source], made: &Made) -> Result<Vec<Delta>, String> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let new = made.work.join("mounts/new");
    let patches = mounted(sh, image, &new, |sh, new| {
        let app = new.join(format!("{NAME}.app"));
        let mut patches = Vec::new();
        for source in sources {
            if let Some(file) = patch(sh, source, &app, made)? {
                patches.push((source.version.clone(), file));
            }
        }
        Ok(patches)
    })?;
    patches
        .into_iter()
        .map(|(from, file)| {
            let signature = if made.sign {
                updates::sign_update(sh, made.sparkle, &file)?.trim().to_string()
            } else {
                updates::unsigned(&file)?
            };
            Ok(Delta { from, file, signature })
        })
        .collect()
}

/// Moves the deltas for `processor` into the release folder `out`, in place of those to `version` an earlier run left
/// there, and returns their feed entries.
pub(crate) fn place<'a>(
    out: &Path,
    (version, processor): (&str, Processor),
    releases: &str,
    deltas: &'a [Delta],
) -> Result<Vec<updates::DeltaEntry<'a>>, String> {
    for entry in files::read_dir(out)?.flatten() {
        let name = entry.file_name();
        if updates::delta_source(&name.to_string_lossy(), version).is_some_and(|(of, _)| of == processor) {
            files::remove_file(entry.path())?;
        }
    }
    deltas
        .iter()
        .map(|delta| {
            // Copied rather than renamed: target/ may be a link to another volume.
            files::copy(
                &delta.file,
                out.join(updates::delta_name(&delta.from, version, processor)),
            )?;
            files::remove_file(&delta.file)?;
            Ok(updates::DeltaEntry {
                from: &delta.from,
                url: updates::delta_url(releases, &delta.from, version, processor),
                signature: &delta.signature,
            })
        })
        .collect()
}

/// None if the old app's Sparkle applies no delta `BinaryDelta` makes.
fn patch(sh: &mut dyn Shell, source: &Source, new: &Path, made: &Made) -> Result<Option<PathBuf>, String> {
    let mount = made.work.join("mounts").join(&source.version);
    mounted(sh, &source.image, &mount, |sh, mount| {
        let old = mount.join(format!("{NAME}.app"));
        let Some(format) = delta_format(sh, &old)? else {
            println!(
                "no delta from {}: its Sparkle applies none BinaryDelta makes",
                source.version
            );
            return Ok(None);
        };
        let file = made
            .work
            .join(updates::delta_name(&source.version, made.version, made.processor));
        let tool = made.sparkle.join("bin/BinaryDelta");
        println!(
            "making the delta from {} to {} for {}",
            source.version,
            made.version,
            made.processor.arch()
        );
        let mut formats = vec![format];
        if format > OLDEST_FORMAT {
            formats.push(OLDEST_FORMAT);
        }
        for (attempt, format) in formats.iter().enumerate() {
            match make_and_apply(sh, &tool, *format, (&old, new), &file, made.work) {
                Ok(()) => return Ok(Some(file)),
                Err(why) if attempt + 1 < formats.len() => println!(
                    "the format {format} delta from {} did not apply ({why}); making it in format {OLDEST_FORMAT}",
                    source.version
                ),
                Err(why) => return Err(why),
            }
        }
        Ok(None)
    })
}

/// Makes the delta from `old` to `new` in `format` and applies it, which compares the patched app with the new one's
/// checksum in the delta, as Sparkle does.
fn make_and_apply(
    sh: &mut dyn Shell,
    tool: &Path,
    format: u32,
    (old, new): (&Path, &Path),
    file: &Path,
    work: &Path,
) -> Result<(), String> {
    if file.exists() {
        files::remove_file(file)?;
    }
    sh.run(
        Command::new(tool)
            .args(["create", "--version", &format.to_string()])
            .arg(old)
            .arg(new)
            .arg(file),
    )?;
    let applied = work.join("applied").join(format!("{NAME}.app"));
    if applied.exists() {
        files::remove_dir_all(&applied)?;
    }
    files::create_dir_all(work.join("applied"))?;
    let outcome = sh.run(Command::new(tool).arg("apply").arg(old).arg(&applied).arg(file));
    if applied.exists() {
        files::remove_dir_all(&applied)?;
    }
    outcome
}

fn delta_format(sh: &mut dyn Shell, app: &Path) -> Result<Option<u32>, String> {
    let plist = updates::framework(app).join("Versions/B/Resources/Info.plist");
    if !plist.exists() {
        return Ok(None);
    }
    let version = sh.stdout(
        Command::new("plutil")
            .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
            .arg(&plist),
    )?;
    Ok(format_for(version.trim()))
}

/// Sparkle 2.10.1 makes format 4 deltas of some binaries that fail to apply, while format 3 of the same apps does.
const OLDEST_FORMAT: u32 = 3;

/// Format 4 needs Sparkle 2.7, format 3 Sparkle 2.1, as Sparkle's documentation of delta updates lists them.
fn format_for(sparkle: &str) -> Option<u32> {
    let mut parts = sparkle.split('.').map(|part| part.parse::<u32>().ok());
    let version = (parts.next().flatten()?, parts.next().flatten().unwrap_or(0));
    match version {
        (major, minor) if (major, minor) >= (2, 7) => Some(4),
        (major, minor) if (major, minor) >= (2, 1) => Some(3),
        _ => None,
    }
}

/// Runs `work` on `image` mounted read-only at `mount`. An image the owner already has mounted elsewhere is read where
/// it is and left mounted, since `hdiutil` refuses to attach it a second time.
fn mounted<T>(
    sh: &mut dyn Shell,
    image: &Path,
    mount: &Path,
    work: impl FnOnce(&mut dyn Shell, &Path) -> Result<T, String>,
) -> Result<T, String> {
    let info = sh.stdout(Command::new("hdiutil").arg("info"))?;
    if let Some(elsewhere) = existing_mount(&info, image) {
        return work(sh, &elsewhere);
    }
    if is_mount_point(mount) {
        let _ = sh.run(
            Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(mount)
                .stdout(Stdio::null()),
        );
    }
    files::create_dir_all(mount)?;
    sh.run(
        Command::new("hdiutil")
            .args([
                "attach",
                "-readonly",
                "-nobrowse",
                "-noverify",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(mount)
            .arg(image)
            .stdout(Stdio::null()),
    )?;
    let done = work(sh, mount);
    let detached = sh.run(Command::new("hdiutil").arg("detach").arg(mount).stdout(Stdio::null()));
    match (done, detached) {
        (Ok(done), detached) => detached.map(|()| done),
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(detaching)) => Err(format!("{error}\nand detaching {}: {detaching}", image.display())),
    }
}

/// Whether something is mounted at `path`, unlike an empty folder an earlier run left behind.
fn is_mount_point(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let parent = path.parent().unwrap_or(path);
    match (std::fs::metadata(path), std::fs::metadata(parent)) {
        (Ok(at), Ok(above)) => at.dev() != above.dev(),
        _ => false,
    }
}

/// Where `hdiutil info` says `image` is mounted, if it is.
fn existing_mount(info: &str, image: &Path) -> Option<PathBuf> {
    let wanted = std::fs::canonicalize(image).unwrap_or_else(|_| image.to_path_buf());
    info.split("================================================")
        .find(|block| {
            block.lines().any(|line| {
                line.strip_prefix("image-path")
                    .and_then(|rest| rest.trim_start().strip_prefix(':'))
                    .is_some_and(|path| Path::new(path.trim()) == wanted)
            })
        })?
        .lines()
        .filter_map(|line| line.rsplit('\t').next())
        .map(str::trim)
        .find(|last| last.starts_with('/') && !last.starts_with("/dev/"))
        .map(PathBuf::from)
}

#[cfg(test)]
#[path = "delta_tests.rs"]
mod tests;
