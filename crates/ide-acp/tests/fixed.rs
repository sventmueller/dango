//! Agents at a fixed version, from a stand-in for the network: only the bytes the build names count, on the way in and
//! before each start.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_acp::fixed::{Fixed, Program};
use ide_acp::install::InstallError;
use ide_acp::{Installer, Installs};
use ide_core::testing::{Scratch, scratch};
use ide_net::{Download, Net};
use ide_process::Supervisor;
use sha2::{Digest, Sha256};

/// Gives the same for every address.
struct Gives(Vec<u8>);

impl Net for Gives {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Ok(Download {
            length: None,
            body: Box::new(io::Cursor::new(self.0.clone())),
        })
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

const MAIN: &[u8] = b"#!/bin/sh\necho main\n";
const HELPER: &[u8] = b"#!/bin/sh\necho helper\n";

/// An archive with the two programs and one more file, and what a build would name of it.
fn packed(dir: &Path) -> (Vec<u8>, Fixed) {
    let from = dir.join("from");
    std::fs::create_dir_all(from.join("bin")).unwrap();
    std::fs::write(from.join("bin/agent"), MAIN).unwrap();
    std::fs::write(from.join("bin/agent-host"), HELPER).unwrap();
    std::fs::write(from.join("extra"), "not wanted").unwrap();
    let file = dir.join("agent.tar.gz");
    let mut tar = std::process::Command::new("/usr/bin/tar");
    tar.arg("-czf").arg(&file).arg("-C").arg(&from).args(["bin", "extra"]);
    assert!(tar.status().unwrap().success());
    let bytes = std::fs::read(&file).unwrap();
    let program = |place: &str, content: &[u8]| Program {
        place: place.into(),
        sha256: sha(content),
    };
    let fixed = Fixed {
        id: "agent".into(),
        version: "1.2.3".into(),
        url: "https://example.test/agent.tar.gz".into(),
        sha256: sha(&bytes),
        programs: vec![program("bin/agent", MAIN), program("bin/agent-host", HELPER)],
    };
    (bytes, fixed)
}

fn fetch(dir: &Scratch, bytes: &[u8], fixed: &Fixed) -> (Result<PathBuf, InstallError>, Installs) {
    let installs = Installs::new(dir.join("agents"));
    let env = ide_agent_core::testing::env(&[]);
    let installer = Installer::new(
        &Supervisor::new(),
        env,
        installs.clone(),
        Arc::new(Gives(bytes.to_vec())),
    );
    (installer.fetch(fixed, &|_| {}), installs)
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries.map(|entry| entry.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn only_the_named_programs_are_kept_and_an_older_version_goes() {
    let dir = scratch("fixed-kept");
    let (bytes, fixed) = packed(&dir);
    for left in ["0.9.0", &format!(".new-{}", i32::MAX)] {
        std::fs::create_dir_all(dir.join("agents/agent").join(left)).unwrap();
    }
    let (program, installs) = fetch(&dir, &bytes, &fixed);
    let program = program.unwrap();
    assert_eq!(program, dir.join("agents/agent/1.2.3/agent"));
    assert_eq!(installs.checked(&fixed), Some(program.clone()));
    assert_eq!(names(program.parent().unwrap()), ["agent", "agent-host"]);
    assert_eq!(names(&dir.join("agents/agent")), ["1.2.3"]);
    let mode = std::fs::metadata(&program).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o555);
}

#[test]
fn a_download_that_is_the_program_itself_is_not_unpacked() {
    let dir = scratch("fixed-plain");
    let fixed = Fixed {
        id: "agent".into(),
        version: "1.2.3".into(),
        url: "https://example.test/1.2.3/agent".into(),
        sha256: sha(MAIN),
        programs: vec![Program {
            place: "agent".into(),
            sha256: sha(MAIN),
        }],
    };
    let (program, installs) = fetch(&dir, MAIN, &fixed);
    assert_eq!(std::fs::read(program.unwrap()).unwrap(), MAIN);
    assert!(installs.checked(&fixed).is_some());
}

#[test]
fn other_bytes_than_the_named_ones_are_never_put_in_place() {
    let dir = scratch("fixed-refused");
    let (bytes, fixed) = packed(&dir);
    let mut other = bytes.clone();
    other.push(0);
    let (refused, installs) = fetch(&dir, &other, &fixed);
    assert!(matches!(refused, Err(InstallError::Checksum { .. })), "{refused:?}");
    assert!(!installs.has(&fixed));
    let mut misnamed = fixed.clone();
    misnamed.programs[1].sha256 = sha(b"something else");
    let (refused, installs) = fetch(&dir, &bytes, &misnamed);
    assert!(matches!(refused, Err(InstallError::Unusable(_))), "{refused:?}");
    assert!(!installs.has(&misnamed));
    assert!(names(&dir.join("agents/agent")).is_empty(), "nothing is left behind");
}

#[test]
fn a_program_changed_after_its_installation_does_not_count_until_it_is_fetched_again() {
    let dir = scratch("fixed-changed");
    let (bytes, fixed) = packed(&dir);
    let (program, installs) = fetch(&dir, &bytes, &fixed);
    let helper = program.unwrap().with_file_name("agent-host");
    std::fs::remove_file(&helper).unwrap();
    assert_eq!(installs.checked(&fixed), None, "a part is missing");
    std::fs::write(&helper, "#!/bin/sh\necho other\n").unwrap();
    assert_eq!(installs.checked(&fixed), None, "a part is another");
    std::fs::remove_file(&helper).unwrap();
    std::os::unix::fs::symlink(dir.join("from/bin/agent-host"), &helper).unwrap();
    assert_eq!(installs.checked(&fixed), None, "a part lies elsewhere");
    let (again, installs) = fetch(&dir, &bytes, &fixed);
    assert_eq!(installs.checked(&fixed), Some(again.unwrap()));
}
