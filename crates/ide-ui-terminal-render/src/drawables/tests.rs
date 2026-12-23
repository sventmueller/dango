use std::rc::Rc;

use super::*;

type Slot = Drawables<Rc<str>, u32>;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn drawable(name: &str) -> Rc<str> {
    Rc::from(name)
}

#[test]
fn a_picture_asks_once_and_is_drawn_when_the_answer_comes() {
    let start = Instant::now();
    let mut slot = Slot::default();
    assert_eq!(slot.next(1, start), Next::Ask(1, PATIENCE));
    assert_eq!(
        slot.next(1, start + ms(8)),
        Next::Wait(PATIENCE - ms(8)),
        "no second request"
    );
    assert!(slot.waiting() && !slot.ready());
    assert!(slot.answer(1, Some(drawable("a")), start + ms(900)));
    assert!(slot.ready());
    assert_eq!(slot.next(1, start + ms(900)), Next::Draw(drawable("a")));
    assert_eq!(slot.next(1, start + ms(908)), Next::Ask(2, PATIENCE));
}

#[test]
fn a_layer_without_a_drawable_is_asked_again_after_a_rest_or_at_once_for_another_size() {
    let start = Instant::now();
    let mut slot = Slot::default();
    slot.next(1, start);
    assert!(slot.answer(1, None, start));
    assert!(slot.waiting(), "the picture still wants to be drawn");
    assert_eq!(slot.next(1, start + ms(40)), Next::Wait(REST - ms(40)));
    assert_eq!(slot.next(1, start + REST), Next::Ask(2, PATIENCE));
    assert!(slot.answer(2, None, start + REST));
    assert_eq!(slot.next(2, start + REST), Next::Ask(3, PATIENCE));
}

#[test]
fn a_lost_answer_is_asked_for_again_ever_more_patiently_until_one_comes() {
    let mut now = Instant::now();
    let mut slot = Slot::default();
    let mut patience = PATIENCE;
    for number in 1..=20 {
        assert_eq!(slot.next(1, now), Next::Ask(number, patience));
        assert_eq!(slot.next(1, now + patience - ms(1)), Next::Wait(ms(1)));
        now += patience;
        patience = (patience * 2).min(MOST_PATIENCE);
    }
    assert_eq!(slot.next(1, now), Next::Ask(21, MOST_PATIENCE));
    assert!(slot.answer(21, Some(drawable("a")), now));
    assert_eq!(slot.next(1, now), Next::Draw(drawable("a")));
    assert_eq!(slot.next(1, now), Next::Ask(22, PATIENCE), "the layer answers again");
}

#[test]
fn an_answer_that_comes_too_late_goes_back_and_does_not_end_the_wait() {
    let start = Instant::now();
    let mut slot = Slot::default();
    slot.next(1, start);
    assert_eq!(slot.next(1, start + PATIENCE), Next::Ask(2, PATIENCE * 2));
    let late = drawable("late");
    assert!(!slot.answer(1, Some(late.clone()), start + PATIENCE));
    assert_eq!(Rc::strong_count(&late), 1, "given back");
    assert!(slot.waiting());
    assert!(slot.answer(2, Some(drawable("b")), start + PATIENCE));
    assert!(!slot.answer(2, Some(late.clone()), start + PATIENCE), "answered twice");
    assert_eq!(slot.next(1, start + PATIENCE), Next::Draw(drawable("b")));
    assert!(!slot.answer(2, Some(late.clone()), start + PATIENCE), "nothing asked");
    assert_eq!(Rc::strong_count(&late), 1);
}

#[test]
fn a_drawable_of_a_size_since_changed_is_given_back_for_one_that_fits() {
    let start = Instant::now();
    let mut slot = Slot::default();
    slot.next(1, start);
    let old = drawable("old");
    assert!(slot.answer(1, Some(old.clone()), start));
    assert_eq!(slot.next(2, start), Next::Ask(2, PATIENCE));
    assert_eq!(Rc::strong_count(&old), 1);
}

#[test]
fn a_surface_out_of_sight_keeps_no_drawable_and_draws_with_the_answer_still_out_once_it_shows() {
    let start = Instant::now();
    let mut slot = Slot::default();
    slot.next(1, start);
    slot.let_go();
    assert_eq!(
        slot.next(1, start + ms(5)),
        Next::Wait(PATIENCE - ms(5)),
        "asked only once"
    );
    let kept = drawable("a");
    assert!(slot.answer(1, Some(kept.clone()), start + ms(6)));
    slot.let_go();
    assert_eq!(Rc::strong_count(&kept), 1);
    assert!(!slot.waiting() && !slot.ready());
    assert_eq!(slot.next(1, start + ms(9)), Next::Ask(2, PATIENCE));
}
