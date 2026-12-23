//! The app's translation test, which the release runs from here: it builds in seconds instead of with the whole app.

use splat_i18n as _;

#[path = "../../tests/translations.rs"]
mod translations;
