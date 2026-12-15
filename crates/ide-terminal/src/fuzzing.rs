//! Entry points for the fuzz targets in `fuzz/`.

pub use ide_vt::fuzzing::{graphics, scan, terminal};

/// Reads `bytes` as a `KERN_PROCARGS2` buffer, and checks that arguments written into one read back as they were:
/// those the buffer held, and those the bytes make when split at NUL.
pub fn procargs(bytes: &[u8]) {
    if let Some(args) = crate::foreground::parse_procargs(bytes) {
        assert_eq!(crate::foreground::parse_procargs(&buffer(&args)), Some(args.clone()));
        let _ = crate::foreground::classify(&args);
    }
    let text = String::from_utf8_lossy(bytes);
    let args: Vec<String> = text.split('\0').map(str::to_string).collect();
    // The kernel's padding after the executable's path is NULs, so a first argument cannot be empty.
    if args.first().is_some_and(|first| !first.is_empty()) {
        assert_eq!(crate::foreground::parse_procargs(&buffer(&args)), Some(args));
    }
}

/// Reads `bytes` as a failed command's output, its first line the command, for problems and a suggestion, and checks
/// that each problem has a place and that a suggestion is one typeable line.
pub fn problems(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    let found = crate::problems::scan(&text);
    assert!(found.len() <= crate::problems::MOST_PROBLEMS);
    for problem in &found {
        assert!(problem.line > 0 && problem.column != Some(0) && !problem.path.is_empty());
    }
    let (command, output) = text.split_once('\n').unwrap_or((&text, ""));
    if let Some(crate::fixes::Fix::Command(suggested)) = crate::fixes::fix(command, output) {
        assert!(crate::fixes::typeable(&suggested));
    }
}

/// A `KERN_PROCARGS2` buffer as the kernel writes it for `args`, with the environment after them.
fn buffer(args: &[String]) -> Vec<u8> {
    let count = i32::try_from(args.len()).unwrap_or(i32::MAX);
    let mut out = count.to_ne_bytes().to_vec();
    out.extend_from_slice(b"/bin/program\0\0\0\0");
    for arg in args {
        out.extend_from_slice(arg.as_bytes());
        out.push(0);
    }
    out.extend_from_slice(b"HOME=/Users/me\0");
    out
}
