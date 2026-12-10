//! kitty's graphics protocol in the core (E27, F23): transmission, placement, queries, deletion, scrolling and
//! Unicode placeholders, with a stand-in for the owner's loader.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::sync::Arc;

use ide_vt::graphics::{Loader, Medium, Pixels};
use ide_vt::{Event, Size, Terminal};

/// A loader that decodes any "PNG" as one red pixel and reads only the file `/tmp/ok`.
struct StandIn;

impl Loader for StandIn {
    fn read(&self, medium: Medium, name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        (medium == Medium::File && name == "/tmp/ok").then(|| vec![0, 0, 255, 255])
    }

    fn decode(&self, _bytes: &[u8]) -> Option<Pixels> {
        Pixels::new(1, 1, vec![255, 0, 0, 255])
    }
}

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 5 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.set_graphics_loader(Arc::new(StandIn));
    terminal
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

/// A 2 × 2 RGBA image of four colours.
fn square() -> Vec<u8> {
    vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]
}

#[test]
fn an_image_sent_and_shown_lands_at_the_cursor_moves_it_and_is_acknowledged() {
    let mut terminal = terminal();
    terminal.advance(b"ab");
    let command = format!("\x1b_Ga=T,f=32,s=2,v=2,i=7;{}\x1b\\", base64(&square()));
    terminal.advance(command.as_bytes());
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=7;OK\x1b\\".to_string()]);
    let drawn = terminal.visible_images();
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].dest, [20.0, 0.0, 2.0, 2.0]);
    assert_eq!(drawn[0].source, [0.0, 0.0, 2.0, 2.0]);
    assert_eq!(drawn[0].pixels.rgba, square());
    assert_eq!(
        terminal.cursor().column,
        3,
        "the cursor moves past the image's one column"
    );
}

#[test]
fn chunks_join_compressed_rgb_inflates_and_cells_scale_it() {
    let mut terminal = terminal();
    let rgb: Vec<u8> = (0..4).flat_map(|_| [9u8, 8, 7]).collect();
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6);
    let encoded = base64(&packed);
    let (first, rest) = encoded.split_at(encoded.len() / 2 / 4 * 4);
    let command = format!("\x1b_Ga=T,f=24,s=2,v=2,o=z,c=4,r=1,q=1,m=1;{first}\x1b\\\x1b_Gm=0;{rest}\x1b\\");
    terminal.advance(command.as_bytes());
    let drawn = terminal.visible_images();
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].pixels.rgba[..4], [9, 8, 7, 255]);
    // Four cells of 10 × 20 pixels hold the 2 × 2 image at 20 × 20, centred.
    assert_eq!(drawn[0].dest, [10.0, 0.0, 20.0, 20.0]);
}

#[test]
fn queries_answer_without_storing_and_feature_queries_name_what_is_supported() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\");
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=31;OK\x1b\\".to_string()]);
    assert!(terminal.visible_images().is_empty());
    terminal.advance(b"\x1b_Ga=q,i=32,e=T,U=1,C=1,y=9\x1b\\");
    let reply = replies(&mut terminal).pop().unwrap();
    for part in ["i=32", "e=T", "U=1", "C=1", "y=9", "OK"] {
        assert!(reply.contains(part), "{reply:?} lacks {part}");
    }
    terminal.advance(b"\x1b_Gi=33,s=2,v=2,a=q,f=32;AAAA\x1b\\");
    assert!(replies(&mut terminal).pop().unwrap().contains("ENODATA"));
}

#[test]
fn deleting_by_id_or_all_on_screen_removes_placements() {
    let mut terminal = terminal();
    let send = |id: u32| format!("\x1b_Ga=T,f=32,s=2,v=2,i={id},q=2;{}\x1b\\", base64(&square()));
    terminal.advance(send(1).as_bytes());
    terminal.advance(send(2).as_bytes());
    assert_eq!(terminal.visible_images().len(), 2);
    terminal.advance(b"\x1b_Ga=d,d=i,i=1\x1b\\");
    assert_eq!(terminal.visible_images().len(), 1);
    terminal.advance(b"\x1b_Ga=d\x1b\\");
    assert!(terminal.visible_images().is_empty());
    terminal.advance(b"\x1b_Ga=p,i=2,q=1\x1b\\");
    assert_eq!(
        terminal.visible_images().len(),
        1,
        "a lowercase delete keeps the image for another placement"
    );
}

#[test]
fn an_image_scrolls_with_its_row_and_goes_when_the_history_drops_it() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 5 }, 3);
    terminal.set_cell_pixels(10, 20);
    terminal.advance(format!("\x1b_Ga=T,f=32,s=2,v=2,C=1;{}\x1b\\", base64(&square())).as_bytes());
    terminal.advance(b"\r\n\r\n");
    assert_eq!(terminal.visible_images()[0].dest[1], 0.0);
    terminal.advance(b"\r\n\r\n\r\n");
    assert!(
        terminal.visible_images().is_empty(),
        "its row is in the history, above the view"
    );
    terminal.grid_mut().scroll_view(1000);
    assert_eq!(terminal.visible_images().len(), 1, "scrolled back, it shows again");
    terminal.grid_mut().scroll_view(-1000);
    terminal.advance(b"\r\n\r\n\r\n\r\n");
    terminal.grid_mut().scroll_view(1000);
    assert!(terminal.visible_images().is_empty(), "the history dropped its row");
}

#[test]
fn unicode_placeholders_show_the_parts_of_a_virtual_placement() {
    let mut terminal = terminal();
    terminal.advance(
        format!(
            "\x1b_Ga=T,U=1,f=32,s=2,v=2,i=42,c=2,r=1,q=2;{}\x1b\\",
            base64(&square())
        )
        .as_bytes(),
    );
    assert!(
        terminal.visible_images().is_empty(),
        "a virtual placement shows nothing by itself"
    );
    terminal.advance("\x1b[38;5;42m\u{10EEEE}\u{305}\u{305}\u{10EEEE}\x1b[39m".as_bytes());
    let drawn = terminal.visible_images();
    assert_eq!(drawn.len(), 2);
    // The square image fills the two cells of 10 × 20, 20 × 20 together; each cell shows its half.
    assert_eq!(drawn[0].dest, [0.0, 0.0, 10.0, 20.0]);
    assert_eq!(drawn[0].source, [0.0, 0.0, 1.0, 2.0]);
    assert_eq!(drawn[1].dest, [10.0, 0.0, 10.0, 20.0]);
    assert_eq!(drawn[1].source, [1.0, 0.0, 1.0, 2.0]);
}

#[test]
fn relative_placements_follow_their_parent_and_refuse_cycles() {
    let mut terminal = terminal();
    let send = |id: u32| format!("\x1b_Gf=32,s=2,v=2,i={id},q=2;{}\x1b\\", base64(&square()));
    terminal.advance(send(1).as_bytes());
    terminal.advance(send(2).as_bytes());
    terminal.advance(b"\x1b[2;3H\x1b_Ga=p,i=1,p=1,q=2\x1b\\");
    terminal.advance(b"\x1b_Ga=p,i=2,p=5,P=1,Q=1,H=2,V=1\x1b\\");
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=2,p=5;OK\x1b\\".to_string()]);
    let drawn = terminal.visible_images();
    let child = drawn.iter().find(|image| image.dest[0] > 20.0).unwrap();
    assert_eq!(child.dest[..2], [40.0, 40.0]);
    terminal.advance(b"\x1b_Ga=p,i=1,p=1,P=2,Q=5\x1b\\");
    assert!(replies(&mut terminal).pop().unwrap().contains("ECYCLE"));
}

#[test]
fn png_decodes_through_the_loader_files_read_only_where_it_allows_and_failures_say_nothing_more() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b_Ga=T,f=100,i=3;iVBORw0KGgo=\x1b\\");
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=3;OK\x1b\\".to_string()]);
    terminal.advance(format!("\x1b_Ga=t,t=f,f=32,s=1,v=1,i=4;{}\x1b\\", base64(b"/tmp/ok")).as_bytes());
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=4;OK\x1b\\".to_string()]);
    terminal.advance(format!("\x1b_Ga=t,t=f,f=32,s=1,v=1,i=5;{}\x1b\\", base64(b"/etc/passwd")).as_bytes());
    assert_eq!(
        replies(&mut terminal),
        vec!["\x1b_Gi=5;EBADF:Failed to read image file\x1b\\".to_string()]
    );
    let mut bare = Terminal::new(Size { columns: 20, lines: 5 }, 0);
    bare.advance(format!("\x1b_Ga=t,t=f,f=32,s=1,v=1,i=6;{}\x1b\\", base64(b"/tmp/ok")).as_bytes());
    assert_eq!(
        replies(&mut bare),
        vec!["\x1b_Gi=6;EBADF:Failed to read image file\x1b\\".to_string()]
    );
}

#[test]
fn image_numbers_get_a_fresh_id_and_i_with_i_is_refused() {
    let mut terminal = terminal();
    terminal.advance(format!("\x1b_Gf=32,s=2,v=2,I=13;{}\x1b\\", base64(&square())).as_bytes());
    let reply = replies(&mut terminal).pop().unwrap();
    assert!(reply.contains(",I=13;OK"), "{reply:?}");
    assert!(!reply.starts_with("\x1b_Gi=0"), "{reply:?}");
    terminal.advance(b"\x1b_Gi=1,I=2;\x1b\\");
    assert!(replies(&mut terminal).pop().unwrap().contains("EINVAL"));
}

#[test]
fn clearing_the_screen_and_a_full_reset_remove_images() {
    let mut terminal = terminal();
    terminal.advance(format!("\x1b_Ga=T,f=32,s=2,v=2;{}\x1b\\", base64(&square())).as_bytes());
    assert_eq!(terminal.visible_images().len(), 1);
    terminal.advance(b"\x1b[2J");
    assert!(terminal.visible_images().is_empty());
    terminal.advance(format!("\x1b_Ga=T,f=32,s=2,v=2;{}\x1b\\", base64(&square())).as_bytes());
    terminal.advance(b"\x1bc");
    assert!(terminal.visible_images().is_empty());
}

#[test]
fn more_data_than_the_pixels_need_is_cut_and_less_is_refused() {
    let mut terminal = terminal();
    terminal.advance(format!("\x1b_Ga=q,i=1,s=1,v=1,f=24;{}\x1b\\", base64(b"12345")).as_bytes());
    assert_eq!(replies(&mut terminal), vec!["\x1b_Gi=1;OK\x1b\\".to_string()]);
    terminal.advance(format!("\x1b_Ga=q,i=2,s=2,v=1,f=24;{}\x1b\\", base64(b"12345")).as_bytes());
    assert!(replies(&mut terminal).pop().unwrap().contains("ENODATA"));
}

/// A one pixel wide image two rows of 20 pixels tall, placed at the cursor without moving it.
fn tall(terminal: &mut Terminal) {
    let pixels: Vec<u8> = (0..40u8).flat_map(|y| [y, 0, 0, 255]).collect();
    terminal.advance(format!("\x1b_Ga=T,f=32,s=1,v=40,C=1,q=2;{}\x1b\\", base64(&pixels)).as_bytes());
}

fn shown(terminal: &Terminal) -> Vec<([f64; 4], [f64; 4])> {
    terminal
        .visible_images()
        .iter()
        .map(|image| (image.dest, image.source))
        .collect()
}

#[test]
fn within_margins_an_image_moves_with_the_text_and_is_cut_at_the_top_margin() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 10 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[3;8r\x1b[4;1H");
    tall(&mut terminal);
    terminal.advance(b"\x1b[8;1H\n");
    assert_eq!(shown(&terminal), vec![([0.0, 40.0, 1.0, 40.0], [0.0, 0.0, 1.0, 40.0])]);
    terminal.advance(b"\n");
    assert_eq!(
        shown(&terminal),
        vec![([0.0, 40.0, 1.0, 20.0], [0.0, 20.0, 1.0, 20.0])],
        "its top row is cut"
    );
    terminal.advance(b"\n");
    assert!(shown(&terminal).is_empty(), "nothing of it is left");
}

#[test]
fn an_image_reaching_past_the_margins_stays_where_it_is() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 10 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[5;1H");
    tall(&mut terminal);
    terminal.advance(b"\x1b[3;5r\x1b[5;1H\n\n");
    assert_eq!(shown(&terminal), vec![([0.0, 80.0, 1.0, 40.0], [0.0, 0.0, 1.0, 40.0])]);
}

#[test]
fn scrolling_down_within_margins_cuts_an_image_at_the_bottom_margin() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 10 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[3;8r\x1b[7;1H");
    tall(&mut terminal);
    terminal.advance(b"\x1b[3;1H\x1bM");
    assert_eq!(shown(&terminal), vec![([0.0, 140.0, 1.0, 20.0], [0.0, 0.0, 1.0, 20.0])]);
    terminal.advance(b"\x1bM");
    assert!(shown(&terminal).is_empty());
}

#[test]
fn on_the_alternate_screen_an_image_scrolling_off_the_top_is_cut() {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 4 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[?1049h\x1b[H");
    tall(&mut terminal);
    terminal.advance(b"\x1b[4;1H\n");
    assert_eq!(shown(&terminal), vec![([0.0, 0.0, 1.0, 20.0], [0.0, 20.0, 1.0, 20.0])]);
    terminal.advance(b"\x1b[?1049l");
    assert!(shown(&terminal).is_empty(), "the main screen has none");
}

#[test]
fn text_written_or_erased_over_an_image_leaves_it() {
    let mut terminal = terminal();
    terminal.advance(format!("\x1b_Ga=T,f=32,s=2,v=2,C=1;{}\x1b\\", base64(&square())).as_bytes());
    terminal.advance(b"over it\x1b[H\x1b[K\x1b[J\x1b[5X\x1b[1J\x1b[2K\x1b[P\x1b[@");
    assert_eq!(terminal.visible_images().len(), 1);
}

#[test]
fn an_image_of_millions_of_rows_moves_the_cursor_without_taking_long() {
    let mut terminal = terminal();
    let started = std::time::Instant::now();
    terminal.advance(format!("\x1b_Ga=T,f=32,s=1,v=1,c=2109049,q=2;{}\x1b\\", base64(&[0, 0, 0, 255])).as_bytes());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(terminal.cursor().line, 4);
}

#[test]
fn terminals_sharing_a_budget_drop_the_images_of_the_hidden_one_first_once_it_runs() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let budget = ide_vt::graphics::ImageBudget::new(16, 1 << 20);
    let woken = Arc::new(AtomicBool::new(false));
    let (mut hidden, mut shown) = (terminal(), terminal());
    let flag = Arc::clone(&woken);
    hidden.set_image_budget(&budget, Arc::new(move || flag.store(true, Ordering::Release)));
    shown.set_image_budget(&budget, Arc::new(|| {}));
    hidden.set_images_visible(false);
    shown.set_images_visible(true);
    let image = |id: u32| format!("\x1b_Ga=T,f=32,s=2,v=2,i={id};{}\x1b\\", base64(&square()));
    hidden.advance(image(1).as_bytes());
    assert_eq!(budget.used(), 16);
    shown.advance(image(2).as_bytes());
    assert!(
        woken.load(Ordering::Acquire),
        "the hidden terminal is asked to give up its image"
    );
    assert_eq!(shown.visible_images().len(), 1, "the terminal on screen keeps its own");
    assert_eq!(hidden.visible_images().len(), 1, "until the hidden one runs again");
    assert!(hidden.keep_image_budget());
    assert!(hidden.visible_images().is_empty());
    assert_eq!(budget.used(), 16);
}

#[test]
fn a_transmission_in_chunks_past_the_shared_room_for_loading_fails() {
    let budget = ide_vt::graphics::ImageBudget::new(1 << 20, 8);
    let mut terminal = terminal();
    terminal.set_image_budget(&budget, Arc::new(|| {}));
    let data = base64(&square());
    let (first, rest) = data.split_at(8);
    terminal.advance(format!("\x1b_Ga=T,f=32,s=2,v=2,i=3,m=1;{first}\x1b\\").as_bytes());
    terminal.advance(format!("\x1b_Gm=0;{rest}\x1b\\").as_bytes());
    assert_eq!(
        replies(&mut terminal),
        vec!["\x1b_Gi=3;ENOSPC:too many images are loading\x1b\\".to_string()]
    );
    assert!(terminal.visible_images().is_empty());
    assert_eq!(budget.loading(), 0, "the failed transmission holds no room");
}
