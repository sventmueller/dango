use super::*;

#[test]
fn without_a_server_the_list_is_read_only_and_reading_it_asks_nothing() {
    let cx = AppContext::default();
    assert!(!cx.server_workspaces().is_live());
    read(&cx);
    assert!(cx.server_workspaces().entries().is_empty());
    assert!(!heard(&cx, None), "a lost connection is the link's");
}
