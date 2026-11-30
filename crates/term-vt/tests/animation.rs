//! Animation in kitty's graphics protocol (E27, F23): frames over a colour or an earlier frame, run by their gaps,
//! looped, loaded, stopped, shown by hand and composed.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::time::{Duration, Instant};

use term_vt::{Event, Size, Terminal};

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

/// A terminal showing image 1, two pixels of red, with a second frame whose right pixel is green over blue.
fn animated() -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 5 }, 100);
    terminal.set_cell_pixels(10, 20);
    let red = [255, 0, 0, 255, 255, 0, 0, 255];
    terminal.advance(format!("\x1b_Ga=T,f=32,s=2,v=1,i=1,q=2;{}\x1b\\", base64(&red)).as_bytes());
    // Background opaque blue, a one pixel frame of green at x=1.
    let blue = 0x0000_ffffu32;
    terminal.advance(
        format!(
            "\x1b_Ga=f,i=1,f=32,s=1,v=1,x=1,Y={blue},z=100;{}\x1b\\",
            base64(&[0, 255, 0, 255])
        )
        .as_bytes(),
    );
    terminal
}

fn shown(terminal: &Terminal) -> Vec<u8> {
    terminal.visible_images()[0].pixels.rgba.clone()
}

#[test]
fn a_frame_is_composed_over_its_background_and_shown_by_hand() {
    let mut terminal = animated();
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=1;OK\x1b\\".to_string()]);
    assert_eq!(
        shown(&terminal),
        [255, 0, 0, 255, 255, 0, 0, 255],
        "the root frame shows until told otherwise"
    );
    terminal.advance(b"\x1b_Ga=a,i=1,c=2\x1b\\");
    assert_eq!(shown(&terminal), [0, 0, 255, 255, 0, 255, 0, 255]);
}

#[test]
fn a_running_animation_steps_by_its_gaps_and_loops_as_often_as_asked() {
    let mut terminal = animated();
    terminal.advance(b"\x1b_Ga=a,i=1,r=1,z=50,q=2\x1b\\\x1b_Ga=a,i=1,s=3,v=2,q=2\x1b\\");
    let start = Instant::now();
    let first = terminal.next_animation().unwrap();
    assert!(first <= start + Duration::from_millis(50));
    assert!(terminal.animate(first));
    assert_eq!(
        shown(&terminal)[4..],
        [0, 255, 0, 255],
        "the second frame after the root's 50 ms"
    );
    let second = terminal.next_animation().unwrap();
    assert!(second >= first + Duration::from_millis(100));
    assert!(terminal.animate(second), "back to the root: the one loop v=2 asks for");
    let third = terminal.next_animation().unwrap();
    terminal.animate(third);
    assert_eq!(shown(&terminal)[4..], [0, 255, 0, 255]);
    let last = terminal.next_animation().unwrap();
    assert!(!terminal.animate(last), "after the last frame's gap it stays there");
    assert!(terminal.next_animation().is_none(), "and stops");
}

#[test]
fn loading_waits_at_the_last_frame_until_more_come_and_stopping_stops() {
    let mut terminal = animated();
    terminal.advance(b"\x1b_Ga=a,i=1,c=2,s=2,q=2\x1b\\");
    let due = terminal.next_animation().unwrap();
    terminal.animate(due);
    assert!(terminal.next_animation().is_none(), "waits at the last frame");
    terminal.advance(format!("\x1b_Ga=f,i=1,f=32,s=2,v=1,c=1,q=2;{}\x1b\\", base64(&[0; 8])).as_bytes());
    assert!(terminal.next_animation().is_some(), "a new frame lets it go on");
    terminal.advance(b"\x1b_Ga=a,i=1,s=1,q=2\x1b\\");
    assert!(terminal.next_animation().is_none());
}

#[test]
fn composing_copies_a_rectangle_and_refuses_bad_ones() {
    let mut terminal = animated();
    replies(&mut terminal);
    terminal.advance(b"\x1b_Ga=c,i=1,r=2,c=1,w=1,h=1,X=1,x=0,C=1\x1b\\\x1b_Ga=a,i=1,c=1\x1b\\");
    assert!(
        replies(&mut terminal).is_empty(),
        "success goes unanswered, as in kitty"
    );
    assert_eq!(
        shown(&terminal)[..4],
        [0, 255, 0, 255],
        "green copied onto the root's left pixel"
    );
    terminal.advance(b"\x1b_Ga=c,i=1,r=2,c=1,w=2,h=1,X=1\x1b\\");
    assert!(replies(&mut terminal)[0].contains("EINVAL"));
    terminal.advance(b"\x1b_Ga=c,i=1,r=9,c=1\x1b\\");
    assert!(replies(&mut terminal)[0].contains("ENOENT"));
    terminal.advance(b"\x1b_Ga=q,i=5,e=f\x1b\\\x1b_Ga=q,i=6,e=a,s=3\x1b\\");
    let answers = replies(&mut terminal);
    assert!(
        answers[0].contains("e=f") && answers[0].ends_with("OK\x1b\\"),
        "{answers:?}"
    );
    assert!(answers[1].contains("s=3"), "{answers:?}");
}

#[test]
fn an_animation_asks_for_frames_only_while_a_placement_of_it_shows() {
    let mut terminal = animated();
    terminal.advance(b"\x1b_Ga=a,i=1,s=3,q=2\x1b\\");
    assert!(terminal.next_animation().is_some(), "it loops while it shows");
    terminal.advance(b"\x1b_Ga=d,d=i,i=1\x1b\\");
    assert!(
        terminal.next_animation().is_none(),
        "without a placement nothing shows its frames"
    );
    assert!(!terminal.animate(Instant::now() + Duration::from_secs(1)));
    terminal.advance(b"\x1b_Ga=p,i=1,q=2\x1b\\");
    assert!(terminal.next_animation().is_some());
    terminal.advance(b"\r\n\r\n\r\n\r\n\r\n\r\n\r\n");
    assert!(terminal.visible_images().is_empty());
    assert!(
        terminal.next_animation().is_none(),
        "nor while its row is above the view"
    );
    terminal.grid_mut().scroll_view(100);
    assert!(terminal.next_animation().is_some(), "scrolled back to, it goes on");
}
