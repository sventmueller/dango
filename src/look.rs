//! The look of every window as the settings and macOS ask for it (E536), and the `Host` of the settings that change it.

use std::time::Duration;

use ide_core::settings::Settings;
use ide_ui_common::appearance::{self, Wish};
use ide_ui_extensions::{Decided, ExtensionId, Shop};
use objc2::MainThreadMarker;

use crate::app_host::AppHost;
use crate::window::AppContext;

/// How long git waits for the login shell's environment.
const SHELL: Duration = Duration::from_secs(10);

/// Dresses the app at launch, before any window opens, and has it follow macOS from then on.
pub(crate) fn launched(cx: &AppContext, settings: &Settings, mtm: MainThreadMarker) {
    cx.extensions().open(shop(), mtm);
    dress(cx, &ide_ui_settings::wish(settings), mtm);
    let back = cx.back();
    cx.extensions().keep(appearance::follow(mtm, move || again(&back)));
    let back = cx.back();
    cx.extensions().keep([ide_ui_extensions::on_change(mtm, move || {
        back.with(|cx| {
            let stock = cx.extensions().stock();
            ide_ui_lsp::use_installed_snippets(cx.lsp(), stock.snippets.clone());
            ide_ui_lsp::use_installed_packages(cx.lsp(), &stock.enabled);
        });
    })]);
}

/// The store and the gallery both apps share; a self-test gets a gallery of its own, so that none reaches the network.
fn shop() -> Shop {
    #[cfg(feature = "selftest")]
    if let Some(shop) = crate::selftest::shop(environment) {
        return shop;
    }
    Shop::shared(environment)
}

fn environment() -> Vec<(String, String)> {
    crate::environment::wait(SHELL).map(<[_]>::to_vec).unwrap_or_default()
}

/// Dresses the app as the settings say now.
pub(crate) fn again(back: &crate::window::Back) {
    if let Some(mtm) = MainThreadMarker::new() {
        back.with(|cx| {
            let wish = ide_ui_settings::wish(&Settings::load_user());
            cx.extensions().remember(&wish.choice);
            dress(cx, &wish, mtm);
        });
    }
}

fn dress(cx: &AppContext, wish: &Wish, mtm: MainThreadMarker) {
    cx.extensions().dress(mtm, wish);
}

impl ide_ui_extensions::Host for AppHost {
    fn wish(&self) -> Wish {
        ide_ui_settings::wish(&Settings::load_user())
    }

    fn store(&self, wish: &Wish) -> bool {
        ide_ui_settings::store_wish(wish)
    }

    fn show(&self, wish: &Wish) {
        if let Some(mtm) = MainThreadMarker::new() {
            dress(&self.context(), wish, mtm);
        }
    }

    fn open_look(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_settings::show_look(self.context().settings(), mtm);
        }
    }

    fn open_extensions(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_settings::show_extensions(self.context().settings(), mtm);
        }
    }

    fn rights(&self, extension: &ExtensionId) -> Vec<Decided> {
        let rights = ide_ui_lsp::extension_rights(self.context().lsp(), extension);
        let decided = |right: ide_ui_lsp::DecidedRight| Decided {
            text: right.text,
            allowed: right.allowed,
        };
        rights.into_iter().map(decided).collect()
    }

    fn revoke(&self, extension: &ExtensionId, right: &str) {
        ide_ui_lsp::revoke_right(self.context().lsp(), extension, right);
    }

    fn trouble(&self, extension: &ExtensionId) -> Option<String> {
        ide_ui_lsp::extension_trouble(self.context().lsp(), extension)
    }

    fn ending(&self, extension: &ExtensionId, for_good: bool) {
        ide_ui_lsp::end_extension(self.context().lsp(), extension, for_good);
    }
}
