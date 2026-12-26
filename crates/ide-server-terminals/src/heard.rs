//! What comes in from a plain view of a terminal: its emulator writes there what the program asked it and that the
//! window got the focus as well as what somebody types, and only the latter counts as using the view (E497).

/// What a view sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Heard {
    /// Keys, a paste, a click.
    Typed,
    /// Only answers to the program's questions.
    Answered,
    /// Only that the focus changed or the pointer moved, with no answer among it.
    Noticed,
}

/// What `bytes` are; what does not read as a whole counts as typed.
pub(super) fn heard(mut bytes: &[u8]) -> Heard {
    let mut all = Heard::Noticed;
    if bytes.is_empty() {
        return all;
    }
    while !bytes.is_empty() {
        let Some((part, rest)) = next(bytes) else {
            return Heard::Typed;
        };
        if part == Heard::Answered {
            all = part;
        }
        bytes = rest;
    }
    all
}

/// The first sequence of `bytes` and what follows it; `None` for one that somebody typed.
fn next(bytes: &[u8]) -> Option<(Heard, &[u8])> {
    let rest = bytes.strip_prefix(b"\x1b")?;
    match rest.split_first()? {
        (b'[', rest) => control(rest),
        (b']' | b'P' | b'_', rest) => Some((Heard::Answered, after_string(rest)?)),
        _ => None,
    }
}

/// What follows the end of a control string, BEL or `ESC \`.
fn after_string(bytes: &[u8]) -> Option<&[u8]> {
    let end = bytes.iter().position(|byte| matches!(byte, 0x07 | 0x1b))?;
    let rest = bytes.get(end..)?;
    rest.strip_prefix(b"\x07").or_else(|| rest.strip_prefix(b"\x1b\\"))
}

fn control(bytes: &[u8]) -> Option<(Heard, &[u8])> {
    let end = bytes.iter().position(|byte| (0x40..=0x7e).contains(byte))?;
    let (params, rest) = bytes.split_at(end);
    let (last, rest) = rest.split_first()?;
    let kind = match (params, last) {
        (b"", b'I' | b'O') => Heard::Noticed,
        // The cursor's place; F3 with a modifier looks the same and counts as an answer too.
        ([_, ..], b'R') | (_, b'c' | b'n' | b'y' | b't') | ([b'?', ..], b'u') => Heard::Answered,
        ([b'<', button @ ..], b'M' | b'm') if is_bare_motion(button) => Heard::Noticed,
        _ => return None,
    };
    Some((kind, rest))
}

/// Whether the SGR mouse report `params` tells of a pointer that moved with no button held.
fn is_bare_motion(params: &[u8]) -> bool {
    let button = params.split(|byte| *byte == b';').next().unwrap_or_default();
    let button = std::str::from_utf8(button)
        .ok()
        .and_then(|text| text.parse::<u32>().ok());
    // Bit 32 says motion, the lowest two bits together no button, and 64 the wheel.
    button.is_some_and(|button| button & 32 != 0 && button & 3 == 3 && button & 64 == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_pastes_and_clicks_are_typed() {
        for typed in [
            &b"a"[..],
            b"\r",
            b"\x1b",
            b"\x1b[A",
            b"\x1bOA",
            b"\x1b[13;2u",
            b"\x1b[200~text\x1b[201~",
            b"\x1b[<0;10;5M",
            b"\x1b[<64;10;5M",
            b"\x1b[<32;10;5M",
            b"\x1b[12;40Rls",
        ] {
            assert_eq!(heard(typed), Heard::Typed, "{:?}", String::from_utf8_lossy(typed));
        }
    }

    #[test]
    fn what_the_emulator_answers_is_not_typed() {
        for answer in [
            &b"\x1b[12;40R"[..],
            b"\x1b[?62;22c",
            b"\x1b[>0;276;0c",
            b"\x1b[0n",
            b"\x1b[?2026;2$y",
            b"\x1b[?1u",
            b"\x1b[8;40;120t",
            b"\x1b]11;rgb:1e1e/1e1e/1e1e\x07",
            b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\\x1b[?62;22c",
            b"\x1bP1+r524742\x1b\\",
            b"\x1b_Gi=31;OK\x1b\\",
            b"\x1b[I\x1b[1;1R",
        ] {
            assert_eq!(heard(answer), Heard::Answered, "{:?}", String::from_utf8_lossy(answer));
        }
    }

    #[test]
    fn the_focus_and_a_passing_pointer_are_noticed_only() {
        for noticed in [
            &b"\x1b[I"[..],
            b"\x1b[O",
            b"\x1b[<35;10;5M",
            b"\x1b[<35;10;5M\x1b[<39;11;5M",
        ] {
            assert_eq!(heard(noticed), Heard::Noticed, "{:?}", String::from_utf8_lossy(noticed));
        }
    }
}
