//! What the settings need from the app they are part of.

use ide_extensions::ExtensionId;
use ide_ui_common::appearance::Wish;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

/// A theme that is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    pub dark: bool,
}

/// The app the settings belong to.
pub trait Host {
    /// What the user chose, as it is stored.
    fn wish(&self) -> Wish;
    /// Stores `wish`, which every window then follows; false if it could not be written.
    fn store(&self, wish: &Wish) -> bool;
    /// Dresses the windows as `wish` says without storing it, as while the slider is dragged.
    fn show(&self, wish: &Wish);
    /// Opens the settings at the page of the look.
    fn open_look(&self);
    /// Opens the settings at the page of extensions.
    fn open_extensions(&self);
    /// What the user decided the code of `extension` may do; nothing in an app that runs no such code. The app says
    /// with [`changed`](crate::changed) when that, or what `trouble` says, is another.
    fn rights(&self, extension: &ExtensionId) -> Vec<Decided> {
        let _ = extension;
        Vec::new()
    }
    /// Takes the decision back that `rights` puts as `right`.
    fn revoke(&self, extension: &ExtensionId, right: &str) {
        let _ = (extension, right);
    }
    /// Why the code or a grammar of `extension` cannot be used, if so.
    fn trouble(&self, extension: &ExtensionId) -> Option<String> {
        let _ = extension;
        None
    }
    /// `extension` is switched off next, or removed if `for_good`: what the app runs of it ends.
    fn ending(&self, extension: &ExtensionId, for_good: bool) {
        let _ = (extension, for_good);
    }
}

/// A decision of the user on what an extension may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decided {
    /// The right with the decision, in words.
    pub text: String,
    pub allowed: bool,
}

ide_ui_common::host_slot! {
    /// Makes `host` the app the settings belong to; once, before they open.
    pub fn install(Host);
    pub(crate) fn host() expects "the app installs its host before its settings open";
}

/// A row of a section, for the app to lay out as it does its own.
#[derive(Debug)]
pub struct Row {
    /// Empty for a view that belongs under the row before it.
    pub title: &'static str,
    pub detail: Option<&'static str>,
    pub control: Retained<NSView>,
    /// The part of `control` the title lines up with.
    pub baseline: Retained<NSView>,
}

/// Rows under a common title.
#[derive(Debug)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}
