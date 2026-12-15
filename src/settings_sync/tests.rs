use super::*;

fn write_file(folder: &Path, file: &DeviceFile) {
    let bytes = serde_json::to_vec_pretty(file).unwrap();
    std::fs::write(folder.join(format!("{}.json", file.device)), bytes).unwrap();
}

#[test]
fn a_round_writes_this_macs_file_and_leaves_out_a_mac_of_a_newer_version() {
    let dir = ide_core::testing::Scratch::new("sync-round");
    let folder = dir.path();
    write_file(folder, &DeviceFile::empty("other", Settings::schema_version() + 1));
    std::fs::write(folder.join("notes.txt"), "not a device file").unwrap();
    std::fs::write(folder.join("broken.json"), "{").unwrap();
    let round = round_in(folder, "mine", &Map::new()).unwrap();
    assert_eq!(round.own.device, "mine");
    assert_eq!(round.newer, ["other"]);
    let written: DeviceFile = serde_json::from_slice(&std::fs::read(folder.join("mine.json")).unwrap()).unwrap();
    assert_eq!(written.device, "mine");
}

#[test]
fn a_second_round_reads_this_macs_own_file_back() {
    let dir = ide_core::testing::Scratch::new("sync-again");
    let folder = dir.path();
    let first = round_in(folder, "mine", &Map::new()).unwrap();
    let second = round_in(folder, "mine", &Map::new()).unwrap();
    assert_eq!(second.own.device, first.own.device);
    assert!(second.newer.is_empty());
    let files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "one file per Mac");
}

#[test]
fn a_folder_that_cannot_be_read_fails_the_round_with_why() {
    let dir = ide_core::testing::Scratch::new("sync-missing");
    let Err(error) = round_in(&dir.path().join("missing"), "mine", &Map::new()) else {
        panic!("a missing folder is no round");
    };
    assert!(matches!(error, SyncError::Io(_)));
    assert!(!error.explain().is_empty());
}

#[test]
fn every_failure_of_a_round_explains_itself() {
    let encode = serde_json::from_str::<Value>("{").unwrap_err();
    let failures = [
        SyncError::TimedOut,
        SyncError::Encode(encode),
        SyncError::Coordinator("refused".into()),
        SyncError::NotWritten,
        SyncError::NoThread(ide_core::explain::Explained("no thread".into())),
    ];
    for failure in failures {
        assert!(!failure.explain().is_empty(), "{failure:?}");
    }
    assert_eq!(Status::default(), Status::Off);
}

#[test]
fn the_local_values_are_named_and_icloud_drives_folder_is_in_the_home_folder() {
    assert!(local_values().keys().all(|name| !name.is_empty()));
    assert!(icloud_folder().starts_with(ide_core::paths::home()));
}
