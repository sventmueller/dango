//! The licence of a package, from the file beside its manifest (E537, R205).

use std::io::Read;
use std::path::{Path, PathBuf};

use ide_core::small_file::{self, Links};

use crate::error::Error;

/// How much of a licence file is read.
const LONGEST: u64 = 256 * 1024;

/// Phrases that tell the common licences apart, the more special ones first.
const PHRASES: [(&str, &str); 9] = [
    ("gnu affero general public license", "AGPL"),
    ("gnu lesser general public license", "LGPL"),
    ("gnu general public license", "GPL"),
    ("mozilla public license", "MPL"),
    ("apache license", "Apache"),
    ("permission is hereby granted, free of charge", "MIT"),
    ("permission to use, copy, modify, and/or distribute", "ISC"),
    ("redistribution and use in source and binary forms", "BSD"),
    ("this is free and unencumbered software", "Unlicense"),
];

/// What is known of a package's licence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum License {
    /// A common licence, by its short name.
    Named(&'static str),
    /// A licence file of other words, relative to the package's folder.
    File(PathBuf),
    /// The package says nothing, as archives of the gallery seldom do.
    Unknown,
}

impl License {
    pub(crate) fn of(root: &Path) -> Result<License, Error> {
        let mut names: Vec<PathBuf> = Vec::new();
        for entry in std::fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if entry.file_type()?.is_file() && (name.starts_with("license") || name.starts_with("licence")) {
                names.push(entry.file_name().into());
            }
        }
        names.sort();
        let Some(first) = names.into_iter().next() else {
            return Ok(License::Unknown);
        };
        let (file, _) = small_file::open(&root.join(&first), Links::Refuse)?;
        let mut bytes = Vec::new();
        file.take(LONGEST).read_to_end(&mut bytes)?;
        let words: Vec<String> = String::from_utf8_lossy(&bytes)
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let text = words.join(" ");
        let known = PHRASES.iter().find(|(phrase, _)| text.contains(phrase));
        Ok(known.map_or(License::File(first), |(_, name)| License::Named(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::scratch;

    #[test]
    fn a_licence_goes_by_its_words() {
        let dir = scratch("extensions-license");
        assert_eq!(License::of(&dir).unwrap(), License::Unknown);
        std::fs::write(dir.join("LICENCE-extra.txt"), "All mine.").unwrap();
        assert_eq!(License::of(&dir).unwrap(), License::File("LICENCE-extra.txt".into()));
        let mit = "Copyright\n\nPermission is hereby\ngranted, free of charge, to";
        std::fs::write(dir.join("LICENCE"), mit).unwrap();
        assert_eq!(License::of(&dir).unwrap(), License::Named("MIT"));
    }
}
