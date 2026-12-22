//! The data folder of a server that just started, for its user alone (E479). The home folder is the whole process's,
//! so this file has one test.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn a_starting_server_closes_what_an_older_one_left_open() {
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let home = ide_core::testing::Scratch::new("server-private");
    ide_core::paths::set_home(home.path().to_path_buf());
    let data = ide_core::paths::data_dir();
    let state = ide_server::state_file();
    std::fs::create_dir_all(data.join("threads")).unwrap();
    std::fs::write(&state, "{}").unwrap();
    for (path, mode) in [(&data, 0o755), (&data.join("threads"), 0o755), (&state, 0o644)] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    ide_server::keep_data_private();
    assert_eq!(mode(&data), 0o700, "shut before anything else runs");
    let until = Instant::now() + WAIT;
    while (mode(&state), mode(&data.join("threads"))) != (0o600, 0o700) {
        assert!(Instant::now() < until, "the files stayed open");
        std::thread::yield_now();
    }

    ide_core::atomic_write::write(&state, b"{\"version\":3}").unwrap();
    assert_eq!(mode(&state), 0o600, "also once it is written anew");
}
