use super::*;
use crate::Event;

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(Size { columns: 20, lines: 5 }, 100);
    terminal.set_cell_pixels(10, 20);
    terminal
}

fn replies(terminal: &mut Terminal) -> Vec<String> {
    terminal
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Reply(bytes) => Some(String::from_utf8(bytes).unwrap_or_default()),
            _ => None,
        })
        .collect()
}

fn send(terminal: &mut Terminal, apc: &str) -> Vec<String> {
    terminal.advance(format!("\x1b_G{apc}\x1b\\").as_bytes());
    replies(terminal)
}

fn reply(message: &str) -> Vec<String> {
    vec![format!("\x1b_G{message}\x1b\\")]
}

/// Four bytes of RGBA in base64, a one-pixel image.
const PIXEL: &str = "AAAA/w==";
/// A 2 × 2 RGBA image in base64.
const SQUARE: &str = "/wAA/wD/AP8AAP///////w==";

#[test]
fn control_data_takes_defaults_and_remembers_the_keys_given() {
    let command = parse(b"").unwrap_or_default();
    assert_eq!(
        (command.action, command.format, command.medium, command.delete),
        (b't', 32, b'd', b'a')
    );
    let command = parse(b"a=T,i=0,z=-3,H=-1,o=z,m=1,e=f,s=0,x=5,,").unwrap_or_default();
    assert_eq!(command.action, b'T');
    assert_eq!((command.z, command.h), (-3, -1));
    assert!(command.compressed && command.more);
    assert_eq!(command.feature, Some(b'f'));
    assert_eq!(command.source[0], 5);
    let given: Vec<(u8, &str)> = command.given.iter().map(|(k, v)| (*k, v.as_str())).collect();
    assert_eq!(
        given,
        vec![(b'z', "-3"), (b'H', "-1"), (b'o', "z"), (b'e', "f"), (b'x', "5")]
    );
    for bad in [&b"ab=1"[..], b"a", b"s=x", b"z=1.5", b"\xff=1", b"q=-1"] {
        assert!(parse(bad).is_none(), "{bad:?}");
    }
}

#[test]
fn pixels_are_read_in_each_format_and_cut_to_the_size() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b]4;1;rgb:ff/00/00\x1b\\");
    let command = |format: u32, width: u32| Command {
        format,
        width,
        height: 1,
        ..Command::default()
    };
    let read = |format: u32, width: u32, data: &[u8]| {
        command(format, width).pixels(Outcome::Bytes(data.to_vec()), &terminal.palette)
    };
    assert_eq!(
        read(24, 2, &[1, 2, 3, 4, 5, 6, 7]).map(|p| p.rgba),
        Ok(vec![1, 2, 3, 255, 4, 5, 6, 255])
    );
    assert_eq!(read(32, 1, &[1, 2, 3, 4, 5]).map(|p| p.rgba), Ok(vec![1, 2, 3, 4]));
    assert_eq!(
        read(8, 2, &[1, 1]).map(|p| p.rgba),
        Ok(vec![255, 0, 0, 255, 255, 0, 0, 255])
    );
    assert_eq!(read(16, 1, &[1, 9]).map(|p| p.rgba), Ok(vec![255, 0, 0, 9]));
    assert_eq!(read(7, 1, &[1]).map(|p| p.rgba), Err("EINVAL:unknown format"));
    assert_eq!(
        read(32, 2, &[1, 2, 3, 4]).map(|p| p.rgba),
        Err("ENODATA:the data does not match the size")
    );
    let decoded = Pixels::new(1, 1, vec![9, 9, 9, 9]).unwrap_or_else(|| panic!("a pixel"));
    assert_eq!(
        command(100, 0)
            .pixels(Outcome::Pixels(decoded.clone()), &terminal.palette)
            .map(|p| p.rgba),
        Ok(decoded.rgba)
    );
}

#[test]
fn indexed_images_read_the_256_colours_then_background_and_foreground() {
    assert_eq!(indexed_slot(0), 0);
    assert_eq!(indexed_slot(247), 247);
    assert_eq!(indexed_slot(248), super::super::colors::BACKGROUND);
    assert_eq!(indexed_slot(249), super::super::colors::FOREGROUND);
    assert_eq!(indexed_slot(255), super::super::colors::FOREGROUND);
}

#[test]
fn commands_that_cannot_be_carried_out_say_why() {
    let mut terminal = terminal();
    assert!(
        send(&mut terminal, "i=5,s=x").is_empty(),
        "malformed control data names no image"
    );
    assert_eq!(send(&mut terminal, "a=Z,i=3"), reply("i=3;EINVAL:unsupported action"));
    assert_eq!(
        send(&mut terminal, "a=t,t=x,i=3;"),
        reply("i=3;EINVAL:unknown transmission medium")
    );
    assert_eq!(send(&mut terminal, "a=t,i=3;@@@@"), reply("i=3;EINVAL:bad base64"));
    assert_eq!(send(&mut terminal, "a=p,i=99"), reply("i=99;ENOENT:no such image"));
    assert_eq!(send(&mut terminal, "a=t,i=3,q=2;@@@@"), Vec::<String>::new());
    assert_eq!(
        send(&mut terminal, "a=t,i=3,f=7,s=1,v=1;AA=="),
        reply("i=3;EINVAL:unknown format")
    );
}

#[test]
fn a_transmission_whose_chunk_is_broken_fails_at_its_end_and_keeps_its_last_quiet() {
    let mut terminal = terminal();
    assert!(send(&mut terminal, "a=t,f=32,s=1,v=1,i=3,m=1;AAAA").is_empty());
    assert!(send(&mut terminal, "m=1;@@@@").is_empty());
    assert!(send(&mut terminal, "m=1;AAAA").is_empty(), "the rest is dropped");
    assert_eq!(send(&mut terminal, "m=0;"), reply("i=3;EINVAL:bad base64"));
    assert!(send(&mut terminal, "a=t,f=32,s=1,v=1,i=4,m=1;AAAA").is_empty());
    assert!(
        send(&mut terminal, "q=2,m=0;@@@@").is_empty(),
        "the last chunk asked for quiet"
    );
    assert!(send(&mut terminal, "a=t,f=32,s=1,v=1,i=5,m=1;AAAA").is_empty());
    assert_eq!(send(&mut terminal, "m=0;/w=="), reply("i=5;OK"));
}

#[test]
fn placements_refuse_missing_parents_virtual_relatives_and_chains_too_long() {
    let mut terminal = terminal();
    for id in 1..=11 {
        assert!(send(&mut terminal, &format!("f=32,s=1,v=1,i={id},q=2;{PIXEL}")).is_empty());
    }
    assert_eq!(
        send(&mut terminal, "a=p,i=1,U=1,P=2"),
        reply("i=1;EINVAL:a virtual placement cannot be relative")
    );
    assert_eq!(
        send(&mut terminal, "a=p,i=1,P=42"),
        reply("i=1;ENOPARENT:no such parent image")
    );
    assert_eq!(
        send(&mut terminal, "a=p,i=1,P=2"),
        reply("i=1;ENOPARENT:no such parent placement")
    );
    assert!(send(&mut terminal, "a=p,i=1,p=1,q=1").is_empty());
    for id in 2..=10 {
        let parent = id - 1;
        assert!(
            send(&mut terminal, &format!("a=p,i={id},p=1,P={parent},Q=1,q=1")).is_empty(),
            "image {id}"
        );
    }
    assert_eq!(
        send(&mut terminal, "a=p,i=11,p=1,P=10,Q=1"),
        reply("i=11,p=1;ETOODEEP:the chain of relative placements is too long")
    );
    assert_eq!(terminal.visible_images().len(), 10);
}

#[test]
fn feature_queries_name_only_the_keys_this_terminal_supports() {
    let mut terminal = terminal();
    let cases = [
        ("e=t,f=100,t=s,o=x,S=9", "i=1,e=t,f=100,t=s,S=9"),
        ("e=p,C=2,P=3,z=-1", "i=1,e=p,P=3,z=-1"),
        ("e=f,f=24,t=q,X=2", "i=1,e=f,f=24,X=2"),
        ("e=a,s=4,v=2", "i=1,e=a,v=2"),
        ("e=c,C=1,w=3,s=1", "i=1,e=c,C=1,w=3"),
        ("e=d,d=k,x=3", "i=1,e=d,x=3"),
        ("e=d,d=Z", "i=1,e=d,d=Z"),
        ("e=Z,s=1", "i=1"),
    ];
    for (query, answer) in cases {
        assert_eq!(
            send(&mut terminal, &format!("a=q,i=1,{query}")),
            reply(&format!("{answer};OK")),
            "{query}"
        );
    }
    assert!(send(&mut terminal, "a=q,i=1,q=1,e=t,f=32").is_empty());
}

/// A terminal with four 2 × 2 images, each in one cell: 1 at line 1 column 1, 2 and 3 (`z=7`) at line 2 column 3,
/// and 4 at line 4 column 5, counted from 1.
fn scene() -> Terminal {
    let mut terminal = terminal();
    for (id, line, column, z) in [(1, 1, 1, 0), (2, 2, 3, 0), (3, 2, 3, 7), (4, 4, 5, 0)] {
        terminal.advance(format!("\x1b[{line};{column}H").as_bytes());
        assert!(
            send(
                &mut terminal,
                &format!("a=T,f=32,s=2,v=2,i={id},C=1,z={z},q=2;{SQUARE}")
            )
            .is_empty()
        );
    }
    assert_eq!(terminal.visible_images().len(), 4);
    terminal
}

fn left_after(delete: &str) -> usize {
    let mut terminal = scene();
    terminal.advance(b"\x1b[1;1H");
    send(&mut terminal, &format!("a=d,{delete}"));
    terminal.visible_images().len()
}

#[test]
fn deletion_picks_placements_by_cell_column_row_layer_and_id_range() {
    assert_eq!(left_after("d=c"), 3, "under the cursor");
    assert_eq!(left_after("d=p,x=3,y=2"), 2, "in a cell");
    assert_eq!(left_after("d=q,x=3,y=2,z=7"), 3, "in a cell and a layer");
    assert_eq!(left_after("d=x,x=5"), 3, "in a column");
    assert_eq!(left_after("d=y,y=2"), 2, "in a row");
    assert_eq!(left_after("d=z,z=7"), 3, "in a layer");
    assert_eq!(left_after("d=r,x=2,y=3"), 2, "of the ids 2 to 3");
    assert_eq!(left_after("d=i,i=42"), 4, "of no image");
    assert_eq!(left_after("d=n,I=42"), 4, "of no image number");
    assert_eq!(left_after("d=k"), 4, "an unknown kind");
}

#[test]
fn an_upper_case_deletion_frees_the_images_too() {
    let mut terminal = scene();
    send(&mut terminal, "a=d,d=r,x=2,y=3");
    assert_eq!(
        send(&mut terminal, "a=p,i=2,C=1"),
        reply("i=2;OK"),
        "kept by a lower-case delete"
    );
    send(&mut terminal, "a=d,d=R,x=2,y=3");
    assert_eq!(send(&mut terminal, "a=p,i=2"), reply("i=2;ENOENT:no such image"));
    send(&mut terminal, "a=d,d=I,i=4");
    assert_eq!(send(&mut terminal, "a=p,i=4"), reply("i=4;ENOENT:no such image"));
    send(&mut terminal, &format!("f=32,s=2,v=2,I=5,q=2;{SQUARE}"));
    send(&mut terminal, "a=p,I=5,C=1,q=2");
    let before = terminal.visible_images().len();
    send(&mut terminal, "a=d,d=N,I=5");
    assert_eq!(terminal.visible_images().len(), before - 1);
    let answer = send(&mut terminal, "a=p,I=5");
    assert!(answer[0].ends_with(",I=5;ENOENT:no such image\x1b\\"), "{answer:?}");
}

#[test]
fn a_placement_relative_to_any_of_its_parents_survives_a_clean_up() {
    let mut terminal = terminal();
    send(&mut terminal, &format!("a=T,i=1,p=5,s=1,v=1,q=1;{PIXEL}"));
    send(&mut terminal, &format!("a=t,i=2,s=1,v=1,q=1;{PIXEL}"));
    assert!(send(&mut terminal, "a=p,i=2,P=1,H=1,q=1").is_empty());
    assert_eq!(terminal.visible_images().len(), 2);
    terminal.advance(b"\x1b[?1049h\x1b[?1049l");
    assert_eq!(terminal.visible_images().len(), 2);
}
