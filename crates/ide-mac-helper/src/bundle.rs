//! Who a program is by its bundle, `Contents/Helpers/<name>.app` in the app, and the texts of the app around it.

use std::path::{Path, PathBuf};

use ide_core::identity::Identity;
use objc2_foundation::{NSBundle, NSLocale, NSString, NSUTF8StringEncoding};

/// The program's own identifier; empty outside a bundle.
pub fn identifier() -> String {
    let own = NSBundle::mainBundle().bundleIdentifier();
    own.map(|id| id.to_string()).unwrap_or_default()
}

pub fn path() -> PathBuf {
    PathBuf::from(NSBundle::mainBundle().bundlePath().to_string())
}

/// The program `name` with the identifier `bundle_id`.
pub fn identity(name: &str, bundle_id: String) -> Identity {
    Identity {
        name: name.into(),
        version: ide_product::VERSION.into(),
        bundle_id,
        project_dir: ide_product::PROJECT_DIR.into(),
        previous_project_dirs: Vec::new(),
        command: ide_product::COMMAND.into(),
        url_scheme: ide_product::URL_SCHEME.into(),
    }
}

/// Where the server of the build with `variant` listens, for the user with `home`.
pub fn endpoint(variant: &str, home: &Path) -> ide_wire::Endpoint {
    let server = identity(ide_product::NAME, format!("{}{variant}", ide_product::BUNDLE_ID));
    ide_wire::Endpoint::of_data(&server.data_dir(home))
}

/// The texts of the app around this program.
pub fn localized_strings() -> String {
    let own = path();
    let app = (own.ancestors().nth(3)).filter(|app| app.extension().is_some_and(|ext| ext == "app"));
    app.and_then(|app| NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy())))
        .and_then(|bundle| {
            // macOS would pick the app's localization by this program's bundle, which has few of its own.
            let language = NSBundle::preferredLocalizationsFromArray_forPreferences(
                &bundle.localizations(),
                Some(&NSLocale::preferredLanguages()),
            )
            .firstObject();
            bundle.pathForResource_ofType_inDirectory_forLocalization(
                Some(&NSString::from_str("Localizable")),
                Some(&NSString::from_str("strings")),
                None,
                language.as_deref(),
            )
        })
        .and_then(|path| NSString::stringWithContentsOfFile_encoding_error(&path, NSUTF8StringEncoding).ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}
