//! Where a click on a link in an answer goes. Agents name files by their path from the session's folder, often with
//! the line after a colon; handed to AppKit as they are, such addresses reach the Finder as URLs it cannot open.

use std::path::{Path, PathBuf};

use splat_editor_state::links::{LinkTarget, classify};

/// What a click on a link does.
#[derive(Debug, PartialEq, Eq)]
pub enum Click {
    /// Left to AppKit, which opens web addresses and those of other apps.
    AppKit,
    /// A file or folder on this Mac.
    Path(PathBuf),
    /// Nothing to open: an anchor, or a file that is not there.
    Nothing,
}

/// Whether [`click`] leaves the link `address` to AppKit, which it knows without asking the disk.
pub fn leaves_to_appkit(address: &str, cwd: &Path) -> bool {
    match classify(address, Some(cwd)) {
        LinkTarget::Web(_) => true,
        LinkTarget::App => without_line(address).is_none(),
        _ => false,
    }
}

/// What a click on the link `address` of an answer in a session started in `cwd` does. It asks the disk.
pub fn click(address: &str, cwd: &Path) -> Click {
    let whole = classify(address, Some(cwd));
    let app = matches!(whole, LinkTarget::App);
    if matches!(whole, LinkTarget::Web(_)) {
        return Click::AppKit;
    }
    if let Some(path) = existing(whole) {
        return Click::Path(path);
    }
    match without_line(address) {
        Some(file) => existing(classify(file, Some(cwd))).map_or(Click::Nothing, Click::Path),
        None if app => Click::AppKit,
        None => Click::Nothing,
    }
}

fn existing(target: LinkTarget) -> Option<PathBuf> {
    ide_core::main_guard::blocking("looking where a link leads");
    match target {
        LinkTarget::Document(path) | LinkTarget::File(path) if path.exists() => Some(path),
        _ => None,
    }
}

/// `address` without the `:line` or `:line:column` it ends in.
fn without_line(address: &str) -> Option<&str> {
    let head = before_number(address.trim())?;
    Some(before_number(head).unwrap_or(head))
}

fn before_number(text: &str) -> Option<&str> {
    let (head, digits) = text.rsplit_once(':')?;
    (!head.is_empty() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::scratch;

    #[test]
    fn a_path_from_the_sessions_folder_opens_that_file_also_with_its_line() {
        let dir = scratch("agent-links");
        std::fs::create_dir_all(dir.join("docs")).expect("a folder");
        std::fs::write(dir.join("docs/Bericht Juni.docx"), b"x").expect("a file");
        std::fs::write(dir.join("main.rs"), b"fn main() {}").expect("a file");
        let file = dir.join("docs/Bericht Juni.docx");
        for address in [
            "docs/Bericht Juni.docx",
            "docs/Bericht%20Juni.docx",
            "./docs/Bericht Juni.docx",
        ] {
            assert_eq!(
                click(address, &dir),
                Click::Path(dir.join(address.replace("%20", " "))),
                "{address}"
            );
        }
        let absolute = file.to_string_lossy().into_owned();
        assert_eq!(click(&absolute, Path::new("/")), Click::Path(file.clone()));
        assert_eq!(click(&format!("file://{absolute}"), Path::new("/")), Click::Path(file));
        for address in ["main.rs:12", "main.rs:12:4", "main.rs#L12"] {
            assert_eq!(click(address, &dir), Click::Path(dir.join("main.rs")), "{address}");
        }
        assert_eq!(click("docs", &dir), Click::Path(dir.join("docs")));
    }

    #[test]
    fn what_stays_with_appkit_is_known_without_the_disk() {
        let dir = scratch("agent-links-appkit");
        std::fs::write(dir.join("main.rs"), b"").expect("a file");
        for address in [
            "https://example.com/a:1",
            "mailto:someone@example.org",
            "x-apple.systempreferences:com.apple.preference",
            "main.rs",
            "main.rs:12",
            "missing.docx",
        ] {
            assert_eq!(
                leaves_to_appkit(address, &dir),
                click(address, &dir) == Click::AppKit,
                "{address}"
            );
        }
    }

    #[test]
    fn web_and_app_addresses_stay_with_appkit_and_what_is_not_there_opens_nothing() {
        let dir = scratch("agent-links-other");
        assert_eq!(click("https://example.com/a:1", &dir), Click::AppKit);
        assert_eq!(click("mailto:someone@example.org", &dir), Click::AppKit);
        assert_eq!(
            click("x-apple.systempreferences:com.apple.preference", &dir),
            Click::AppKit
        );
        assert_eq!(click("missing.docx", &dir), Click::Nothing);
        assert_eq!(click("missing.rs:12", &dir), Click::Nothing);
        assert_eq!(click("#heading", &dir), Click::Nothing);
    }
}
