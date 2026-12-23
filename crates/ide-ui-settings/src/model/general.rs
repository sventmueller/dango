//! The General tab's values: text sizes and the hidden panels.

use splat_i18n::tf;

/// A text size as the tab shows it beside its stepper.
pub fn font_size_text(size: f64) -> String {
    tf("{} pt", &[&format!("{size:.0}")])
}

/// The hidden panels `hidden` with the panel `id` shown when `on`, else hidden.
pub fn with_panel(mut hidden: Vec<String>, id: &str, on: bool) -> Vec<String> {
    hidden.retain(|hidden| hidden != id);
    if !on {
        hidden.push(id.to_string());
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_shows_in_whole_points() {
        assert_eq!(font_size_text(13.0), "13 pt");
        assert_eq!(font_size_text(12.6), "13 pt");
    }

    #[test]
    fn a_panel_is_hidden_once_and_shown_again() {
        let hidden = vec!["git".to_string(), "workspaces".to_string()];
        let hidden = with_panel(hidden, "workspaces", false);
        assert_eq!(hidden, ["git", "workspaces"]);
        assert_eq!(with_panel(hidden, "workspaces", true), ["git"]);
        assert_eq!(with_panel(Vec::new(), "workspaces", true), Vec::<String>::new());
    }

    #[test]
    fn a_size_rounds_to_the_nearest_point() {
        assert_eq!(font_size_text(9.4), "9 pt");
        assert_eq!(font_size_text(24.0), "24 pt");
    }

    #[test]
    fn hiding_a_panel_twice_lists_it_once_and_moves_it_last() {
        let hidden = with_panel(vec!["git".to_string(), "files".to_string()], "git", false);
        assert_eq!(hidden, ["files", "git"]);
        let doubled = vec!["git".to_string(), "git".to_string()];
        assert_eq!(with_panel(doubled.clone(), "git", false), ["git"]);
        assert!(with_panel(doubled, "git", true).is_empty());
    }

    #[test]
    fn showing_a_panel_leaves_the_others_hidden() {
        let hidden = vec!["git".to_string(), "files".to_string()];
        assert_eq!(with_panel(hidden, "terminal", true), ["git", "files"]);
    }
}
