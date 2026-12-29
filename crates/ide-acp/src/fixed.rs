//! Agents at versions this build names with their checksums, for work that may start no other program
//! (docs/phase-42.md, E652). They lie apart from the agents the user installs, and none of them updates itself.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ide_core::diag::{report, unless_missing};

use crate::install::{InstallError, Installer, Progress, inside, plain_name};
use crate::installs::Installs;

/// What the folder of an attempt is named after, before the process that made it.
const ATTEMPT: &str = ".new-";

/// One version of an agent for one system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixed {
    pub id: String,
    pub version: String,
    pub url: String,
    /// Of what `url` gives.
    pub sha256: String,
    /// What is kept of it, first the program to start.
    pub programs: Vec<Program>,
}

/// A program of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Its place in the archive, or its name where the download is the program itself.
    pub place: String,
    pub sha256: String,
}

impl Program {
    fn name(&self) -> &str {
        self.place.rsplit('/').next().unwrap_or_default()
    }
}

/// The digest of the download and those of the programs in it.
struct Pin {
    os: &'static str,
    arch: &'static str,
    version: &'static str,
    /// What the vendor calls the file for this system.
    file: &'static str,
    sha256: &'static str,
    programs: &'static [(&'static str, &'static str)],
}

/// From the `manifest.json` of each release.
const CLAUDE: [Pin; 4] = [
    Pin {
        os: "macos",
        arch: "aarch64",
        version: "2.1.358",
        file: "darwin-arm64/claude",
        sha256: "82c0947e258f28cc8531d6d37fb367f06f2731c9bc06368a54038250c34b8d89",
        programs: &[(
            "claude",
            "82c0947e258f28cc8531d6d37fb367f06f2731c9bc06368a54038250c34b8d89",
        )],
    },
    Pin {
        os: "macos",
        arch: "x86_64",
        version: "2.1.358",
        file: "darwin-x64/claude",
        sha256: "eecc86ad5372e942031159798bd6a37d2652a57fc750fabde95469ee72310870",
        programs: &[(
            "claude",
            "eecc86ad5372e942031159798bd6a37d2652a57fc750fabde95469ee72310870",
        )],
    },
    Pin {
        os: "linux",
        arch: "aarch64",
        version: "2.1.346",
        file: "linux-arm64/claude",
        sha256: "da5e5a2b886c5d1322ceaeb7f187007f7fb43bed5420e570d8de7f136d2f9efb",
        programs: &[(
            "claude",
            "da5e5a2b886c5d1322ceaeb7f187007f7fb43bed5420e570d8de7f136d2f9efb",
        )],
    },
    Pin {
        os: "linux",
        arch: "x86_64",
        version: "2.1.346",
        file: "linux-x64/claude",
        sha256: "b76dfbed1b73751a5485bb8d44ea15325854909ac82010a77143b6210c220d06",
        programs: &[(
            "claude",
            "b76dfbed1b73751a5485bb8d44ea15325854909ac82010a77143b6210c220d06",
        )],
    },
];

/// The archives as in `codex-package_SHA256SUMS`; the programs are the two npm's package has as well.
const CODEX: [Pin; 4] = [
    Pin {
        os: "macos",
        arch: "aarch64",
        version: "0.180.0",
        file: "codex-package-aarch64-apple-darwin.tar.gz",
        sha256: "5f97f7d00c22de7823bfd2da5561a0f76c444749b7b0917fd6ffaa33831934b1",
        programs: &[
            (
                "bin/codex",
                "80203a1d83c9e8ec14ae4089f33adc3cd0d9df1007498cb129f14b2fe811316c",
            ),
            (
                "bin/codex-code-mode-host",
                "00038cc642d3e9ffe1d0418f984aa3c2947639db734116958d767293149fecad",
            ),
        ],
    },
    Pin {
        os: "macos",
        arch: "x86_64",
        version: "0.180.0",
        file: "codex-package-x86_64-apple-darwin.tar.gz",
        sha256: "e3f772f590c2faf3bfee44c96b3c24f6491cc5b142356a32a567110afede27de",
        programs: &[
            (
                "bin/codex",
                "7ce6b3eb5897d4606b5640a6ebafd35ff8dc991108843feff05ce29abb081eaa",
            ),
            (
                "bin/codex-code-mode-host",
                "bb3f80ed65793296411add88f6a63786db9e0f8032cf254c5351b68b69edbeac",
            ),
        ],
    },
    Pin {
        os: "linux",
        arch: "aarch64",
        version: "0.180.0",
        file: "codex-package-aarch64-unknown-linux-musl.tar.gz",
        sha256: "bb96fb69894e0047233cb116a231cb14048c48245dd3a78cc4133925e5c580d8",
        programs: &[
            (
                "bin/codex",
                "d18547f82cd1c96d6610efd397cf313a64da3803bc2ee037fe20002ff65d624e",
            ),
            (
                "bin/codex-code-mode-host",
                "5b04ca9d454276596cfe9eae0b86122f6ce48cf999162dd72de374df59745773",
            ),
        ],
    },
    Pin {
        os: "linux",
        arch: "x86_64",
        version: "0.180.0",
        file: "codex-package-x86_64-unknown-linux-musl.tar.gz",
        sha256: "2cb8bcc392ab7d5a18e767bbd7350fbd88d499ada25d6ba7baaf33dc10b70cb2",
        programs: &[
            (
                "bin/codex",
                "046cfe6da4cb02263537141873d63f8a7b457062aabc4a47d99a08c37ccec51b",
            ),
            (
                "bin/codex-code-mode-host",
                "9bfdaf2e6b076332cef23bc463e7546688400a5cb2ea9ccce45d31c0be907012",
            ),
        ],
    },
];

/// The archives as in the release's `SHA256SUMS`.
const OPENCODE: [Pin; 4] = [
    Pin {
        os: "macos",
        arch: "aarch64",
        version: "2.5.1",
        file: "opencode-darwin-arm64.zip",
        sha256: "f24bb17c7176a9064827b5098d953583aed4df89b01432ae99abfe3e6068e5ca",
        programs: &[(
            "opencode",
            "4f257ba99f62159f66a449b3142b094789a65b24cdfc6954aecb4d707dd3bd05",
        )],
    },
    Pin {
        os: "macos",
        arch: "x86_64",
        version: "2.5.1",
        file: "opencode-darwin-x64.zip",
        sha256: "efc0f085c91830c1de26c9022b1e0f4e620695a66f0ff4dc6070afa0236d14a2",
        programs: &[(
            "opencode",
            "2597d42cb7b5397ffa2616a1ddc169574b187d5bdc4aa8319d8f257ff3afb4d8",
        )],
    },
    Pin {
        os: "linux",
        arch: "aarch64",
        version: "2.5.1",
        file: "opencode-linux-arm64.tar.gz",
        sha256: "6afc1b953127381518082622e338aec53d4f11f4840d99c3123e3b8845f23372",
        programs: &[(
            "opencode",
            "4b96d3cd2390ee0479eb9214510a3885b144f7d61f25cbfe913afa12bb58efd3",
        )],
    },
    Pin {
        os: "linux",
        arch: "x86_64",
        version: "2.5.1",
        file: "opencode-linux-x64.tar.gz",
        sha256: "44fb9fb3de611c98ea42a1f5b5fc016952044f69afafd392b86f867b64291def",
        programs: &[(
            "opencode",
            "68a16c6e3c1ee6d1872bfdc8d5f42aeedfed863cfff3fc4a69e895678d9e025b",
        )],
    },
];

impl Fixed {
    /// Agent `id`, one of `claude`, `codex` and `opencode`, for this system; none where its vendor has nothing for it.
    pub fn of(id: &str) -> Option<Fixed> {
        Fixed::on(id, std::env::consts::OS, std::env::consts::ARCH)
    }

    fn on(id: &str, os: &str, arch: &str) -> Option<Fixed> {
        let pins = match id {
            "claude" => &CLAUDE,
            "codex" => &CODEX,
            "opencode" => &OPENCODE,
            _ => return None,
        };
        let pin = pins.iter().find(|pin| pin.os == os && pin.arch == arch)?;
        let (version, file) = (pin.version, pin.file);
        let url = match id {
            "claude" => format!("https://downloads.claude.ai/claude-code-releases/{version}/{file}"),
            "codex" => format!("https://github.com/openai/codex/releases/download/rust-v{version}/{file}"),
            _ => format!("https://github.com/anomalyco/opencode/releases/download/v{version}/{file}"),
        };
        let programs = pin.programs.iter().map(|(place, sha256)| Program {
            place: (*place).to_owned(),
            sha256: (*sha256).to_owned(),
        });
        Some(Fixed {
            id: id.to_owned(),
            version: version.to_owned(),
            url,
            sha256: pin.sha256.to_owned(),
            programs: programs.collect(),
        })
    }

    /// Whether every program in `folder` is the one this names.
    fn matches(&self, folder: &Path) -> io::Result<bool> {
        for program in &self.programs {
            let path = folder.join(program.name());
            match fs::symlink_metadata(&path) {
                Ok(found) if found.is_file() => {}
                Ok(_) => return Ok(false),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(error),
            }
            if ide_net::digest(&path)? != program.sha256 {
                return Ok(false);
            }
        }
        Ok(!self.programs.is_empty())
    }
}

impl Installs {
    /// The program of `fixed` once every file of it was read and found to be the one it names; none where it is
    /// missing or another.
    pub fn checked(&self, fixed: &Fixed) -> Option<PathBuf> {
        let folder = self.version_folder(&fixed.id, &fixed.version);
        let matches = fixed.matches(&folder).unwrap_or_else(|error| {
            report("checking an installed agent", error);
            false
        });
        let program = fixed.programs.first().filter(|_| matches)?;
        Some(folder.join(program.name()))
    }

    /// Whether something lies where the program of `fixed` belongs, without a look at what it is.
    pub fn has(&self, fixed: &Fixed) -> bool {
        self.version_folder(&fixed.id, &fixed.version).is_dir()
    }
}

/// The folder of one attempt, which goes with it.
struct Attempt(PathBuf);

impl Drop for Attempt {
    fn drop(&mut self) {
        unless_missing("removing an attempt to install", &self.0, fs::remove_dir_all(&self.0));
    }
}

impl Installer {
    /// Downloads `fixed`, puts its programs in place of what lies there, and removes the agent's other versions; one
    /// attempt for an agent at a time in this process.
    pub fn fetch(&self, fixed: &Fixed, progress: &dyn Fn(Progress)) -> Result<PathBuf, InstallError> {
        if let Some(name) = [&fixed.id, &fixed.version].into_iter().find(|name| !plain_name(name)) {
            return Err(InstallError::Unusable(format!("{name} leaves its folder")));
        }
        let agent = self.installs.folder(&fixed.id);
        fs::create_dir_all(&agent)?;
        sweep(&agent)?;
        let attempt = Attempt(agent.join(format!("{ATTEMPT}{}", std::process::id())));
        let [unpacked, ready] = ["unpacked", "ready"].map(|name| attempt.0.join(name));
        for folder in [&attempt.0, &unpacked, &ready] {
            fs::create_dir(folder)?;
        }
        let name = fixed.url.rsplit('/').next().unwrap_or_default();
        let file = attempt.0.join(format!("download-{name}"));
        let actual = self.download(&fixed.url, &file, progress)?;
        if actual != fixed.sha256 {
            return Err(InstallError::Checksum {
                expected: fixed.sha256.clone(),
                actual,
            });
        }
        progress(Progress::Unpacking);
        if name.ends_with(".zip") || name.ends_with(".tar.gz") {
            self.unpack(&file, &unpacked)?;
        } else if let [program] = fixed.programs.as_slice() {
            fs::rename(&file, unpacked.join(program.name()))?;
        }
        for program in &fixed.programs {
            let place = &program.place;
            let from = inside(&unpacked, place).filter(|path| path.is_file());
            let from = from.ok_or_else(|| InstallError::Unusable(format!("{place} is not in the archive")))?;
            let to = ready.join(program.name());
            fs::rename(from, &to)?;
            runs_only(&to)?;
        }
        if !fixed.matches(&ready)? {
            return Err(InstallError::Unusable(format!(
                "{name} holds other programs than expected"
            )));
        }
        let target = self.installs.version_folder(&fixed.id, &fixed.version);
        match fs::rename(&target, attempt.0.join("before")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => fs::rename(&ready, &target)?,
        }
        if let Err(error) = self
            .installs
            .remove_all_but(&fixed.id, std::slice::from_ref(&fixed.version))
        {
            report("removing an agent's other versions", error);
        }
        let program = fixed.programs.first().map(|program| target.join(program.name()));
        program.ok_or_else(|| InstallError::Unusable(format!("{} names no program", fixed.id)))
    }
}

/// Removes what attempts of this process, or of one that is gone, left in `agent`.
fn sweep(agent: &Path) -> io::Result<()> {
    for entry in fs::read_dir(agent)? {
        let entry = entry?;
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|name| name.strip_prefix(ATTEMPT)?.parse::<u32>().ok());
        if pid.is_some_and(|pid| pid == std::process::id() || !ide_core::system::exists(pid)) {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// Lets nobody write the program at `path`.
fn runs_only(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Through a link this would change a file elsewhere.
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other(format!("{} is no file", path.display())));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o555))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_is_named_for_each_system_with_whole_digests() {
        let is_digest = |text: &str| text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        let mut urls = std::collections::BTreeSet::new();
        for id in ["claude", "codex", "opencode"] {
            for os in ["macos", "linux"] {
                for arch in ["aarch64", "x86_64"] {
                    let fixed = Fixed::on(id, os, arch).unwrap();
                    assert!(fixed.url.starts_with("https://") && fixed.url.contains(&fixed.version));
                    assert!(is_digest(&fixed.sha256), "{fixed:?}");
                    assert!(
                        fixed.programs.iter().all(|program| is_digest(&program.sha256)),
                        "{fixed:?}"
                    );
                    assert_eq!(fixed.programs[0].name(), id);
                    assert!(urls.insert(fixed.url), "one download for each system");
                }
            }
        }
        assert_eq!(Fixed::on("claude", "windows", "x86_64"), None);
        assert_eq!(Fixed::on("gemini", "linux", "x86_64"), None);
    }
}
