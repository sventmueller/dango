//! The files the Ratty Graphics Protocol names by a path beneath `assets` (F223): read from the working directory of
//! the program in front of the session, as Ratty reads them from its own, and then as any file the owner's loader
//! may or may not read (R31).

use std::fs::File;
use std::sync::Arc;

use term_vt::graphics::{Loader, Medium, Pixels};

/// The owner's loader with assets resolved against the program in front of the terminal on `master`.
pub(crate) struct ProgramFiles {
    pub(crate) inner: Arc<dyn Loader>,
    pub(crate) master: File,
}

impl Loader for ProgramFiles {
    fn read(&self, medium: Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
        if medium != Medium::Asset {
            return self.inner.read(medium, name, offset, size);
        }
        let group = crate::sys::foreground_group(&self.master)?;
        let directory = ide_core::system::working_directory(group)?;
        let path = directory.join(name);
        self.inner.read(Medium::File, path.to_str()?, offset, size)
    }

    fn decode(&self, bytes: &[u8]) -> Option<Pixels> {
        self.inner.decode(bytes)
    }

    fn covers(&self, c: char) -> Option<bool> {
        self.inner.covers(c)
    }

    fn deadline(&self) -> std::time::Duration {
        self.inner.deadline()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use ide_core::testing::scratch;

    use super::*;
    use crate::pty::{Launch, spawn};

    /// A loader that answers every read with the name it was asked for and keeps the requests.
    #[derive(Default)]
    struct Echo {
        asked: Mutex<Vec<(Medium, String)>>,
    }

    impl Loader for Echo {
        fn read(&self, medium: Medium, name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
            self.asked.lock().unwrap().push((medium, name.to_string()));
            Some(name.as_bytes().to_vec())
        }

        fn decode(&self, bytes: &[u8]) -> Option<Pixels> {
            Pixels::new(1, 1, bytes.to_vec())
        }

        fn covers(&self, c: char) -> Option<bool> {
            Some(c == 'a')
        }

        fn deadline(&self) -> Duration {
            Duration::from_secs(3)
        }
    }

    fn files(master: File) -> (Arc<Echo>, ProgramFiles) {
        let echo = Arc::new(Echo::default());
        let inner: Arc<dyn Loader> = echo.clone();
        (echo, ProgramFiles { inner, master })
    }

    #[test]
    fn everything_but_an_asset_goes_to_the_owners_loader_as_it_came() {
        let (echo, files) = files(File::open("/dev/null").unwrap());
        assert_eq!(
            files.read(Medium::File, "/tmp/cat.png", 0, 0),
            Some(b"/tmp/cat.png".to_vec())
        );
        assert_eq!(
            files.decode(&[1, 2, 3, 4]).map(|pixels| pixels.rgba),
            Some(vec![1, 2, 3, 4])
        );
        assert_eq!((files.covers('a'), files.covers('b')), (Some(true), Some(false)));
        assert_eq!(files.deadline(), Duration::from_secs(3));
        assert_eq!(
            files.read(Medium::Asset, "cat.png", 0, 0),
            None,
            "no terminal, no program in front"
        );
        assert_eq!(
            *echo.asked.lock().unwrap(),
            [(Medium::File, "/tmp/cat.png".to_string())]
        );
    }

    #[test]
    fn an_asset_is_read_from_the_folder_of_the_program_in_front() {
        let dir = scratch("assets-front");
        let real = dir.canonicalize().unwrap();
        let launch = Launch {
            program: "/bin/sleep".into(),
            args: vec!["5".into()],
            cwd: dir.to_path_buf(),
            env: HashMap::new(),
        };
        let size = libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let pty = spawn(&launch, &size).expect("sleep starts");
        let (echo, files) = files(pty.file().try_clone().unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        let wanted = real.join("pictures/cat.png");
        let mut read = None;
        while Instant::now() < deadline {
            read = files.read(Medium::Asset, "pictures/cat.png", 0, 0);
            if read.as_deref() == Some(wanted.to_str().unwrap().as_bytes()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(read, Some(wanted.to_str().unwrap().as_bytes().to_vec()));
        assert!(
            echo.asked
                .lock()
                .unwrap()
                .iter()
                .all(|(medium, _)| *medium == Medium::File)
        );
    }
}
