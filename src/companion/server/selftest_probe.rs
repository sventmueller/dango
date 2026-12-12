//! Self-test hooks of the app's side of the server's iPhone bridge.

use std::rc::Rc;

use ide_companion::Adopt;

use crate::context::AppContext;

/// Takes `adopt` as the server hands over what it opened without a client.
pub(crate) fn adopt(cx: &Rc<AppContext>, adopt: &Adopt) {
    super::adopt_one(cx, adopt);
}
