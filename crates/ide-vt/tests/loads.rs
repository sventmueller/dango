//! Reads and decodes the owner does away from the screen (E27, `Terminal::defer_loads`): the terminal never waits for
//! the loader itself, the output after a load waits for it, and once the load is finished or abandoned the screen and
//! the answers are what loading while parsing gives.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::sync::Arc;

use ide_vt::graphics::{Loader, Medium, Pixels};
use ide_vt::{Event, Size, Terminal};

const TETRAHEDRON: &[u8] = b"v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";

/// A loader that reads `/tmp/ok` as one blue pixel and `assets/rat.obj` as a tetrahedron, and decodes anything as a
/// white picture of 20 × 40.
struct StandIn;

impl Loader for StandIn {
    fn read(&self, medium: Medium, name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        match (medium, name) {
            (Medium::File, "/tmp/ok") => Some(vec![0, 0, 255, 255]),
            (Medium::Asset, "assets/rat.obj") => Some(TETRAHEDRON.to_vec()),
            _ => None,
        }
    }

    fn decode(&self, _bytes: &[u8]) -> Option<Pixels> {
        Pixels::new(20, 40, vec![255; 20 * 40 * 4])
    }
}

/// A loader the terminal must never call itself, as it would hang on a stalled volume or decoder.
struct Hangs;

impl Loader for Hangs {
    fn read(&self, _medium: Medium, _name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        panic!("the terminal read a file while parsing")
    }

    fn decode(&self, _bytes: &[u8]) -> Option<Pixels> {
        panic!("the terminal decoded a picture while parsing")
    }
}

fn terminal_with(loader: Arc<dyn Loader>, defer: bool) -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 6 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.set_graphics_loader(loader);
    terminal.defer_loads(defer);
    terminal
}

fn terminal(defer: bool) -> Terminal {
    terminal_with(Arc::new(StandIn), defer)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[usize::try_from(n >> (18 - 6 * i) & 63).unwrap()]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Does every load the terminal handed out with the stand-in, as an owner does on another thread.
fn finish_all(terminal: &mut Terminal) {
    loop {
        let loads = terminal.take_loads();
        if loads.is_empty() {
            return;
        }
        for load in loads {
            terminal.finish_load(load.perform(&StandIn));
        }
    }
}

fn replies(terminal: &mut Terminal) -> Vec<String> {
    terminal
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Reply(bytes) => Some(String::from_utf8(bytes).unwrap()),
            _ => None,
        })
        .collect()
}

/// The text of the screen's lines, the cursor and where the images are drawn.
fn screen(terminal: &Terminal) -> (Vec<String>, (usize, usize), Vec<[f64; 4]>) {
    let lines = (0..terminal.size().lines)
        .map(|line| {
            let text = terminal.grid().view_row(line).map(|row| row.text()).unwrap_or_default();
            text.trim_end().to_string()
        })
        .collect();
    let cursor = (terminal.cursor().line, terminal.cursor().column);
    let images = terminal.visible_images().iter().map(|image| image.dest).collect();
    (lines, cursor, images)
}

fn file(name: &str) -> String {
    base64(name.as_bytes())
}

#[test]
fn parsing_never_waits_for_the_loader_and_the_output_after_a_load_waits_for_it() {
    let mut terminal = terminal_with(Arc::new(Hangs), true);
    let command = format!("ab\x1b_Ga=T,t=f,f=32,s=1,v=1,i=9;{}\x1b\\after", file("/tmp/ok"));
    terminal.advance(command.as_bytes());
    assert!(terminal.waits_for_load());
    for _ in 0..50 {
        terminal.advance(b"x");
    }
    assert_eq!(screen(&terminal).0[0], "ab", "nothing after the command shows yet");
    assert!(replies(&mut terminal).is_empty());
    let loads = terminal.take_loads();
    assert_eq!(loads.len(), 1);
    terminal.abandon_load(loads[0].id(), false);
    assert!(!terminal.waits_for_load());
    assert_eq!(
        replies(&mut terminal),
        ["\x1b_Gi=9;EBADF:Failed to read image file\x1b\\"],
        "a read given up answers as any failed read"
    );
    let text = screen(&terminal).0.concat();
    assert!(text.starts_with("abafter") && text.ends_with('x'), "{text:?}");
    assert_eq!(text.len(), "abafter".len() + 50);
}

#[test]
fn a_deferred_image_lands_where_the_program_put_it_and_answers_before_what_came_after() {
    let png = base64(b"\x89PNG not really");
    let output = format!(
        "ab\x1b_Ga=T,f=100,i=5;{png}\x1b\\after\r\n\x1b]1337;File=inline=1;width=2:{}\x07end\x1b[c",
        base64(b"a picture")
    );
    let mut inline = terminal(false);
    inline.advance(output.as_bytes());
    let mut deferred = terminal(true);
    deferred.advance(output.as_bytes());
    deferred.advance(b"more");
    assert!(deferred.waits_for_load());
    finish_all(&mut deferred);
    inline.advance(b"more");
    assert_eq!(screen(&deferred), screen(&inline));
    let answers = replies(&mut deferred);
    assert_eq!(answers, replies(&mut inline));
    assert_eq!(answers.len(), 2, "{answers:?}");
    assert_eq!(
        answers[0], "\x1b_Gi=5;OK\x1b\\",
        "the image's answer comes before the one to DA1"
    );
    assert!(answers[1].starts_with("\x1b[?"), "{answers:?}");
}

#[test]
fn commands_after_a_pending_transmission_run_in_their_order_once_it_is_done() {
    let output = format!(
        "\x1b_Ga=t,t=f,f=32,s=1,v=1,i=3;{}\x1b\\\x1b_Ga=p,i=3,p=1\x1b\\x\x1b_Ga=d,d=I,i=3\x1b\\\x1b_Ga=p,i=3\x1b\\\x1b[5n",
        file("/tmp/ok")
    );
    let mut inline = terminal(false);
    inline.advance(output.as_bytes());
    let mut deferred = terminal(true);
    deferred.advance(output.as_bytes());
    assert_eq!(deferred.take_loads().len(), 1, "one load at a time");
    // The first one was taken above and stays unanswered; the terminal gives it up only when told.
    assert!(deferred.waits_for_load());
    let mut deferred = terminal(true);
    deferred.advance(output.as_bytes());
    finish_all(&mut deferred);
    let answers = replies(&mut deferred);
    assert_eq!(
        answers,
        [
            "\x1b_Gi=3;OK\x1b\\",
            "\x1b_Gi=3,p=1;OK\x1b\\",
            "\x1b_Gi=3;ENOENT:no such image\x1b\\",
            "\x1b[0n",
        ]
    );
    assert_eq!(answers, replies(&mut inline));
    assert_eq!(screen(&deferred), screen(&inline));
}

#[test]
fn failed_and_abandoned_loads_answer_as_the_protocol_says() {
    let mut terminal = terminal(true);
    terminal.advance(format!("\x1b_Ga=t,t=f,f=32,s=1,v=1,i=1;{}\x1b\\", file("/tmp/missing")).as_bytes());
    finish_all(&mut terminal);
    assert_eq!(
        replies(&mut terminal),
        ["\x1b_Gi=1;EBADF:Failed to read image file\x1b\\"]
    );

    terminal.advance(format!("\x1b_Ga=t,f=100,i=2;{}\x1b\\", base64(b"png")).as_bytes());
    let id = terminal.take_loads()[0].id();
    terminal.abandon_load(id, true);
    assert_eq!(
        replies(&mut terminal),
        ["\x1b_Gi=2;EINVAL:the PNG does not decode\x1b\\"]
    );

    terminal.advance(format!("\x1b_Ga=t,t=f,f=100,i=3;{}\x1b\\", file("/tmp/ok")).as_bytes());
    let id = terminal.take_loads()[0].id();
    terminal.abandon_load(id, false);
    assert_eq!(
        replies(&mut terminal),
        ["\x1b_Gi=3;EBADF:Failed to read image file\x1b\\"]
    );

    terminal.advance(format!("\x1b_Ga=t,t=f,f=100,i=4,q=2;{}\x1b\\", file("/tmp/ok")).as_bytes());
    let id = terminal.take_loads()[0].id();
    terminal.abandon_load(id, true);
    assert!(replies(&mut terminal).is_empty(), "q=2 silences failures");

    terminal.advance(format!("\x1b]1337;File=inline=1:{}\x07shown", base64(b"a picture")).as_bytes());
    let id = terminal.take_loads()[0].id();
    terminal.abandon_load(id, true);
    assert!(terminal.visible_images().is_empty());
    assert!(screen(&terminal).0.concat().contains("shown"));
}

#[test]
fn an_answer_to_a_load_given_up_is_passed_over() {
    let mut terminal = terminal(true);
    terminal.advance(format!("\x1b_Ga=T,t=f,f=32,s=1,v=1,i=6;{}\x1b\\", file("/tmp/ok")).as_bytes());
    let load = terminal.take_loads().pop().unwrap();
    terminal.abandon_load(load.id(), false);
    let _ = replies(&mut terminal);
    terminal.finish_load(load.perform(&StandIn));
    assert!(replies(&mut terminal).is_empty());
    assert!(terminal.visible_images().is_empty());
}

#[test]
fn a_ratty_model_named_by_its_path_is_read_by_the_owner() {
    let send = |terminal: &mut Terminal, body: &str| terminal.advance(format!("\x1b_ratty;g;{body}\x1b\\").as_bytes());
    let mut terminal = terminal_with(Arc::new(Hangs), true);
    send(&mut terminal, "r;id=5;fmt=obj;path=assets/rat.obj");
    send(&mut terminal, "p;id=5;row=1;col=1;w=1;h=1");
    assert!(terminal.visible_objects().is_empty());
    let load = terminal.take_loads().pop().unwrap();
    terminal.finish_load(load.perform(&StandIn));
    assert_eq!(
        terminal.visible_objects().len(),
        1,
        "the placement waited for its model"
    );
}

#[test]
fn without_a_loader_nothing_waits() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 6 }, 100);
    terminal.defer_loads(true);
    terminal.advance(format!("\x1b_Ga=t,f=100,i=7;{}\x1b\\ok", base64(b"png")).as_bytes());
    assert!(!terminal.waits_for_load());
    assert_eq!(
        replies(&mut terminal),
        ["\x1b_Gi=7;EINVAL:PNG is not supported here\x1b\\"]
    );
    assert_eq!(screen(&terminal).0[0], "ok");
}
