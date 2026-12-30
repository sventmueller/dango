//! Which signature a program and the server ask of each other, in Apple's language for that.

use ide_product::{SERVER_BUNDLE_ID, TEAM_ID};

/// The part of an identifier behind the product's own: empty for the release, such as `.debug` for another build.
pub fn variant<'a>(identifier: &'a str, of: &str) -> Option<&'a str> {
    let rest = identifier.strip_prefix(of)?;
    (rest.is_empty() || rest.starts_with('.')).then_some(rest)
}

/// What the server of the build with `variant` is signed as.
pub fn server(variant: &str) -> String {
    requirement(SERVER_BUNDLE_ID, variant)
}

/// The name launchd knows the program `identifier` of the build with `variant` by, which is its identifier there.
pub fn service(identifier: &str, variant: &str) -> String {
    format!("{identifier}{variant}")
}

/// What the program `identifier` of the build with `variant` is signed as.
pub fn requirement(identifier: &str, variant: &str) -> String {
    // The marks Apple puts into a Developer ID certificate and the one above it; a certificate for development, which
    // far more programs can sign with, has neither.
    let developer_id = if variant.is_empty() {
        " and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
    } else {
        ""
    };
    format!(
        "identifier \"{identifier}{variant}\" and anchor apple generic{developer_id} \
         and certificate leaf[subject.OU] = \"{TEAM_ID}\""
    )
}

#[cfg(test)]
mod tests {
    use ide_product::SOURCES_BUNDLE_ID;

    use super::*;

    #[test]
    fn the_release_asks_for_a_developer_id_and_each_build_for_its_own() {
        assert!(server("").contains("6.1.13") && !server(".debug").contains("6.1.13"));
        assert!(server(".debug").contains(&format!("\"{SERVER_BUNDLE_ID}.debug\"")));
        assert_ne!(server(""), requirement(SOURCES_BUNDLE_ID, ""));
        assert_eq!(
            service(SOURCES_BUNDLE_ID, ".debug"),
            format!("{SOURCES_BUNDLE_ID}.debug")
        );
    }

    #[test]
    fn a_variant_is_told_from_another_identifier() {
        assert_eq!(variant("app.x.server.debug", "app.x.server"), Some(".debug"));
        assert_eq!(variant("app.x.server", "app.x.server"), Some(""));
        assert_eq!(variant("app.x.serverfake", "app.x.server"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_reads_every_requirement_and_none_fits_a_program_of_somebody_else() {
        let (here, _there) = std::os::unix::net::UnixStream::pair().unwrap();
        for requirement in [
            server(""),
            server(".debug"),
            requirement(SOURCES_BUNDLE_ID, ""),
            requirement(SOURCES_BUNDLE_ID, ".selftest"),
        ] {
            assert!(!ide_wire::peer_is_signed(&here, &requirement).unwrap(), "{requirement}");
        }
    }
}
