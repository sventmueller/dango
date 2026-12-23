use super::*;

const PLAIN: Held = Held {
    shift: false,
    option: false,
    command: false,
};

fn press(clicks: isize, held: Held, takes_mouse: bool, selected: bool) -> Press {
    Press::of(clicks, held, || takes_mouse, || selected)
}

#[test]
fn a_spot_beside_the_grid_is_its_nearest_cell_and_says_how_far_beyond() {
    let at = |column, line| Spot::at((column, line), (80, 24), 16.0);
    let inside = at(3.7, 2.2);
    assert_eq!(inside.point, Point { line: 2, column: 3 });
    assert_eq!((inside.side, inside.beyond), (CellSide::Right, 0.0));
    let above = at(-1.0, -0.5);
    assert_eq!(above.point, Point { line: 0, column: 0 });
    assert_eq!((above.side, above.beyond), (CellSide::Left, -8.0));
    let below = at(95.2, 26.0);
    assert_eq!(below.point, Point { line: 23, column: 79 });
    assert_eq!((below.side, below.beyond), (CellSide::Right, 32.0));
}

#[test]
fn a_press_goes_to_the_program_that_takes_the_mouse_unless_option_is_held() {
    assert_eq!(press(1, PLAIN, true, false), Press::Report);
    assert_eq!(press(2, PLAIN, true, false), Press::Report);
    let option = Held { option: true, ..PLAIN };
    assert_eq!(press(1, option, true, false), Press::Begin(SelectionKind::Simple));
    assert_eq!(press(1, option, false, false), Press::Begin(SelectionKind::Block));
    let both = Held {
        command: true,
        ..option
    };
    assert_eq!(press(1, both, true, false), Press::Begin(SelectionKind::Block));
    assert!(!both.opens(), "it selects a rectangle rather than opening a link");
}

#[test]
fn clicks_in_a_row_select_words_and_lines_and_shift_extends_only_a_selection() {
    assert_eq!(press(1, PLAIN, false, true), Press::Begin(SelectionKind::Simple));
    assert_eq!(press(2, PLAIN, false, false), Press::Select(SelectionKind::Word));
    assert_eq!(press(4, PLAIN, false, false), Press::Select(SelectionKind::Line));
    let shift = Held { shift: true, ..PLAIN };
    assert_eq!(press(1, shift, false, true), Press::Extend);
    assert_eq!(press(1, shift, false, false), Press::Begin(SelectionKind::Simple));
    assert_eq!(press(2, shift, false, true), Press::Select(SelectionKind::Word));
}

#[test]
fn a_drag_reaches_on_only_where_the_pointer_enters_another_half_cell() {
    let spot = |column| Spot::at((column, 1.0), (80, 24), 16.0);
    let mut drag = Drag::new(spot(4.0), SelectionKind::Simple, false);
    assert!(drag.reach(spot(4.0)));
    assert!(!drag.reach(spot(4.3)));
    assert!(drag.reach(spot(4.6)));
}

#[test]
fn a_selection_beyond_the_lines_scrolls_faster_the_farther_it_is_dragged() {
    assert_eq!(scroll_on(0.0, 16.0, 24), None);
    assert_eq!(scroll_on(-4.0, 16.0, 24), Some((1, 0)));
    assert_eq!(scroll_on(40.0, 16.0, 24), Some((-3, 23)));
    assert_eq!(scroll_on(-9000.0, 16.0, 24), Some((10, 0)));
}

#[test]
fn wheel_turns_become_whole_lines_toward_zero() {
    assert_eq!(whole_lines(2.7), 2);
    assert_eq!(whole_lines(-2.7), -2);
    assert_eq!(whole_lines(0.4), 0);
    assert_eq!(whole_lines(1e9), 10_000);
}

#[test]
fn small_turns_of_the_wheel_add_up_to_a_line() {
    let wheel = Wheel::default();
    assert_eq!(wheel.turn(0.5), 0);
    assert_eq!(wheel.turn(0.75), 1);
    assert_eq!(wheel.turn(0.75), 1);
    assert_eq!(wheel.turn(-2.5), -2);
    assert_eq!(wheel.turn(0.5), 0, "the rest is even again");
}

#[test]
fn a_program_hears_of_a_movement_once_per_cell_and_of_the_button_it_was_told() {
    let told = Told::default();
    let point = Point { line: 1, column: 2 };
    assert!(told.moved(point));
    assert!(!told.moved(point));
    assert!(told.moved(Point { line: 1, column: 3 }));
    assert_eq!(told.released(), None);
    told.pressed(MouseButton::Middle);
    assert_eq!(told.held(), Some(MouseButton::Middle));
    assert_eq!(told.released(), Some(MouseButton::Middle));
    assert_eq!(told.held(), None);
}

#[test]
fn an_answer_about_a_path_counts_only_while_it_is_waited_for() {
    let lookups = Lookups::default();
    let (named, real) = (Path::new("/work/a.rs"), PathBuf::from("/real/a.rs"));
    assert_eq!(lookups.of(named), None);
    lookups.begin(named.into());
    assert_eq!(lookups.of(named), Some(Lookup::Pending));
    assert!(lookups.answer(named, Some(real.clone())));
    assert_eq!(lookups.of(named), Some(Lookup::Found(real.clone())));
    assert!(!lookups.answer(named, None), "it was answered");
    lookups.clear();
    assert!(!lookups.answer(named, Some(real)), "\u{2318} was let go");
    lookups.begin(named.into());
    lookups.give_up(named);
    assert_eq!(lookups.of(named), None);
}
