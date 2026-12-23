use ide_terminal::ratty::{Camera, CameraKind};
use ide_terminal::{Cell, CellFlags, Cursor, CursorShape, Highlight, InputModes, Point, Rgb};

use super::*;

fn cell(ch: char) -> Cell {
    Cell {
        ch,
        zero_width: vec![],
        fg: Rgb::new(0, 0, 0),
        bg: Rgb::new(255, 255, 255),
        underline_color: None,
        flags: CellFlags::default(),
        hyperlink: None,
    }
}

/// A screen of `lines` lines of four columns, the cursor at the start of `cursor_line`, on a blank line but the first.
fn screen(lines: usize, cursor_line: usize) -> Snapshot {
    let mut rows = vec![vec![cell(' '); 4].into(); lines];
    rows[0] = vec![cell('$'); 4].into();
    Snapshot {
        columns: 4,
        lines,
        rows,
        cursor: Cursor {
            point: Point {
                line: cursor_line,
                column: 0,
            },
            shape: CursorShape::Block,
            visible: true,
            blinking: false,
            wide: false,
        },
        selection: None,
        display_offset: 0,
        history: 0,
        background: Rgb::new(255, 255, 255),
        modes: InputModes::default(),
        images: Default::default(),
        glyphs: Default::default(),
        objects: Default::default(),
        camera: Default::default(),
    }
}

fn selection(from: usize, to: usize) -> Option<Highlight> {
    Some(Highlight {
        start: Point { line: from, column: 0 },
        end: Point { line: to, column: 3 },
        block: false,
    })
}

#[test]
fn changed_lines_draw_again_with_both_cursor_lines() {
    let before = screen(6, 1);
    let now = screen(6, 4);
    assert_eq!(redrawn_lines(Some(&before), &now, Some(vec![2])), Some(vec![2, 1, 4]));
}

#[test]
fn a_moved_selection_draws_the_lines_its_ends_passed_over() {
    let mut before = screen(6, 1);
    before.selection = selection(1, 2);
    let mut now = screen(6, 1);
    now.selection = selection(1, 4);
    assert_eq!(
        redrawn_lines(Some(&before), &now, Some(Vec::new())),
        Some(vec![1, 1, 1, 2, 3, 4])
    );
}

#[test]
fn the_whole_view_draws_again_without_changed_lines_a_frame_before_or_the_same_shape() {
    let before = screen(6, 1);
    assert_eq!(redrawn_lines(Some(&before), &screen(6, 1), None), None, "all asked for");
    assert_eq!(
        redrawn_lines(None, &screen(6, 1), Some(vec![0])),
        None,
        "the first frame"
    );
    assert_eq!(
        redrawn_lines(Some(&before), &screen(5, 1), Some(vec![0])),
        None,
        "fewer lines"
    );
    let mut wider = screen(6, 1);
    wider.columns = 5;
    assert_eq!(
        redrawn_lines(Some(&before), &wider, Some(vec![0])),
        None,
        "more columns"
    );
}

#[test]
fn the_end_of_the_program_shows_only_once_it_exited_and_the_screen_is_not_scrolled_back() {
    let ended = t("[Prozess beendet]");
    assert_eq!(
        ended_line(&screen(4, 2), true),
        Some((2, ended)),
        "on the empty cursor line"
    );
    assert_eq!(ended_line(&screen(4, 0), true), Some((1, ended)), "below a written one");
    assert_eq!(ended_line(&screen(4, 2), false), None, "still running");
    let mut scrolled = screen(4, 2);
    scrolled.display_offset = 3;
    assert_eq!(ended_line(&scrolled, true), None, "scrolled back");
}

#[test]
fn the_render_thread_keeps_what_lies_over_the_frame_with_the_windows_camera() {
    let at = Point { line: 1, column: 2 };
    let overlay = Overlay {
        focused: true,
        cursor_on: false,
        hide_cursor: true,
        marked: "あ",
        ghost: Some((at, "tail")),
        tint: None,
        final_line: Some((3, "[ended]")),
        flash: true,
    };
    let band = Camera {
        kind: CameraKind::Mobius,
        ..Camera::default()
    };
    let state = overlay_state_of(&overlay, Some(band));
    assert!(state.focused && !state.cursor_on && state.hide_cursor && state.flash);
    assert_eq!(state.marked, "あ");
    assert_eq!(state.ghost, Some((at, "tail".to_string())));
    assert_eq!(state.tint, None);
    assert_eq!(state.final_line, Some((3, "[ended]".to_string())));
    assert_eq!(state.view, Some(ide_terminal::snapshot::Viewpoint(band)));
    let plain = Overlay {
        ghost: None,
        final_line: None,
        ..overlay
    };
    let state = overlay_state_of(&plain, None);
    assert_eq!((state.ghost, state.final_line, state.view), (None, None, None));
}

#[test]
fn a_blinking_cursor_blinks_only_with_the_focus_and_until_the_program_ends() {
    let mut blinking = screen(4, 2);
    assert!(!blinks(Some(&blinking), true, false), "the program wants it steady");
    blinking.cursor.blinking = true;
    assert!(blinks(Some(&blinking), true, false));
    assert!(!blinks(Some(&blinking), false, false));
    assert!(!blinks(Some(&blinking), true, true));
    assert!(!blinks(None, true, false), "no frame yet");
    blinking.cursor.visible = false;
    assert!(!blinks(Some(&blinking), true, false));
}
