//! Entry points for the fuzz targets in `fuzz/`.

use std::time::{Duration, SystemTime};

use crate::files;

/// Reads `bytes`, split at the first two NULs, as a repository's `packed-refs`, its `config`, and the loose refs
/// below `refs` one per line in the order of their times, as the branch and remote sources read them; a file that
/// is not UTF-8 is left out, as reading it as text fails. The branches offered must be few enough and each only once.
pub fn git_refs(bytes: &[u8]) {
    let mut parts = bytes.splitn(3, |&b| b == 0).map(|part| std::str::from_utf8(part).ok());
    let packed = parts.next().flatten();
    let config = parts.next().flatten();
    let loose = parts.next().flatten().unwrap_or_default();
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for (n, line) in (0u64..).zip(loose.lines()) {
        let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(n);
        if let Some(branch) = line.strip_prefix("heads/") {
            local.push((changed, branch.to_string()));
        } else if let Some(branch) = line.strip_prefix("remotes/") {
            remote.push((changed, branch.to_string()));
        }
    }
    if let Some(packed) = packed {
        files::packed_branches(packed, &mut local, &mut remote);
    }
    let offered = files::offered(local, remote);
    assert!(offered.len() <= files::MOST, "{} branches", offered.len());
    for (n, name) in offered.iter().enumerate() {
        assert!(!offered[..n].contains(name), "{name} twice");
    }
    if let Some(config) = config {
        let _ = files::remotes_in(config);
    }
}
