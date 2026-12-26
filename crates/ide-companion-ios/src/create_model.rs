//! A workspace being made on a server, step by step: its folder, its name and whether the folder is trusted, without
//! UIKit.

use ide_companion::Action;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Making {
    /// The id that names the server itself.
    target: String,
    pub(crate) folder: String,
    /// The folder is new, so the server makes it.
    make_folder: bool,
    pub(crate) name: String,
}

impl Making {
    /// A workspace in the existing folder `folder` of server `target`, named after it.
    pub(crate) fn at(target: &str, folder: &str) -> Making {
        Making {
            target: target.to_owned(),
            folder: folder.to_owned(),
            make_folder: false,
            name: last_part(folder).to_owned(),
        }
    }

    /// A workspace in a new folder inside `folder`, named as the user `typed`; none when that is no folder's name.
    pub(crate) fn inside(target: &str, folder: &str, typed: &str) -> Option<Making> {
        let name = typed.trim();
        let fits = !name.is_empty() && !name.contains('/') && !name.starts_with('.');
        fits.then(|| Making {
            make_folder: true,
            ..Making::at(target, &join(folder, name))
        })
    }

    /// The workspace under the name the user `typed`, its folder's when that is empty.
    pub(crate) fn named(mut self, typed: &str) -> Making {
        let typed = typed.trim();
        if !typed.is_empty() {
            typed.clone_into(&mut self.name);
        }
        self
    }

    pub(crate) fn action(&self, trust: bool) -> Action {
        Action::CreateWorkspace {
            server: self.target.clone(),
            folder: self.folder.clone(),
            name: Some(self.name.clone()),
            make_folder: self.make_folder,
            trust,
        }
    }
}

/// Folder `name` inside `folder`.
pub(crate) fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

fn last_part(folder: &str) -> &str {
    folder.trim_end_matches('/').rsplit('/').next().unwrap_or(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_is_named_after_its_folder_until_the_user_says_otherwise() {
        let making = Making::at("s", "/home/me/shop/");
        assert_eq!(making.name, "shop");
        assert_eq!(making.clone().named("  ").name, "shop");
        assert_eq!(making.named(" Laden ").name, "Laden");
        assert_eq!(Making::at("s", "/").name, "");
    }

    #[test]
    fn a_new_folder_stays_visible_and_inside_the_one_shown() {
        for typed in ["", "  ", "a/b", "../a", ".ssh"] {
            assert_eq!(Making::inside("s", "/home/me", typed), None, "{typed}");
        }
        for folder in ["/home/me", "/home/me/"] {
            let making = Making::inside("s", folder, " shop ").expect("it is a folder's name");
            assert_eq!(
                (making.folder.as_str(), making.name.as_str()),
                ("/home/me/shop", "shop")
            );
        }
        assert_eq!(join("/", "srv"), "/srv");
    }

    #[test]
    fn only_a_new_folder_is_made_and_only_a_trusted_one_trusted() {
        let old = Making::at("s", "/srv/shop").action(false);
        let new = Making::inside("s", "/srv", "shop").map(|making| making.action(true));
        let expected = |make_folder: bool, trust: bool| Action::CreateWorkspace {
            server: "s".into(),
            folder: "/srv/shop".into(),
            name: Some("shop".into()),
            make_folder,
            trust,
        };
        assert_eq!(old, expected(false, false));
        assert_eq!(new, Some(expected(true, true)));
    }
}
