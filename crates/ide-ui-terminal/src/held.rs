//! What each part of a terminal view keeps, with what of it needs no view: the view holds these in its ivars, and the
//! module of a part above the view, often of the same name, says what the part does with them.

pub(crate) mod appearance;
pub(crate) mod bell;
pub(crate) mod blocks;
pub(crate) mod completer;
pub(crate) mod copy;
pub(crate) mod field;
pub(crate) mod grid;
pub(crate) mod input;
pub(crate) mod menu;
pub(crate) mod metal;
pub(crate) mod mouse;
pub(crate) mod notice;
pub(crate) mod palette;
pub(crate) mod pane;
pub(crate) mod presence;
pub(crate) mod process;
pub(crate) mod raw;
pub(crate) mod screen;
pub(crate) mod scroller;
pub(crate) mod search;
pub(crate) mod view3d;
pub(crate) mod voice;
