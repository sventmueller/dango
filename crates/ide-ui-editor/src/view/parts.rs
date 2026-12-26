//! What the view and the parts below others ask of those above them, which know them already.

use std::path::Path;

use super::EditorTextView;
use crate::followers;
use crate::held::writes::Manner;

/// One thing that follows the text of an editor.
pub(crate) type Follower = followers::Follower<EditorTextView>;

/// The parts of the editor as the view has them, given to each view when it is made.
pub(crate) trait Parts {
    /// Everything that follows the text of an editor.
    fn followers(&self) -> &'static [Follower];
    /// The whole text of `view` is about to be replaced: what sat on places of the old one goes.
    fn text_replaced(&self, view: &EditorTextView);
    /// Changes of the document that Vim did not make are about to go into `view`.
    fn model_changes(&self, view: &EditorTextView);
    /// The columns beside the text of `view` and the headers over it are to be drawn again.
    fn redraw_columns(&self, view: &EditorTextView);
    /// The marks of what changed since the last commit are found anew.
    fn marks_changed(&self, view: &EditorTextView);
    /// A parse found the text objects of `view`.
    #[cfg(feature = "syntax")]
    fn objects_found(&self, view: &EditorTextView);
    /// `lines` of `view` have other colours than before.
    #[cfg(feature = "syntax")]
    fn recoloured(&self, view: &EditorTextView, lines: &[std::ops::Range<usize>]);
    /// The symbols of `view` moved while its folds stayed.
    #[cfg(feature = "syntax")]
    fn outline_moved(&self, view: &EditorTextView);
    /// The document of `view` was written by a save of this `manner`, to `new_path` where the user picked another file.
    fn saved(&self, view: &EditorTextView, new_path: Option<&Path>, manner: Manner);
    /// A write of `view` met a file changed on disk.
    fn changed_on_disk(&self, view: &EditorTextView);
    /// The write of `view` that ran is over, and another may run already.
    fn writes_ended(&self, view: &EditorTextView);
    /// Adds the editor's own controls to the `stack` of the status bar below `view`.
    #[cfg(not(feature = "lsp"))]
    fn status_items(&self, view: &EditorTextView, stack: &objc2_app_kit::NSStackView);
}
