//! "Link zur Zeile kopieren" (E364): the selected lines, or the cursor's, mapped onto the file of the last commit
//! through the change marks, as a link into the remote's web pages; lines new or changed since give no link.

use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use crate::util::ns;
use crate::view::EditorTextView;

/// The entry of the context menu, where the file has a last commit to link into.
pub(crate) fn context_items(view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    if view.document().path().is_none() || crate::changes::head_commit(view).is_none() {
        return Vec::new();
    }
    // SAFETY: A new item with a title, an action the editor answers and no key equivalent.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(view.mtm()),
            &ns(t("Link zur Zeile kopieren")),
            Some(sel!(ideCopyLineLink:)),
            &ns(""),
        )
    };
    vec![item]
}

/// Copies the link to the selected lines, or says why there is none.
pub(crate) fn copy(view: &EditorTextView) {
    let path = view.document().path().map(std::path::Path::to_path_buf);
    let head = crate::changes::head_commit(view).and_then(|hash| ide_git::CommitId::parse(&hash));
    let mapping = crate::changes::head_lines(view);
    let (Some(path), Some(workspace), Some(head), Some(mapping)) = (path, view.workspace(), head, mapping) else {
        objc2_app_kit::NSBeep();
        return;
    };
    let (first, last) = selected_lines(view);
    ide_ui_git::copy_line_link(workspace, &path, head, in_head(&mapping, first, last));
}

/// The first and last line of the selection, counted from 0; a selection that ends at a line's start leaves that line
/// out.
fn selected_lines(view: &EditorTextView) -> (usize, usize) {
    let document = view.document();
    let text = document.text();
    let range = view.selectedRange();
    let line = |utf16: usize| {
        text.utf16_to_byte(utf16.min(text.len_utf16()))
            .map_or(0, |byte| text.line_of(byte))
    };
    let first = line(range.location);
    let end = range.location.saturating_add(range.length);
    let mut last = line(end);
    if range.length > 0 && last > first && view.line_start(last) == Some(end) {
        last -= 1;
    }
    (first, last)
}

/// Where lines `first` to `last` of the text, counted from 0, stand in the committed file whose line each line of the
/// text has in `mapping`: a link's range only where every line is committed and none were removed between them.
fn in_head(mapping: &[Option<usize>], first: usize, last: usize) -> ide_ui_git::Lines {
    let committed: Option<Vec<usize>> = mapping
        .get(first..=last)
        .and_then(|lines| lines.iter().copied().collect());
    let Some(committed) = committed.filter(|lines| lines.windows(2).all(|pair| pair[1] == pair[0] + 1)) else {
        return ide_ui_git::Lines::Changed;
    };
    match (committed.first(), committed.last()) {
        (Some(first), Some(last)) => ide_ui_git::Lines::At {
            first: first + 1,
            last: last + 1,
        },
        _ => ide_ui_git::Lines::Changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_ui_git::Lines;

    #[test]
    fn committed_lines_link_where_they_stand_in_the_commit() {
        let mapping = [Some(0), Some(1), None, Some(2), Some(5), Some(6)];
        assert_eq!(in_head(&mapping, 0, 1), Lines::At { first: 1, last: 2 });
        assert_eq!(in_head(&mapping, 3, 3), Lines::At { first: 3, last: 3 });
        assert_eq!(in_head(&mapping, 4, 5), Lines::At { first: 6, last: 7 });
    }

    #[test]
    fn new_or_changed_lines_and_lines_around_a_removal_give_no_link() {
        let mapping = [Some(0), Some(1), None, Some(2), Some(5), Some(6)];
        assert_eq!(in_head(&mapping, 1, 3), Lines::Changed, "a changed line among them");
        assert_eq!(
            in_head(&mapping, 3, 4),
            Lines::Changed,
            "lines were removed between them"
        );
        assert_eq!(in_head(&mapping, 5, 9), Lines::Changed, "beyond the text");
    }
}
