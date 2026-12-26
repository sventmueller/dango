use std::io::{self, Cursor, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::channel;
use std::time::Duration;

use ide_vt::color::Color;

use super::fold::folded;
use super::frames::{self, Front, Heard, Program, Said};
use super::keys::{AWAY, BarKey, COMMANDS, FIXED, Layout, Typed, backspace, keys_for, typed};
use super::reaching::Way;
use super::screen::{Screen, contrast_of, dimmed, readable, rgb};
use super::stream::{News, Stream};

fn framed(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![kind];
    frame.extend(u32::try_from(payload.len()).unwrap().to_be_bytes());
    frame.extend(payload);
    frame
}

#[test]
fn the_stream_reads_in_frames_and_passes_over_what_it_does_not_know() {
    let mut stream = framed(0, b"hi");
    stream.extend(framed(1, &[0, 120, 0, 40]));
    stream.extend(framed(2, br#"{"front":{"agent":"claude"},"password":false}"#));
    stream.extend(framed(9, b"later"));
    stream.extend(framed(3, b""));
    let mut stream = Cursor::new(stream);
    let heard: Vec<Heard> = std::iter::from_fn(|| frames::read(&mut stream).unwrap()).collect();
    let front = Front {
        program: Program::Agent,
        name: Some("claude".into()),
        password: false,
    };
    assert_eq!(
        heard,
        [
            Heard::Output(b"hi".to_vec()),
            Heard::Size(120, 40),
            Heard::Front(front),
            Heard::Other,
            Heard::Ended
        ]
    );
}

#[test]
fn a_frame_cut_off_or_too_large_ends_the_stream_with_an_error() {
    assert!(frames::read(&mut Cursor::new(&[0, 0, 0, 0, 9, b'x'][..])).is_err());
    assert!(frames::read(&mut Cursor::new(&[0, 0xff, 0xff, 0xff, 0xff][..])).is_err());
}

#[test]
fn what_the_app_says_goes_out_framed() {
    let mut out = Vec::new();
    for said in [Said::Size(55, 30), Said::Claim, Said::Input(b"a".to_vec()), Said::Alive] {
        frames::write(&mut out, &said).unwrap();
    }
    let expected = [
        framed(1, &[0, 55, 0, 30]),
        framed(2, b""),
        framed(0, b"a"),
        framed(3, b""),
    ]
    .concat();
    assert_eq!(out, expected);
}

#[test]
fn every_program_has_the_keys_to_get_along_and_none_twice() {
    for program in [Program::Agent, Program::Shell, Program::Other] {
        let all: Vec<BarKey> = FIXED.iter().chain(keys_for(program)).copied().collect();
        for needed in [
            BarKey::Escape,
            BarKey::Tab,
            BarKey::Control,
            BarKey::Interrupt,
            BarKey::Left,
        ] {
            assert!(all.contains(&needed), "{program:?} lacks {needed:?}");
        }
        for (at, key) in all.iter().enumerate() {
            assert!(!all[at + 1..].contains(key), "{program:?} has {key:?} twice");
        }
    }
    assert_eq!(keys_for(Program::Agent).first(), Some(&BarKey::NewLine));
    assert!(
        AWAY.contains(&BarKey::Interrupt),
        "a program can be stopped without the keyboard"
    );
}

#[test]
fn a_line_break_is_shift_enter_where_the_program_reads_it_and_ctrl_j_elsewhere() {
    let mut screen = Screen::new(40, 10);
    assert_eq!(BarKey::NewLine.bytes(false, &screen.modes()), b"\n");
    assert_eq!(BarKey::Enter.bytes(false, &screen.modes()), b"\r");
    screen.take(b"\x1b[>1u");
    assert_eq!(BarKey::NewLine.bytes(false, &screen.modes()), b"\x1b[13;2u");
}

#[test]
fn the_keyboard_and_the_bar_send_what_a_keyboard_would() {
    let mut screen = Screen::new(40, 10);
    let modes = screen.modes();
    assert_eq!(typed('\n', false, &modes), b"\r");
    assert_eq!(typed('ä', false, &modes), "ä".as_bytes());
    assert_eq!(typed('d', true, &modes), b"\x04");
    assert_eq!(BarKey::Interrupt.bytes(false, &modes), b"\x03");
    assert_eq!(BarKey::BackTab.bytes(false, &modes), b"\x1b[Z");
    assert_eq!(backspace(&modes), b"\x7f");
    assert_eq!(BarKey::Up.bytes(false, &modes), b"\x1b[A");
    screen.take(b"\x1b[?1h");
    assert_eq!(BarKey::Up.bytes(false, &screen.modes()), b"\x1bOA");
}

#[test]
fn a_row_is_cut_where_its_look_changes_and_wide_characters_keep_the_columns() {
    let mut screen = Screen::new(20, 3);
    screen.take("ab\x1b[31mcd\x1b[0m\u{4f60}e".as_bytes());
    let cut: Vec<(usize, usize, String)> = (screen.runs(0).into_iter())
        .map(|run| (run.column, run.width, run.text.trim_end().to_owned()))
        .collect();
    assert_eq!(
        cut[..3],
        [(0, 2, "ab".into()), (2, 2, "cd".into()), (4, 2, "\u{4f60}".into())]
    );
    assert_eq!((cut[3].0, cut[3].2.as_str()), (6, "e"));
    assert!(screen.runs(1).is_empty(), "a blank row draws nothing");
    assert_eq!(screen.cursor(), Some((0, 7)));
}

#[test]
fn the_history_scrolls_and_a_program_that_reads_the_mouse_scrolls_itself() {
    let mut screen = Screen::new(20, 2);
    screen.take(b"1\r\n2\r\n3\r\n4");
    assert_eq!((screen.history(), screen.text().as_str()), (2, "3\n4"));
    screen.scroll_to(99);
    assert_eq!((screen.offset(), screen.text().as_str()), (2, "1\n2"));
    assert_eq!(screen.cursor(), None);
    assert!(!screen.scrolls_itself() && screen.click(0, 0).is_empty());
    screen.take(b"\x1b[?1000h\x1b[?1006h");
    assert!(screen.scrolls_itself());
    assert_eq!(screen.click(1, 2), b"\x1b[<0;3;2M\x1b[<0;3;2m");
    assert_eq!(screen.wheel(1, 0, 0), b"\x1b[<64;1;1M");
}

#[test]
fn lines_over_icloud_replace_each_other() {
    let mut screen = Screen::new(20, 4);
    screen.show_lines(&["a".into(), "b".into()]);
    screen.show_lines(&["b".into(), "c".into()]);
    assert_eq!(screen.text(), "b\nc");
}

fn fold(line: &str, columns: usize) -> Vec<String> {
    folded(&[line.to_owned()], columns)
}

#[test]
fn a_wide_line_folds_between_words_under_its_text() {
    assert_eq!(fold("short  ", 10), ["short"]);
    assert_eq!(fold("one two three", 8), ["one two", "three"]);
    assert_eq!(fold("  - one two three", 12), ["  - one two", "    three"]);
    assert_eq!(fold("\u{23fa} one two three", 9), ["\u{23fa} one two", "  three"]);
    assert_eq!(fold("    one two three", 12), ["    one two", "    three"]);
}

#[test]
fn a_word_wider_than_the_screen_breaks_and_a_rule_is_cut() {
    assert_eq!(fold("abcdefgh", 3), ["abc", "def", "gh"]);
    assert_eq!(fold("\u{4f60}\u{4f60}\u{4f60}", 4), ["\u{4f60}\u{4f60}", "\u{4f60}"]);
    assert_eq!(fold(&"\u{2500}".repeat(134), 5), ["\u{2500}".repeat(5)]);
    assert_eq!(fold("", 5), [""]);
    assert!(fold(&"\u{4f60} ab ".repeat(20), 2).iter().all(|line| !line.is_empty()));
}

#[test]
fn a_symbol_is_drawn_as_text_and_an_emoji_as_it_is() {
    let mut screen = Screen::new(20, 1);
    screen.take("\u{23fa} a\u{1f600}".as_bytes());
    let drawn: String = screen.runs(0).iter().map(|run| run.glyphs().into_owned()).collect();
    assert_eq!(drawn.trim_end(), "\u{23fa}\u{fe0e} a\u{1f600}");
}

#[test]
fn a_terminal_of_no_size_or_a_huge_one_is_bounded() {
    let mut screen = Screen::new(0, 0);
    assert_eq!((screen.columns(), screen.rows()), (2, 1));
    screen.resize(u16::MAX, u16::MAX);
    assert_eq!((screen.columns(), screen.rows()), (1000, 1000));
}

#[test]
fn the_colour_table_is_xterms_beyond_the_first_sixteen() {
    assert_eq!(rgb(Color::Indexed(16), true), Some((0, 0, 0)));
    assert_eq!(rgb(Color::Indexed(231), false), Some((255, 255, 255)));
    assert_eq!(rgb(Color::Indexed(196), false), Some((255, 0, 0)));
    assert_eq!(rgb(Color::Indexed(255), false), Some((238, 238, 238)));
    assert_eq!(rgb(Color::FOREGROUND, false), None);
}

#[test]
fn what_lines_name_as_running_chooses_the_keys() {
    assert_eq!(Front::of_running(None).program, Program::Shell);
    assert_eq!(Front::of_running(Some("vim")).program, Program::Other);
    assert_eq!(Front::of_running(Some("claude")).program, Program::Agent);
    let agent = Front::of_running(Some("/opt/bin/claude --resume"));
    assert_eq!((agent.program, agent.name.as_deref()), (Program::Agent, Some("claude")));
    assert_eq!(agent.command(Some("cargo test")), None);
    assert_eq!(
        Front::of_running(None).command(Some("cargo test")),
        None,
        "the list lags"
    );
    let cargo = Front::of_running(Some("cargo"));
    assert_eq!(cargo.command(Some("cargo test")), Some("cargo test"));
    assert_eq!(cargo.command(None), Some("cargo"));
}

#[test]
fn the_bar_shows_only_what_the_way_can_carry() {
    assert_eq!(Layout::of(Way::Live, true, true), Layout::Typing);
    assert_eq!(Layout::of(Way::Live, false, false), Layout::Away);
    assert_eq!(Layout::of(Way::Lines, true, true), Layout::Commands);
    assert_eq!(
        Layout::of(Way::Lines, false, true),
        Layout::Interrupt,
        "an older Mac takes no keys"
    );
    assert_eq!(Layout::of(Way::Joining, true, false), Layout::Away);
    assert_eq!(Layout::Interrupt.keys(Program::Agent), [BarKey::Interrupt]);
    assert_eq!(Layout::Commands.keys(Program::Agent), COMMANDS);
    assert_eq!(Layout::Away.keys(Program::Shell), keys_for(Program::Shell));
}

#[test]
fn a_text_of_several_lines_goes_as_one_paste_and_a_single_return_as_enter() {
    let mut modes = ide_keys::InputModes::default();
    assert_eq!(Typed::Text("\n".into()).bytes(false, &modes), b"\r");
    assert_eq!(Typed::Text("c".into()).bytes(true, &modes), [3]);
    assert_eq!(Typed::Text("ls".into()).bytes(false, &modes), b"ls");
    assert_eq!(Typed::Delete.bytes(false, &modes), backspace(&modes));
    assert_eq!(Typed::Key(BarKey::Control).bytes(false, &modes), b"");
    modes.bracketed_paste = true;
    let pasted = Typed::Text("a\nb".into()).bytes(false, &modes);
    assert!(pasted.starts_with(b"\x1b[200~") && pasted.ends_with(b"\x1b[201~"));
}

#[test]
fn a_connected_keyboard_holds_ctrl_itself() {
    let modes = Screen::new(10, 2).modes();
    assert_eq!(
        BarKey::Controlled('c').bytes(false, &modes),
        BarKey::Interrupt.bytes(false, &modes)
    );
}

#[test]
fn only_keys_that_move_repeat_while_held() {
    assert!(FIXED.iter().all(|key| key.repeats()));
    assert!(
        [BarKey::Enter, BarKey::Escape, BarKey::Interrupt]
            .iter()
            .all(|key| !key.repeats())
    );
}

/// Runs the work of a stream on a thread, as the app does.
fn on_a_thread(work: Box<dyn FnOnce() + Send>) {
    std::thread::spawn(work);
}

#[test]
fn a_stream_brings_its_news_sends_what_is_typed_and_ends_when_dropped() {
    let (app, mut server) = UnixStream::pair().unwrap();
    server.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let (wake, woken) = channel();
    let stream = Stream::open(
        move || Ok(app),
        on_a_thread,
        move || {
            let _ = wake.send(());
        },
    );
    server.write_all(&framed(0, b"hi")).unwrap();
    let mut news = Vec::new();
    while news.len() < 2 {
        woken.recv().unwrap();
        news.extend(stream.news());
    }
    assert!(matches!(news[0], News::Joined));
    assert!(matches!(&news[1], News::Heard(Heard::Output(bytes)) if bytes == b"hi"));
    stream.say(Said::Input(b"a".to_vec()));
    let mut sent = [0; 6];
    server.read_exact(&mut sent).unwrap();
    assert_eq!(sent[..], framed(0, b"a"));
    drop(stream);
    assert_eq!(server.read(&mut sent).unwrap(), 0, "the connection ends with it");
}

#[test]
fn a_stream_that_never_stood_says_why() {
    let (wake, woken) = channel();
    let refused = || Err(io::ErrorKind::ConnectionRefused.into());
    let stream = Stream::open(refused, on_a_thread, move || {
        let _ = wake.send(());
    });
    woken.recv_timeout(Duration::from_secs(10)).unwrap();
    let news = stream.news();
    assert!(matches!(&news[..], [News::Gone(why)] if why.kind() == io::ErrorKind::ConnectionRefused));
}

#[cfg(not(target_os = "ios"))]
#[test]
fn the_frames_are_those_of_the_server() {
    use ide_wire_types::frames as wire;
    let size = wire::of_size((90, 20));
    let sent = [
        wire::frames(wire::OUTPUT, b"x"),
        wire::frames(wire::SIZE, &size),
        wire::frames(wire::ENDED, b""),
    ];
    let mut sent = Cursor::new(sent.concat());
    let heard: Vec<Heard> = std::iter::from_fn(|| frames::read(&mut sent).unwrap()).collect();
    assert_eq!(heard, [Heard::Output(b"x".to_vec()), Heard::Size(90, 20), Heard::Ended]);
    let mut said = Vec::new();
    for what in [Said::Input(b"a".to_vec()), Said::Size(90, 20), Said::Claim, Said::Alive] {
        frames::write(&mut said, &what).unwrap();
    }
    let expected = [
        wire::frames(wire::INPUT, b"a"),
        wire::frames(wire::OWN_SIZE, &size),
        wire::frames(wire::TAKE_SIZE, b""),
        wire::frames(wire::ALIVE, b""),
    ];
    assert_eq!(said, expected.concat());
}

#[test]
fn every_key_that_goes_as_a_command_has_a_name_for_it() {
    let commands = AWAY.iter().chain(&COMMANDS).filter(|key| **key != BarKey::Interrupt);
    assert!(commands.into_iter().all(|key| key.named().is_some()));
}

#[test]
fn pale_text_is_darkened_on_white_and_dark_text_lightened_on_black() {
    let (white, black) = ((255, 255, 255), (0, 0, 0));
    assert_eq!(
        readable((0xc4, 0x1a, 0x16), white),
        (0xc4, 0x1a, 0x16),
        "readable as it is"
    );
    let pale = readable((177, 185, 249), white);
    assert!(pale.0 < 177 && pale.2 > pale.0, "darker, and still blue: {pale:?}");
    assert!(readable((40, 40, 90), black).2 > 90);
    assert_eq!(readable(white, white), white, "hidden on purpose");
    for index in 0..16 {
        for (dark, back) in [(false, white), (true, black)] {
            let text = rgb(Color::Named(index), dark).unwrap();
            for text in [text, dimmed(text, back)] {
                let shown = contrast_of(readable(text, back), back);
                assert!(shown >= 4.5 || text == back, "colour {index}, dark {dark}: {shown}");
            }
        }
    }
}
