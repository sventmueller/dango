use super::*;

const SMALL: Limits = Limits { total: 100, open: 2 };

fn joined(joiner: &mut Joiner, frames: &[Vec<u8>]) -> io::Result<Vec<Joined>> {
    let bytes = frames.concat();
    let mut reader = bytes.as_slice();
    frames.iter().map(|_| joiner.read(&mut reader)).collect()
}

fn refused(frames: &[Vec<u8>]) -> bool {
    let error = joined(&mut Joiner::new(SMALL), frames).expect_err("it does not fit");
    error.kind() == io::ErrorKind::InvalidData
}

#[test]
fn the_pieces_of_two_messages_join_in_their_order_with_whole_ones_between_them() {
    let mut joiner = Joiner::new(SMALL);
    let read = joined(
        &mut joiner,
        &[
            piece(1, 6, b"ab"),
            piece(2, 3, b"x"),
            framing::frame(b"whole"),
            piece(2, 3, b"yz"),
            piece(1, 6, b"cd"),
            piece(1, 6, b"ef"),
            piece(1, 1, b"again"[..1].as_ref()),
        ],
    );
    let message = |body: &[u8]| Joined::Message(body.to_vec());
    assert_eq!(
        read.unwrap(),
        [
            Joined::Part,
            Joined::Part,
            message(b"whole"),
            message(b"xyz"),
            Joined::Part,
            message(b"abcdef"),
            message(b"a"),
        ]
    );
    assert_eq!(joiner.load(), (0, 0));
}

#[test]
fn a_message_taken_back_leaves_nothing_behind() {
    let mut joiner = Joiner::new(SMALL);
    let read = joined(
        &mut joiner,
        &[piece(1, 90, b"ab"), piece(1, 0, b""), piece(2, 90, b"c")],
    );
    assert_eq!(read.unwrap(), [Joined::Part, Joined::Part, Joined::Part]);
    assert_eq!(joiner.load(), (1, 1), "only the one that still comes");
}

#[test]
fn what_does_not_fit_is_refused_before_anything_of_it_is_read() {
    assert!(refused(&[piece(1, 101, b"a")]), "more than the total");
    assert!(refused(&[piece(1, 60, b"a"), piece(2, 41, b"a")]), "more together");
    assert!(
        refused(&[piece(1, 9, b"a"), piece(2, 9, b"a"), piece(3, 9, b"a")]),
        "more at once"
    );
    assert!(refused(&[piece(1, 2, b"abc")]), "longer than it said");
    assert!(refused(&[piece(1, 4, b"ab"), piece(1, 4, b"abc")]), "longer at its end");
    assert!(refused(&[piece(1, 4, b"ab"), piece(1, 5, b"ab")]), "another length");
    assert!(refused(&[piece(1, 4, b"")]), "nothing, which could go on for ever");
    assert!(refused(&[piece(1, 0, b"")]), "taken back before it began");
    for broken in ["", "1", "x 4", "1 x", "1 -4", "1 99999999999999999999999"] {
        assert!(refused(&[framing::part(broken, b"a")]), "{broken:?}");
    }
    let header = b"Content-Length: 200000000\r\nMessage-Part: 1 200000000\r\n\r\n";
    let error = Joiner::new(SMALL).read(&mut header.as_slice()).expect_err("too large");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData, "not a wait for its bytes");
}

#[test]
fn a_stream_that_ends_inside_a_message_ends_without_it() {
    let mut joiner = Joiner::new(SMALL);
    let bytes = piece(1, 6, b"abc");
    let mut reader = bytes.as_slice();
    assert_eq!(joiner.read(&mut reader).unwrap(), Joined::Part);
    assert_eq!(joiner.read(&mut reader).unwrap(), Joined::End);
}
