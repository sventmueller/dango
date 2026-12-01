//! The instant stage runs on the main thread for every key (E8), so it answers from memory alone: what the delayed
//! stage parsed and listed before, never the disk itself.

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use term_suggest::{Runnable, complete, complete_with_sources, disk_touches, highlight};

const LINES: &[&str] = &[
    "cat sr",
    "cat src/",
    "cat src/ma",
    "ls ~/sr",
    "./bin/to",
    "git comm",
    "git commit --am",
    "nosuchtool s",
    "cd s",
    "rustup tool",
];

#[test]
fn typing_reads_nothing_from_the_disk_once_the_delayed_stage_has_answered() {
    let dir = term_base::testing::scratch("suggest-instant-disk");
    std::fs::create_dir_all(dir.join("src/bin")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "").unwrap();
    std::fs::write(dir.join("setup.sh"), "").unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let tool = dir.join("bin/tool");
    std::fs::write(&tool, "").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", dir.join("bin").display());
    let runnable = Runnable::new("ll gst", &path);
    let words = ["tool", "ls", "ll", "nosuchtool", "./bin/tool", "bin/", "./missing"];
    for line in LINES {
        complete_with_sources(line, &dir, &dir, Instant::now() + Duration::from_secs(5));
    }
    let listed = Instant::now() + Duration::from_secs(5);
    while words.iter().any(|word| runnable.knows(word, &dir, &dir).is_none()) && Instant::now() < listed {
        std::thread::sleep(Duration::from_millis(5));
    }
    let before = disk_touches();
    for line in LINES {
        for end in (1..=line.len()).filter(|end| line.is_char_boundary(*end)) {
            let _ = complete(&line[..end], &dir, &dir, false);
        }
    }
    for word in words {
        let _ = runnable.knows(word, &dir, &dir);
    }
    for line in ["tool -x | nosuchtool", "./bin/tool && ls src/", "ll; gst"] {
        let _ = highlight(line, &|word| runnable.knows(word, &dir, &dir));
    }
    assert_eq!(disk_touches(), before, "the instant stage touched the disk");
    complete("cat sr", &dir, &dir, true);
    assert!(
        disk_touches() > before,
        "the delayed stage lists the folder, so the count would see it"
    );
}
