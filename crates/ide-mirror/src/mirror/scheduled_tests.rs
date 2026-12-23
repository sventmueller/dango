//! Rounds started on a test's run queue (E354): triggers that come in an order a seed decides, between rounds or at a
//! report in the middle of one, leave the copy as the server has it, and no round starts while one runs.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ide_core::LockIgnoringPoison;
use ide_core::testing::{Deterministic, deterministic};

use crate::copy::prepare;
use crate::testing::Local;
use crate::{Mirror, Trigger};

const TRIGGERS: [Trigger; 4] = [Trigger::Save, Trigger::AgentTool, Trigger::CommandEnd, Trigger::Git];

/// One run: files written there between the triggers, with a report that runs the next waiting job in the middle of a
/// round as another thread would; a trigger missed during a round leaves a file out of the copy.
fn run(cx: &Deterministic) {
    let dir = ide_core::testing::scratch("mirror-scheduled");
    let server = dir.join("server");
    std::fs::create_dir_all(&server).unwrap();
    let root = dir.join("workspace").join("copy");
    prepare(&root).unwrap();
    let local = Arc::new(Local::new(&server));
    let queue = cx.queue().clone();
    let nested = Arc::new(AtomicBool::new(false));
    let mirror = Mirror::scheduled(
        root.clone(),
        server.to_string_lossy().into_owned(),
        local,
        cx,
        move |_| {
            assert!(!nested.swap(true, Ordering::SeqCst), "a round ran inside another");
            queue.run_one();
            nested.store(false, Ordering::SeqCst);
        },
    );
    let connected = mirror.clone();
    cx.spawn(move || connected.sync(Trigger::Connected));
    for (n, trigger) in TRIGGERS.into_iter().enumerate() {
        let (mirror, server) = (mirror.clone(), server.clone());
        cx.spawn(move || {
            std::fs::write(server.join(format!("f{n}.txt")), format!("{n}\n")).unwrap();
            mirror.sync(trigger);
        });
    }
    cx.settle();
    let control = mirror.inner.control.lock_ignoring_poison();
    assert!(!control.running && !control.again, "seed {}", cx.seed());
    drop(control);
    for n in 0..TRIGGERS.len() {
        let copied = std::fs::read_to_string(root.join(format!("f{n}.txt")));
        assert_eq!(copied.ok(), Some(format!("{n}\n")), "f{n}.txt with seed {}", cx.seed());
    }
    mirror.close();
    let _ = crate::copy::remove(root.parent().unwrap());
}

#[test]
fn triggers_in_any_order_leave_the_copy_as_the_server_has_it() {
    deterministic(8, run);
}
