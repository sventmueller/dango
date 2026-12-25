//! Which version of the interface an extension was built for: its toolchain leaves the number in a section of the code.

use ide_extension_wire::ApiVersion;
use wasmparser::{Parser, Payload};

/// The section's name, as the crate `zed_extension_api` writes it.
const SECTION: &str = "zed:api-version";

/// The version `code` names, three numbers of two bytes each, the larger byte first.
pub(crate) fn built_for(code: &[u8]) -> Option<ApiVersion> {
    // Broken code ends the search; compiling it says what is wrong.
    for payload in Parser::new(0).parse_all(code).map_while(Result::ok) {
        if let Payload::CustomSection(section) = payload
            && section.name() == SECTION
            && let [a, b, c, d, e, f] = *section.data()
        {
            return Some(ApiVersion(
                u16::from_be_bytes([a, b]),
                u16::from_be_bytes([c, d]),
                u16::from_be_bytes([e, f]),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_its_section_and_nothing_from_broken_code() {
        let mut code = b"\0asm\x01\0\0\0".to_vec();
        assert_eq!(built_for(&code), None);
        code.push(0);
        code.push(u8::try_from(1 + SECTION.len() + 6).unwrap());
        code.push(u8::try_from(SECTION.len()).unwrap());
        code.extend(SECTION.as_bytes());
        code.extend([0, 0, 0, 7, 0, 1]);
        assert_eq!(built_for(&code), Some(ApiVersion(0, 7, 1)));
        assert_eq!(built_for(&code[..code.len() - 1]), None);
        assert_eq!(built_for(b"nothing"), None);
    }
}
