//! The compiled shaders and render pipelines, kept between starts in a Metal binary archive in the app's cache folder:
//! no Metal compiler is at hand to ship a compiled library, so a start whose Metal cache went cold would compile the
//! shaders from their source and every pipeline for the GPU again. A written archive also loads as the library of the
//! functions it holds. A hash of the shaders, the GPU and the system names the file, so a change of any of them begins
//! a new one.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_core::LockIgnoringPoison;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSArray, NSError, NSProcessInfo, NSString, NSURL};
use objc2_metal::{
    MTLBinaryArchive, MTLBinaryArchiveDescriptor, MTLDevice, MTLLibrary, MTLPipelineOption,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState,
};

/// What the names of the archives begin with.
const PREFIX: &str = "pipelines-";

pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

pub(crate) type Library = Retained<ProtocolObject<dyn MTLLibrary>>;

/// The archive, which `Archive` hands to one thread at a time.
struct Held(Retained<ProtocolObject<dyn MTLBinaryArchive>>);

// SAFETY: Metal objects belong to no thread, and `Archive` reaches this one only while it holds its mutex.
unsafe impl Send for Held {}

/// A binary archive of render pipelines and the file it is kept in.
pub(crate) struct Archive {
    held: Mutex<Held>,
    path: PathBuf,
    /// Whether it came from its file, written by an earlier start.
    kept: bool,
}

impl Archive {
    /// The archive in `dir` for `device` and the shaders `sources`, as last written, else an empty one; none where
    /// Metal makes none.
    pub(crate) fn open(device: &ProtocolObject<dyn MTLDevice>, dir: &Path, sources: &[&str]) -> Option<Archive> {
        let path = dir.join(format!("{PREFIX}{:016x}", key(device, sources)));
        let descriptor = MTLBinaryArchiveDescriptor::new();
        let kept = path.is_file();
        if kept {
            descriptor.setUrl(Some(&url(&path)));
        }
        let made = match device.newBinaryArchiveWithDescriptor_error(&descriptor) {
            // A file Metal no longer reads is begun anew.
            Err(_) if kept => {
                descriptor.setUrl(None);
                device
                    .newBinaryArchiveWithDescriptor_error(&descriptor)
                    .map(|archive| (archive, false))
            }
            made => made.map(|archive| (archive, kept)),
        };
        match made {
            Ok((archive, kept)) => Some(Archive {
                held: Mutex::new(Held(archive)),
                path,
                kept,
            }),
            Err(error) => {
                ide_core::diag::report("making an archive of compiled pipelines", error.localizedDescription());
                None
            }
        }
    }

    /// The library of the archive's file where an earlier start wrote it with the functions `names`, compiled from
    /// the same shaders.
    fn library(&self, device: &ProtocolObject<dyn MTLDevice>, names: &[&str]) -> Option<Library> {
        if !self.kept {
            return None;
        }
        let library = device.newLibraryWithURL_error(&url(&self.path)).ok()?;
        let held = library.functionNames();
        let complete = names
            .iter()
            .all(|name| held.iter().any(|function| function.to_string() == *name));
        complete.then_some(library)
    }

    /// The pipeline `descriptor` describes: loaded from the archive where it holds it, else compiled for the GPU and
    /// kept in the archive for the next start.
    pub(crate) fn pipeline(
        &self,
        device: &ProtocolObject<dyn MTLDevice>,
        descriptor: &MTLRenderPipelineDescriptor,
    ) -> Result<Pipeline, Retained<NSError>> {
        let held = self.held.lock_ignoring_poison();
        descriptor.setBinaryArchives(Some(&NSArray::from_slice(&[&*held.0])));
        let loaded = device.newRenderPipelineStateWithDescriptor_options_reflection_error(
            descriptor,
            MTLPipelineOption::FailOnBinaryArchiveMiss,
            None,
        );
        if let Ok(pipeline) = loaded {
            return Ok(pipeline);
        }
        let pipeline = device.newRenderPipelineStateWithDescriptor_error(descriptor)?;
        let kept = held
            .0
            .addRenderPipelineFunctionsWithDescriptor_error(descriptor)
            .map_err(|error| io::Error::other(error.localizedDescription().to_string()))
            .and_then(|()| self.write(&held.0));
        if let Err(error) = kept {
            ide_core::diag::report("keeping a compiled pipeline for the next start", error);
        }
        Ok(pipeline)
    }

    /// Writes `archive` beside its file and moves it in place, then removes the archives of other shaders, GPUs or
    /// systems.
    fn write(&self, archive: &ProtocolObject<dyn MTLBinaryArchive>) -> io::Result<()> {
        let dir = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("an archive without a folder"))?;
        std::fs::create_dir_all(dir)?;
        let written = self.path.with_extension(format!("{}.tmp", std::process::id()));
        archive
            .serializeToURL_error(&url(&written))
            .map_err(|error| io::Error::other(error.localizedDescription().to_string()))?;
        std::fs::rename(&written, &self.path)?;
        for entry in std::fs::read_dir(dir)?.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(PREFIX) && !name.contains('.') && entry.path() != self.path {
                let old = entry.path();
                ide_core::diag::unless_missing(
                    "removing an archive of compiled pipelines",
                    &old,
                    std::fs::remove_file(&old),
                );
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

/// The library of `source` with the functions `names`: from `archive` where it holds them, else compiled.
pub(crate) fn library(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&Archive>,
    source: &str,
    names: &[&str],
) -> Result<Library, Retained<NSError>> {
    match archive.and_then(|archive| archive.library(device, names)) {
        Some(library) => Ok(library),
        None => device.newLibraryWithSource_options_error(&NSString::from_str(source), None),
    }
}

/// The pipeline of `descriptor`, kept in `archive` where there is one.
pub(crate) fn pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&Archive>,
    descriptor: &MTLRenderPipelineDescriptor,
) -> Result<Pipeline, Retained<NSError>> {
    match archive {
        Some(archive) => archive.pipeline(device, descriptor),
        None => device.newRenderPipelineStateWithDescriptor_error(descriptor),
    }
}

fn url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// FNV-1a over `sources`, the GPU's name and the system's version with its build.
fn key(device: &ProtocolObject<dyn MTLDevice>, sources: &[&str]) -> u64 {
    let system = NSProcessInfo::processInfo().operatingSystemVersionString().to_string();
    let gpu = device.name().to_string();
    let parts = sources.iter().copied().chain([gpu.as_str(), system.as_str()]);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
