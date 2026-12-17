//! The check that an app extension starts through `_NSExtensionMain`, which App Store Connect requires (ITMS-90898)
//! and which only shows after the upload, in a mail.

use std::path::Path;
use std::process::Command;

use crate::*;

const ENTRY: &str = "_NSExtensionMain";

/// Refuses the extension program `program` unless its entry point is the stub that calls Foundation's
/// `_NSExtensionMain`.
pub(super) fn check(sh: &mut dyn Shell, program: &Path) -> Result<(), String> {
    let commands = sh.stdout(Command::new("xcrun").args(["otool", "-l"]).arg(program))?;
    let fixups = sh.stdout(Command::new("xcrun").args(["dyld_info", "-fixups"]).arg(program))?;
    if starts_in_stubs(&commands) && binds_entry(&fixups) {
        Ok(())
    } else {
        Err(format!(
            "{} does not start through {ENTRY}; App Store Connect refuses it (ITMS-90898)",
            program.display()
        ))
    }
}

/// Whether the file offset of `LC_MAIN` in `otool -l`'s listing lies in the `__stubs` section, as it does when the
/// linker took `-e` for a symbol of a library.
fn starts_in_stubs(listing: &str) -> bool {
    let lines: Vec<&str> = listing.lines().map(str::trim).collect();
    let field = |from: usize, name: &str| {
        lines[from..]
            .iter()
            .take(8)
            .find_map(|line| number(line.strip_prefix(name)?.trim()))
    };
    let entry = lines
        .iter()
        .position(|line| *line == "cmd LC_MAIN")
        .and_then(|at| field(at, "entryoff"));
    let stubs = lines
        .iter()
        .position(|line| *line == "sectname __stubs")
        .and_then(|at| Some((field(at, "offset")?, field(at, "size")?)));
    matches!((entry, stubs), (Some(entry), Some((offset, size))) if (offset..offset + size).contains(&entry))
}

/// Whether `dyld_info -fixups` lists a bind of `_NSExtensionMain` from Foundation.
fn binds_entry(fixups: &str) -> bool {
    fixups
        .lines()
        .any(|line| line.contains("bind") && line.contains(&format!("Foundation/{ENTRY}")))
}

/// A decimal number or one with `0x`, as `otool` writes offsets and sizes.
fn number(text: &str) -> Option<u64> {
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// What `otool -l` lists for an extension linked with `-e _NSExtensionMain`, cut to the parts the check reads.
    pub(crate) const LINKED: &str = "Section\n  sectname __stubs\n   segname __TEXT\n      addr 0x0000000100010528\n      \
                                     size 0x0000000000000a14\n    offset 66856\n      align 2^2 (4)\nLoad command 12\n       \
                                     cmd LC_MAIN\n   cmdsize 24\n  entryoff 68428\n stacksize 0\n";
    /// What `dyld_info -fixups` lists for it.
    pub(crate) const FIXUPS: &str =
        "        __DATA_CONST    __got            0x10001CB58           bind  Foundation/_NSExtensionMain\n";

    #[test]
    fn an_extension_linked_with_the_entry_passes() {
        assert!(starts_in_stubs(LINKED));
        assert!(binds_entry(FIXUPS));
    }

    #[test]
    fn an_extension_that_starts_in_its_own_main_is_refused() {
        let own_main = LINKED.replace("entryoff 68428", "entryoff 43600");
        assert!(!starts_in_stubs(&own_main));
        assert!(!starts_in_stubs("cmd LC_MAIN\nentryoff 68428\n"), "no stubs, no pass");
        assert!(!binds_entry(
            "        __DATA_CONST    __got   0x1   bind  libSystem/_exit\n"
        ));
    }
}
