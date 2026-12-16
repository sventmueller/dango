//! The editor without code lenses: nothing above its lines to keep in place.

use ide_document::Change;

use crate::EditorTextView;

pub(crate) fn shift(_view: &EditorTextView, _change: &Change) {}
