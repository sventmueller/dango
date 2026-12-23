//! The page of splat's hidden renderer of formulas and diagrams in the bundle.

use std::path::Path;

use crate::{files, packing};

/// What of splat's resources the hidden renderer of formulas and diagrams needs: its page, and the libraries beside it
/// without those of splat's formula field.
const RENDER_PAGE: &str = "render.html";
pub(crate) const FORMULA_FIELD: [&str; 4] = [
    "mathlive.min.js",
    "mathlive-fonts",
    "mathfield-page.js",
    "LICENSE-mathlive",
];

/// Copies the renderer's page and libraries from splat's `resources` into the bundle's `resources`, the large ones
/// packed as `splat_render::scheme` unpacks them.
pub(crate) fn copy_render_page(splat: &Path, resources: &Path) -> Result<(), String> {
    files::copy(splat.join(RENDER_PAGE), resources.join(RENDER_PAGE))?;
    let (from, to) = (splat.join("js"), resources.join("js"));
    files::create_dir_all(&to)?;
    for entry in files::read_dir(&from)? {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || FORMULA_FIELD.contains(&name.as_str()) {
            continue;
        }
        if entry.path().is_dir() {
            files::copy_dir(&entry.path(), &to.join(&name))?;
        } else {
            files::copy(entry.path(), to.join(&name))?;
        }
    }
    packing::pack_scripts(&to)
}
