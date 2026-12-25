//! The row above the input field's text (E7): the folder the shell reported and the branch of the
//! repository it is in, read from the files in `.git` (E16).

use std::path::Path;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSFont, NSImageView, NSLayoutAttribute, NSLineBreakMode, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use splat_i18n::t;

use ide_ui_common::paint;
use ide_ui_common::ui_size;
use ide_ui_common::util::{label, ns, symbol_at};

/// The row's height at the default interface size.
pub(crate) const HEIGHT: f64 = 18.0;

/// What the chips say for the folder `cwd`, with `home` as `~`, and the branch, if any.
pub(crate) fn texts(cwd: &Path, home: &Path, branch: Option<String>) -> (String, Option<String>) {
    let folder = crate::held::blocks::model::folder_text(cwd, home);
    (folder, branch.filter(|branch| !branch.is_empty()))
}

/// A symbol and a short grey text.
struct Chip {
    root: Retained<NSStackView>,
    text: Retained<NSTextField>,
}

impl Chip {
    fn new(mtm: MainThreadMarker, symbol: &str, description: &str) -> Chip {
        let root = NSStackView::new(mtm);
        root.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        root.setAlignment(NSLayoutAttribute::CenterY);
        ui_size::follow_spacing(&root, ide_ui_common::style::space::XS);
        let size = NSFont::smallSystemFontSize();
        if let Some(image) = symbol_at(symbol, description, size - 1.0) {
            let icon = NSImageView::imageViewWithImage(&image, mtm);
            ui_size::follow_image_symbol(&icon, size - 1.0);
            icon.setContentTintColor(Some(&paint::text_muted()));
            root.addArrangedSubview(&icon);
        }
        let text = label(mtm, "");
        ui_size::set_system_font(&text, size);
        text.setTextColor(Some(&paint::text_muted()));
        text.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
        text.setContentCompressionResistancePriority_forOrientation(
            250.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        root.addArrangedSubview(&text);
        root.setTranslatesAutoresizingMaskIntoConstraints(false);
        let height = root.heightAnchor().constraintEqualToConstant(HEIGHT);
        ui_size::follow_length(&height, HEIGHT);
        height.setActive(true);
        Chip { root, text }
    }

    fn show(&self, text: Option<&str>) {
        self.root.setHidden(text.is_none());
        self.text.setStringValue(&ns(text.unwrap_or_default()));
    }
}

pub(crate) struct Chips {
    row: Retained<NSStackView>,
    folder: Chip,
    branch: Chip,
}

impl Chips {
    pub(crate) fn new(mtm: MainThreadMarker) -> Chips {
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setAlignment(NSLayoutAttribute::CenterY);
        ui_size::follow_spacing(&row, ide_ui_common::style::space::XL);
        row.setDetachesHiddenViews(true);
        let folder = Chip::new(mtm, "folder", t("Ordner"));
        let branch = Chip::new(mtm, "arrow.triangle.branch", t("Git-Branch"));
        row.addArrangedSubview(&folder.root);
        row.addArrangedSubview(&branch.root);
        let spacer = NSView::new(mtm);
        spacer.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        row.addArrangedSubview(&spacer);
        Chips { row, folder, branch }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.row
    }

    /// Shows the folder and the branch, the branch chip only where there is one.
    pub(crate) fn show(&self, folder: &str, branch: Option<&str>) {
        self.folder.show(Some(folder));
        self.branch.show(branch);
    }

    /// What the chips say now, folder first.
    pub(crate) fn texts(&self) -> Vec<String> {
        [&self.folder, &self.branch]
            .into_iter()
            .filter(|chip| !chip.root.isHidden())
            .map(|chip| chip.text.stringValue().to_string())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::texts;

    #[test]
    fn the_folder_starts_at_home_and_the_branch_chip_needs_a_branch() {
        let home = Path::new("/Users/me");
        assert_eq!(texts(home, home, None), ("~".to_string(), None));
        assert_eq!(
            texts(Path::new("/Users/me/Repos/tapa"), home, Some("main".into())),
            ("~/Repos/tapa".to_string(), Some("main".to_string()))
        );
        assert_eq!(
            texts(Path::new("/tmp"), home, Some(String::new())),
            ("/tmp".to_string(), None)
        );
    }
}
