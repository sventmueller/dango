use super::*;

fn typed_ok(form: &DefaultsForm, tag: isize, text: &str) -> DefaultsForm {
    typed(form, tag, text)
        .expect("a value of the field")
        .expect("a field of the tab")
}

#[test]
fn a_whole_number_sets_the_limit_of_its_field() {
    let form = DefaultsForm::default();
    let changed = typed_ok(&form, 0, " 3 ");
    assert_eq!(changed.limit(LIMITS[0]), 3);
    let last = isize::try_from(LIMITS.len() - 1).unwrap();
    assert_eq!(typed_ok(&form, last, "42").limit(LIMITS[LIMITS.len() - 1]), 42);
}

#[test]
fn a_limit_below_one_or_no_number_is_a_problem() {
    let form = DefaultsForm::default();
    let problem = Err("Eine Grenze ist eine ganze Zahl ab 1.");
    assert_eq!(typed(&form, 0, "0"), problem);
    assert_eq!(typed(&form, 0, "drei"), problem);
    assert_eq!(typed(&form, 0, ""), problem);
}

#[test]
fn a_tag_beyond_the_fields_changes_nothing() {
    let form = DefaultsForm::default();
    assert_eq!(typed(&form, -1, "3"), Ok(None));
    let past_limits = isize::try_from(LIMITS.len()).unwrap();
    assert_eq!(Field::of_tag(past_limits), Some(Field::Limit(LIMITS.len())));
    assert_eq!(typed(&form, past_limits, "3"), Ok(None));
    let past_providers = PROVIDER_BUDGET + isize::try_from(PROVIDERS.len()).unwrap();
    assert_eq!(typed(&form, past_providers, "3"), Ok(None));
}

#[test]
fn the_order_budget_keeps_the_days() {
    let form = typed_ok(&DefaultsForm::default(), ORDER_BUDGET + 1, "12");
    assert_eq!(form.budgets(), (None, Some(12.0)));
    let form = typed_ok(&form, ORDER_BUDGET, "4,50");
    assert_eq!(form.budgets(), (Some(4.5), Some(12.0)));
}

#[test]
fn the_day_budget_keeps_the_orders() {
    let form = typed_ok(&DefaultsForm::default(), ORDER_BUDGET, "4.5");
    let form = typed_ok(&form, ORDER_BUDGET + 1, "20");
    assert_eq!(form.budgets(), (Some(4.5), Some(20.0)));
}

#[test]
fn an_empty_budget_has_no_limit() {
    let form = typed_ok(&DefaultsForm::default(), ORDER_BUDGET, "4");
    let form = typed_ok(&form, ORDER_BUDGET, "  ");
    assert_eq!(form.budgets(), (None, None));
}

#[test]
fn a_budget_that_is_no_amount_is_a_problem() {
    let problem = Err("Ein Budget ist ein Betrag in Dollar, etwa 4,50.");
    let form = DefaultsForm::default();
    assert_eq!(typed(&form, ORDER_BUDGET, "viel"), problem);
    assert_eq!(typed(&form, ORDER_BUDGET + 1, "-3"), problem);
    assert_eq!(typed(&form, PROVIDER_BUDGET, "0"), problem);
}

#[test]
fn a_providers_budget_goes_to_its_billing_service() {
    let form = DefaultsForm::default();
    let changed = typed_ok(&form, PROVIDER_BUDGET + 1, "7,25");
    assert_eq!(changed.provider_budget(&api_service(&PROVIDERS[1])), Some(7.25));
    assert_eq!(changed.provider_budget(&api_service(&PROVIDERS[0])), None);
    assert_eq!(changed.budgets(), form.budgets());
}

#[test]
fn an_entry_is_changed_by_its_place_only_while_the_list_is_the_one_shown() {
    let role = Role::Builder;
    let mut shown = DefaultsForm::default();
    shown.edit_list(role, Vec::clear);
    shown.add(role, AGENTS[0].clone());
    let mut elsewhere = shown.clone();
    elsewhere.set_limit(LIMITS[0], 7);
    let remove = |form: &mut DefaultsForm| form.edit_list(role, |list| ranks::remove(list, 0));
    let changed = edited(&shown, elsewhere.clone(), role, remove).expect("the list is the same");
    assert_eq!(changed.limit(LIMITS[0]), 7, "what was changed elsewhere stays");
    assert!(changed.list(role).is_empty());

    elsewhere.add(role, AGENTS[1].clone());
    elsewhere.shift(role, 1, true);
    assert_eq!(
        edited(&shown, elsewhere, role, remove),
        None,
        "another entry has the place"
    );
}
