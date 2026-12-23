//! What the Problems panel of a window shows (E369), by the handle of its workspace; which problems those are is
//! `problems`'.

mod rows;
mod view;

pub(crate) use view::ProblemsPanel;
#[cfg(feature = "selftest")]
pub(crate) use view::selftest_probe;
