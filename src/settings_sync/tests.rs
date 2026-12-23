use ide_settings_sync::DeviceFile;

use super::*;

#[test]
fn a_round_reads_and_writes_the_folder_through_the_file_coordinator() {
    let dir = ide_core::testing::Scratch::new("sync-coordinated");
    let own = DeviceFile::empty("mine", Settings::schema_version());
    write_own(dir.path(), &own, None, coordinated_write).unwrap();
    let read = coordinated_read(&dir.path().join("mine.json")).unwrap();
    assert_eq!(serde_json::from_slice::<DeviceFile>(&read).unwrap(), own);
    assert!(coordinated_read(&dir.path().join("missing.json")).is_err());
    assert_eq!(SyncStatus::default(), SyncStatus::Off);
}

#[test]
fn icloud_drives_folder_is_in_the_home_folder() {
    assert!(icloud_folder().starts_with(ide_core::paths::home()));
}

/// How many presenters hear of changes in `folder`.
fn presenters_of(folder: &Path) -> usize {
    NSFileCoordinator::filePresenters()
        .iter()
        .filter_map(|presenter| presenter.presentedItemURL()?.path())
        .filter(|path| Path::new(&path.to_string()) == folder)
        .count()
}

#[test]
fn another_folder_is_made_and_watched_in_place_of_the_one_before() {
    let dir = ide_core::testing::Scratch::new("sync-folder-changed");
    let (first, second) = (dir.path().join("first"), dir.path().join("picked/second"));
    let sync = SettingsSync::default();
    sync.watch(first.clone()).unwrap();
    sync.watch(first.clone()).unwrap();
    assert_eq!(presenters_of(&first), 1, "the same folder is watched once");
    sync.watch(second.clone()).unwrap();
    assert!(second.is_dir(), "the folder the user picked is made");
    assert_eq!((presenters_of(&first), presenters_of(&second)), (0, 1));
    drop(sync);
    assert_eq!(presenters_of(&second), 0);
}

#[test]
fn a_folder_that_cannot_be_made_leaves_none_watched() {
    let dir = ide_core::testing::Scratch::new("sync-folder-refused");
    let first = dir.path().join("first");
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "").unwrap();
    let sync = SettingsSync::default();
    sync.watch(first.clone()).unwrap();
    assert!(sync.watch(blocked.join("below")).is_err());
    assert_eq!(presenters_of(&first), 0, "changes there are no longer the sync's");
}
