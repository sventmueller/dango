//! How a thread's record stays within its size (E406).

use super::{ThreadView, to_json};

/// Drops the oldest lines until the thread's JSON fits `bytes`, marking the view [`ThreadView::trimmed`], and gives
/// that JSON; a newest line too large on its own keeps its end, so the thread never arrives empty.
pub fn fit(view: &mut ThreadView, bytes: usize) -> String {
    let json = to_json(view);
    if json.len() <= bytes {
        return json;
    }
    // The mark is part of the JSON, so it is set before measuring how many lines have to go.
    view.trimmed = true;
    let mut size = to_json(view).len();
    let mut drop = 0;
    while size > bytes && drop + 1 < view.lines.len() {
        size -= to_json(&view.lines[drop]).len() + 1;
        drop += 1;
    }
    view.lines.drain(..drop);
    let mut json = to_json(view);
    while json.len() > bytes
        && let Some(last) = view.lines.last_mut()
        && !last.text.is_empty()
    {
        let rest = last.text.strip_prefix(TRIM_MARK).unwrap_or(&last.text).to_owned();
        let mut start = (json.len() - bytes + TRIM_MARK.len()).min(rest.len());
        while !rest.is_char_boundary(start) {
            start += 1;
        }
        last.text = format!("{TRIM_MARK}{}", &rest[start..]);
        json = to_json(view);
        if rest.len() == start {
            break;
        }
    }
    json
}

/// What starts a line [`fit`] cut at its front.
const TRIM_MARK: &str = "… ";
