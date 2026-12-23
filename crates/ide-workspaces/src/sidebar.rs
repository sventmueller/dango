//! What a window's sidebars and headings follow: the sidebar setting only where it changed, and the branch a heading
//! shows below its folder.

use std::path::Path;

/// Whether the sidebars show or hide as the setting changed from `before` to `wanted` while they `shown`: only when the
/// setting changed, so that reading the same settings again leaves the user's choice of the moment.
pub fn follows(before: bool, wanted: bool, shown: bool) -> bool {
    before != wanted && shown != wanted
}

/// The branch a heading shows below `folder`, a tab's: its own, else the workspace's `base_branch` while it is in the
/// workspace's `base`.
pub fn branch<'a>(own: Option<&'a str>, folder: &Path, base: &Path, base_branch: Option<&'a str>) -> &'a str {
    own.or_else(|| (folder == base).then_some(base_branch).flatten())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_follows_the_setting_only_when_it_changed() {
        assert!(follows(true, false, true));
        assert!(!follows(true, false, false), "hidden already");
        assert!(!follows(true, true, false), "the same setting leaves the user's choice");
    }

    #[test]
    fn a_heading_shows_the_tabs_branch_else_the_workspaces_in_its_base() {
        let base = Path::new("/src/tapa");
        assert_eq!(branch(Some("fix"), base, base, Some("main")), "fix");
        assert_eq!(branch(None, base, base, Some("main")), "main");
        assert_eq!(
            branch(None, Path::new("/tmp"), base, Some("main")),
            "",
            "elsewhere no branch"
        );
        assert_eq!(branch(None, base, base, None), "");
    }
}
