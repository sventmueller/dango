//! What the user hears once where the outbox's file did not parse: the app puts such a file aside and starts anew, so
//! nothing else shows that the prompts in it do not go.

use std::io;
use std::path::{Path, PathBuf};

use ide_companion::outbox::asides;
use splat_i18n::t;

/// The files put aside that the user was not told of yet.
#[derive(Debug, Default)]
pub(crate) struct Untold(Vec<PathBuf>);

impl Untold {
    /// Those of the outbox at `path`, also of an earlier run that ended in the background before it could tell.
    pub(crate) fn of(path: &Path) -> io::Result<Untold> {
        asides(path).map(Untold)
    }

    /// The title and the text of the alert, `None` where there is nothing to tell.
    pub(crate) fn notice(&self) -> Option<(&'static str, &'static str)> {
        (!self.0.is_empty()).then(|| {
            (
                t("Wartende Prompts nicht lesbar"),
                t(
                    "Prompts, die auf diesem iPhone noch auf das Senden warteten, ließen sich nicht mehr lesen. Prüfe deine Threads und sende sie bei Bedarf noch einmal.",
                ),
            )
        })
    }

    /// The user was told: renames the files, which stay, so that no later launch tells of them again.
    pub(crate) fn told(self) -> io::Result<()> {
        for file in self.0 {
            let mut name = file.clone().into_os_string();
            name.push(".told");
            std::fs::rename(file, name)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::outbox::Outbox;

    use super::*;

    /// Runs `test` with the path of an outbox in a folder of its own that is gone afterwards.
    fn with_outbox(name: &str, test: impl FnOnce(&Path)) {
        let folder = std::env::temp_dir().join(format!("damaged-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        test(&folder.join("outbox.json"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn prompts_lost_with_a_damaged_file_are_told_of_once() {
        with_outbox("once", |path| {
            std::fs::write(path, b"{\"entries\": [secret").unwrap();
            assert!(Outbox::load(path, 5000.0).unwrap().is_empty());
            let untold = Untold::of(path).unwrap();
            let (title, why) = untold.notice().unwrap();
            assert!(!title.contains("secret") && !why.contains("secret"));
            untold.told().unwrap();
            assert!(Untold::of(path).unwrap().notice().is_none(), "the next launch");
            let kept = path.with_file_name("outbox.json.unreadable-5000.told");
            assert_eq!(std::fs::read(kept).unwrap(), b"{\"entries\": [secret");
        });
    }

    #[test]
    fn a_launch_that_could_not_tell_leaves_it_to_the_next_and_new_damage_is_told_again() {
        with_outbox("again", |path| {
            std::fs::write(path, b"{").unwrap();
            Outbox::load(path, 5000.0).unwrap();
            drop(Untold::of(path).unwrap());
            Outbox::load(path, 6000.0).unwrap();
            let untold = Untold::of(path).unwrap();
            assert!(untold.notice().is_some());
            untold.told().unwrap();
            std::fs::write(path, b"{").unwrap();
            Outbox::load(path, 7000.0).unwrap();
            assert!(Untold::of(path).unwrap().notice().is_some());
        });
    }

    #[test]
    fn an_outbox_that_reads_or_is_missing_tells_nothing() {
        with_outbox("whole", |path| {
            assert!(Untold::of(path).unwrap().notice().is_none());
            std::fs::write(path, b"{\"entries\": []}").unwrap();
            Outbox::load(path, 5000.0).unwrap();
            assert!(Untold::of(path).unwrap().notice().is_none());
        });
        assert!(
            Untold::of(Path::new("/nowhere/outbox.json"))
                .unwrap()
                .notice()
                .is_none()
        );
    }
}
