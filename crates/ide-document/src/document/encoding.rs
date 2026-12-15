//! The encoding the user chose for a document's file (E346): reading the file again in it, and writing it in UTF-8
//! from the next save on.

use std::io;
use std::path::Path;

use splat_file_state::FileFormat;

use super::{Document, detect, large_because};
use crate::charset::Charset;
use crate::disk::FileContent;
use crate::edit::{Change, EditError};
use crate::syntax::Syntax;

impl Document {
    /// The document of the file at `path`, read in `charset` where the user chose one for it (E346).
    pub fn open_as(path: impl AsRef<Path>, charset: Option<Charset>) -> io::Result<Document> {
        let path = path.as_ref();
        Ok(Document::from_file(
            path.to_path_buf(),
            FileContent::read_as(path, charset)?,
        ))
    }

    /// The encoding the user chose for the file, which a save writes in place of `format`'s (E346).
    pub fn charset(&self) -> Option<Charset> {
        self.charset
    }

    /// Takes `content`, the file read again in the encoding the user chose, as the document's text, as a reload does.
    /// Every other reason to keep the document read-only is weighed again; the encoding lifts none of them.
    pub fn reread_as(&mut self, content: FileContent) -> Result<Vec<Change>, EditError> {
        let large = large_because(&content.text);
        let was_large = self.large.is_some();
        self.large = large;
        self.reencoded = false;
        let changes = self.adopt(content, None)?;
        if was_large != large.is_some() {
            let lines = self.text.line_count();
            self.syntax = if large.is_some() {
                Syntax::off(lines)
            } else {
                Syntax::new(detect(self.path.as_deref(), &self.text), lines)
            };
        }
        Ok(changes)
    }

    /// Writes the file in UTF-8 from the next save on, which the document waits for as unsaved; whether it had
    /// another encoding.
    pub fn convert_to_utf8(&mut self) -> bool {
        if self.charset.is_none() {
            return false;
        }
        self.charset = None;
        self.format = FileFormat::default();
        self.reencoded = true;
        self.refresh_dirty();
        true
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::charset::Charset;
    use crate::disk::tests::scratch;
    use crate::{Document, Edit, FileContent, ReadOnly, SaveError};

    #[test]
    fn a_latin1_file_opens_in_the_chosen_encoding_and_saves_its_bytes_back() {
        let dir = scratch("latin1-save");
        let path = dir.join("old.txt");
        fs::write(&path, b"Gr\xFC\xDFe\r\n").unwrap();
        let mut document = Document::open(&path).unwrap();
        assert_eq!(document.read_only(), Some(ReadOnly::Undecodable));
        let content = FileContent::read_as(&path, Some(Charset::Latin1)).unwrap();
        document.reread_as(content).unwrap();
        assert_eq!(
            (document.read_only(), document.charset()),
            (None, Some(Charset::Latin1))
        );
        assert_eq!(document.text().to_string(), "Grüße\r\n");
        assert!(!document.is_dirty());
        document
            .apply(Edit {
                range_utf16: 5..5,
                text: "!".into(),
            })
            .unwrap();
        document.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Gr\xFC\xDFe!\r\n");
        let again = Document::open_as(&path, Some(Charset::Latin1)).unwrap();
        assert_eq!(again.text().to_string(), "Grüße!\r\n");
    }

    #[test]
    fn a_character_the_encoding_lacks_refuses_the_save_and_leaves_the_file() {
        let dir = scratch("latin1-refuse");
        let path = dir.join("old.txt");
        fs::write(&path, b"\xFC").unwrap();
        let mut document = Document::open_as(&path, Some(Charset::Latin1)).unwrap();
        document
            .apply(Edit {
                range_utf16: 1..1,
                text: "€".into(),
            })
            .unwrap();
        let refused = document.save();
        assert!(
            matches!(refused, Err(SaveError::Unmappable(found)) if found.character == '€'),
            "{refused:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"\xFC");
        assert!(document.is_dirty());
    }

    #[test]
    fn converting_to_utf8_waits_for_the_next_save() {
        let dir = scratch("to-utf8");
        let path = dir.join("old.txt");
        fs::write(&path, b"\xFC").unwrap();
        let mut document = Document::open_as(&path, Some(Charset::Latin1)).unwrap();
        assert!(document.convert_to_utf8());
        assert!(document.is_dirty(), "the file still holds the old encoding");
        document.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), "ü".as_bytes());
        assert!(!document.is_dirty());
        assert!(!document.convert_to_utf8(), "nothing left to convert");
    }

    #[test]
    fn a_protected_file_stays_read_only_in_its_chosen_encoding() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("latin1-protected");
        let path = dir.join("locked.txt");
        fs::write(&path, b"\xFC").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        let mut document = Document::open(&path).unwrap();
        document
            .reread_as(FileContent::read_as(&path, Some(Charset::Latin1)).unwrap())
            .unwrap();
        assert_eq!(document.read_only(), Some(ReadOnly::Protected));
        assert_eq!(document.text().to_string(), "ü");
    }
}
