//! The folders whose stored rules the Agents tab lists.

use std::path::PathBuf;

/// `folders` with each folder once, where it first appears.
pub fn once_each(folders: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut distinct: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if !distinct.contains(&folder) {
            distinct.push(folder);
        }
    }
    distinct
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_folder_is_listed_once_where_it_first_appears() {
        let folders = ["/b", "/a", "/b", "/c", "/a"].map(PathBuf::from);
        assert_eq!(once_each(folders), ["/b", "/a", "/c"].map(PathBuf::from));
    }

    #[test]
    fn a_trailing_slash_names_the_same_folder_but_case_does_not() {
        let folders = ["/a", "/a/", "/A"].map(PathBuf::from);
        assert_eq!(once_each(folders), ["/a", "/A"].map(PathBuf::from));
        assert!(once_each(Vec::new()).is_empty());
    }
}
