//! Entry points for the fuzz targets in `fuzz/`.

use crate::archive::{self, Member};
use crate::scripts::Flavour;

/// Reads `bytes` as the tar stream a server sends; no path the copy would write may leave it.
pub fn archive(bytes: &[u8]) {
    let (members, _) = archive::members(bytes);
    for member in &members {
        let Some(rel) = archive::safe(member.path()) else {
            continue;
        };
        assert!(!rel.starts_with('/'), "{rel}");
        assert!(
            rel.split('/')
                .all(|part| part != ".." && part != "." && !part.is_empty() && !crate::git_name::is_git_name(part)),
            "{rel}"
        );
        if let Member::Link { target, .. } = member
            && archive::link_stays_inside(&rel, target)
        {
            assert!(!target.starts_with('/'), "{rel} -> {target}");
        }
    }
}

/// Reads `bytes` past the first as a server's listing in the flavour the first byte picks.
pub fn listing(bytes: &[u8]) {
    let Some((&pick, rest)) = bytes.split_first() else {
        return;
    };
    let flavour = [Flavour::Gnu, Flavour::GnuFine, Flavour::BusyBox, Flavour::Bsd][usize::from(pick % 4)];
    let _ = crate::list::parse(rest, flavour);
}
