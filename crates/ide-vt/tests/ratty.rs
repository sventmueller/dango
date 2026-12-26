//! The Ratty Graphics Protocol in the terminal (E27, F223): support, models sent in chunks or named beneath an
//! `assets` folder, placements around a cell that replace what they overlap and scroll with their row, updates,
//! deletion and camera presets.

use base64::Engine as _;
use std::sync::Arc;

use ide_vt::graphics::{Loader, Medium, Pixels};
use ide_vt::term::ratty::CameraKind;
use ide_vt::{Event, Size, Terminal};

const TETRAHEDRON: &[u8] = b"v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";

/// A loader that reads the asset `assets/rat.obj` as the tetrahedron and nothing else.
struct StandIn;

impl Loader for StandIn {
    fn read(&self, medium: Medium, name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        (medium == Medium::Asset && name == "assets/rat.obj").then(|| TETRAHEDRON.to_vec())
    }

    fn decode(&self, _bytes: &[u8]) -> Option<Pixels> {
        None
    }
}

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 6 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.set_graphics_loader(Arc::new(StandIn));
    terminal
}

fn send(terminal: &mut Terminal, body: &str) {
    terminal.advance(format!("\x1b_ratty;g;{body}\x1b\\").as_bytes());
}

#[test]
fn support_says_what_is_taken() {
    let mut terminal = terminal();
    send(&mut terminal, "s");
    let replies: Vec<Vec<u8>> = terminal
        .take_events()
        .into_iter()
        .filter_map(|e| if let Event::Reply(b) = e { Some(b) } else { None })
        .collect();
    let reply = String::from_utf8(replies[0].clone()).unwrap();
    assert!(
        reply.starts_with("\x1b_ratty;g;s;v=1;fmt=obj|glb|stl;") && reply.contains("camera=1"),
        "{reply:?}"
    );
}

#[test]
fn a_model_in_chunks_is_placed_around_its_cell_and_replaces_what_it_overlaps() {
    let mut terminal = terminal();
    let encoded = base64::engine::general_purpose::STANDARD.encode(TETRAHEDRON);
    let (first, rest) = encoded.split_at(16);
    send(
        &mut terminal,
        &format!("r;id=1;fmt=obj;source=payload;more=1;name=t.obj;{first}"),
    );
    send(&mut terminal, &format!("r;id=1;fmt=obj;source=payload;more=1;{rest}"));
    send(
        &mut terminal,
        "r;id=1;fmt=obj;source=payload;more=0;name=t.obj;normalize=1;",
    );
    send(&mut terminal, "p;id=1;row=2;col=5;w=3;h=2;animate=1;color=ff8844;ry=45");
    let objects = terminal.visible_objects();
    assert_eq!(objects.len(), 1);
    assert_eq!(
        objects[0].cells,
        [40.0, 20.0, 30.0, 40.0],
        "row 2 is the centre of rows 1 and 2"
    );
    assert_eq!(objects[0].style.color, Some([0xff, 0x88, 0x44]));
    assert!(objects[0].style.animate);
    assert!(
        terminal.next_animation().is_some(),
        "an animated object asks for frames"
    );
    send(
        &mut terminal,
        "r;id=2;fmt=obj;source=payload;more=0;normalize=1;".to_string().as_str(),
    );
    send(
        &mut terminal,
        &format!("r;id=2;fmt=obj;source=payload;more=0;{encoded}"),
    );
    send(&mut terminal, "p;id=2;row=2;col=6;w=2;h=1");
    let objects = terminal.visible_objects();
    assert_eq!(objects.len(), 1, "the new object took the place of the one it overlaps");
    send(&mut terminal, "u;id=2;ry=120;brightness=0.5");
    assert_eq!(terminal.visible_objects()[0].style.rotation[1], 120.0);
    send(&mut terminal, "d;id=2");
    assert!(terminal.visible_objects().is_empty());
}

#[test]
fn paths_beneath_assets_load_and_others_do_not() {
    let mut terminal = terminal();
    send(&mut terminal, "r;id=3;fmt=obj;path=../assets/rat.obj");
    send(&mut terminal, "r;id=4;fmt=obj;path=rat.obj");
    send(&mut terminal, "r;id=5;fmt=obj;path=assets/rat.obj");
    for id in 3..=5 {
        send(&mut terminal, &format!("p;id={id};row={};col=1;w=1;h=1", id - 3));
    }
    let objects = terminal.visible_objects();
    assert_eq!(objects.len(), 1, "only the file beneath assets");
    assert_eq!(objects[0].cells[1], 40.0);
}

#[test]
fn objects_scroll_with_their_row_and_cameras_keep_their_presets() {
    let mut terminal = terminal();
    send(
        &mut terminal,
        &format!(
            "r;id=1;fmt=obj;source=payload;more=0;{}",
            base64::engine::general_purpose::STANDARD.encode(TETRAHEDRON)
        ),
    );
    send(&mut terminal, "p;id=1;row=3;col=1;w=1;h=1");
    terminal.advance(b"\x1b[6;1H\n\n");
    assert_eq!(terminal.visible_objects()[0].cells[1], 20.0);
    send(&mut terminal, "c;id=2;type=Persp;fov=60;rx=10");
    assert_eq!(terminal.camera().kind, CameraKind::Flat, "set=0 leaves the active slot");
    send(&mut terminal, "c;id=2;set=1;fov=500");
    assert_eq!(terminal.camera().kind, CameraKind::Persp);
    assert_eq!(terminal.camera().fov, 60.0, "an out-of-range value keeps the old one");
    send(&mut terminal, "c;id=2;type=Cube;set=0");
    assert_eq!(
        terminal.camera().kind,
        CameraKind::Persp,
        "an unknown type ignores the command"
    );
    terminal.advance(b"\x1bc");
    assert!(terminal.visible_objects().is_empty());
    assert_eq!(terminal.camera().kind, CameraKind::Flat);
}

#[test]
fn past_the_most_loads_in_flight_the_oldest_goes() {
    let mut terminal = terminal();
    let encoded = base64::engine::general_purpose::STANDARD.encode(TETRAHEDRON);
    for id in 1..=5 {
        send(
            &mut terminal,
            &format!("r;id={id};fmt=obj;source=payload;more=1;{encoded}"),
        );
    }
    for id in [1, 5] {
        send(&mut terminal, &format!("r;id={id};fmt=obj;source=payload;more=0;"));
        send(&mut terminal, &format!("p;id={id};row={id};col=1;w=1;h=1"));
    }
    let objects = terminal.visible_objects();
    assert_eq!(objects.len(), 1, "the fifth load took the first one's place");
    assert_eq!(objects[0].cells[1], 100.0);
}

#[test]
fn past_the_most_bytes_in_flight_the_oldest_load_goes() {
    let mut terminal = terminal();
    send(
        &mut terminal,
        &format!(
            "r;id=1;fmt=obj;source=payload;more=1;{}",
            base64::engine::general_purpose::STANDARD.encode(TETRAHEDRON)
        ),
    );
    // Three chunks for a second model that just fits a model's limit, but not beside the first one.
    let chunk = "A".repeat(15 << 20);
    let last = "A".repeat(44_739_244 - 2 * chunk.len() - 4);
    for part in [&chunk, &chunk, &last] {
        send(&mut terminal, &format!("r;id=2;fmt=obj;source=payload;more=1;{part}"));
    }
    send(&mut terminal, "r;id=1;fmt=obj;source=payload;more=0;");
    send(&mut terminal, "p;id=1;row=1;col=1;w=1;h=1");
    assert!(terminal.visible_objects().is_empty(), "the first load went");
}

#[test]
fn an_animated_object_moves_when_its_frame_is_due_and_then_waits_for_the_next() {
    let mut terminal = terminal();
    send(
        &mut terminal,
        &format!(
            "r;id=1;fmt=obj;source=payload;more=0;{}",
            base64::engine::general_purpose::STANDARD.encode(TETRAHEDRON)
        ),
    );
    send(&mut terminal, "p;id=1;row=1;col=1;w=1;h=1;animate=1");
    let mut due = terminal.next_animation().expect("an animated object asks for frames");
    for _ in 0..3 {
        assert_eq!(
            terminal.next_animation(),
            Some(due),
            "asking does not put the frame off"
        );
        assert!(terminal.animate(due));
        assert!(!terminal.animate(due), "one frame each time");
        let next = terminal.next_animation().expect("it goes on");
        assert!(next > due);
        due = next;
    }
}

#[test]
fn an_animated_object_out_of_view_asks_for_no_frames() {
    let mut terminal = terminal();
    send(
        &mut terminal,
        &format!(
            "r;id=1;fmt=obj;source=payload;more=0;{}",
            base64::engine::general_purpose::STANDARD.encode(TETRAHEDRON)
        ),
    );
    send(&mut terminal, "p;id=1;row=0;col=1;w=1;h=1;animate=1");
    assert!(terminal.next_animation().is_some());
    terminal.advance(b"\x1b[6;1H\n\n\n\n\n\n\n\n\n\n");
    assert!(terminal.visible_objects().is_empty(), "its row is above the view");
    assert!(terminal.next_animation().is_none(), "so no frame is due");
    assert!(
        !terminal.animate(std::time::Instant::now()),
        "nor does a tick change what shows"
    );
    terminal.grid_mut().scroll_view(100);
    assert_eq!(terminal.visible_objects().len(), 1);
    assert!(terminal.next_animation().is_some(), "scrolled back to, it moves again");
}
