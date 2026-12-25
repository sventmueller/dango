//! Tools that come as files of a release: a program as it is, compressed, or an archive with a folder of files.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use ide_net::Cancel;
use ide_net::install::{InstallError, Step};
use ide_net::unpack::{self, Limits, Links};
use ide_tools::{Pack, Pin};

use super::{Installer, Run};
use crate::installed::Staging;

const LIMITS: Limits = Limits {
    bytes: 2 * 1024 * 1024 * 1024,
    entries: 100_000,
};

impl Installer {
    /// Downloads the file of `pin` for this Mac, checks it and unpacks it into `made`.
    pub(super) fn archive(
        &self,
        pin: &Pin,
        pack: Pack,
        staging: &Staging,
        made: &Path,
        run: &mut Run,
    ) -> Result<(), InstallError> {
        let arch = std::env::consts::ARCH;
        let file = pin
            .origin
            .file(arch)
            .ok_or_else(|| InstallError::Network(format!("{} {} has no download for {arch}", pin.name, pin.version)))?;
        let packed = staging.0.join("download");
        self.download_checked(file.url, file.sha256, &packed, run)?;
        run.step(Step::Unpacking);
        let program = made.join(pin.program);
        match pack {
            Pack::Program => fs::rename(&packed, &program)?,
            Pack::Gzip => gunzip(&packed, &program, run.cancel)?,
            Pack::TarGz => return untar(&packed, made, file.top, run.cancel),
        }
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        Ok(())
    }
}

/// Unpacks the compressed archive at `packed` into `into`, without its folder `top`.
pub(super) fn untar(packed: &Path, into: &Path, top: Option<&str>, cancel: &Cancel) -> Result<(), InstallError> {
    let mut archive = flate2::read::GzDecoder::new(File::open(packed)?);
    unpack::unpack(&mut archive, into, top, Links::Make, LIMITS, cancel)
}

fn gunzip(from: &Path, to: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let mut decoder = flate2::read::GzDecoder::new(File::open(from)?).take(LIMITS.bytes);
    let mut out = File::create(to)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        if cancel.is_cancelled() {
            return Err(InstallError::Cancelled);
        }
        let n = decoder.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        out.write_all(&buffer[..n])?;
    }
    out.sync_all()?;
    Ok(())
}
