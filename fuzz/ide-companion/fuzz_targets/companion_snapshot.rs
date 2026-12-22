#![no_main]

use ide_companion::{Abilities, Publication, Snapshot, Snapshots, Source};
use libfuzzer_sys::fuzz_target;

// A Mac's published snapshot as the iPhone reads it: written again it reads back as itself, and as the only fresh
// publication it makes one section of its own workspaces and sessions, while a stale one makes none.
fuzz_target!(|data: &[u8]| {
    let Some(snapshot) = Snapshot::from_json(&String::from_utf8_lossy(data)) else {
        return;
    };
    assert_eq!(Snapshot::from_json(&snapshot.to_json()).as_ref(), Some(&snapshot));
    let publication = Publication {
        record: "record".into(),
        modified: 1000.0,
        snapshot: snapshot.clone(),
    };
    let records = [publication];
    assert!(Snapshots::active(&records, 1180.0, "").groups().is_empty());
    let active = Snapshots::active(&records, 1000.0, "");
    let groups = active.groups();
    assert_eq!(groups.len(), 1);
    let (name, workspaces) = &groups[0];
    assert!(!name.is_empty());
    let mut original = snapshot.workspaces.iter();
    for workspace in workspaces {
        assert_eq!(&workspace.mac, name);
        assert!(
            original.any(|kept| kept.id == workspace.id),
            "{} out of order or new",
            workspace.id
        );
    }
    assert_eq!(active.devices(), [snapshot.device]);
    for workspace in workspaces {
        for session in active.sessions(&workspace.id) {
            assert!(snapshot.sessions.contains(&session));
        }
    }
    let abilities = Abilities::of(&active);
    assert_eq!(abilities.seal_all(), snapshot.sealed);
    assert_eq!(abilities.watch(), snapshot.watch);
});
