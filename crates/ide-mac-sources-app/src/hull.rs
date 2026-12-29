//! What the program gives up before it reads anything (R258): the network, other programs, and every file of the user
//! but the few it is for. A fault in it then opens no more than those.

use std::ffi::{CStr, CString, c_char, c_int};
use std::io;
use std::path::{Path, PathBuf};

use ide_process::sandbox::resolved;

unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(error: *mut c_char);
}

/// Where the program goes in its hull.
pub struct Places {
    /// The user's home folder.
    pub home: PathBuf,
    /// The folder of its log.
    pub data: PathBuf,
    /// The program's own bundle.
    pub bundle: PathBuf,
    /// The user's folders for temporary files and caches below `/var/folders`.
    pub scratch: Vec<PathBuf>,
    /// The server's socket, by which the program sees whose it is.
    pub socket: PathBuf,
    /// The program's identifier, under which AppKit keeps its window's place.
    pub identifier: String,
}

/// What it reads below the home folder besides its own.
const READS: &[&str] = &[
    "Library/Messages",
    "Library/Group Containers/group.net.whatsapp.WhatsApp.shared",
    // Apple's interfaces read these inside the program that calls them.
    "Library/Application Support/AddressBook",
    "Library/Calendars",
    "Library/Group Containers/group.com.apple.calendar",
    // Every window needs these.
    "Library/Preferences",
    "Library/Fonts",
    "Library/Input Methods",
    "Library/Keyboard Layouts",
    "Library/Keychains",
];

impl Places {
    /// The hull in the language of macOS's sandbox, in which the last rule that fits counts. There is none where a
    /// folder to be opened for writing leads elsewhere, as a link in its place would open whatever it points to.
    pub fn profile(&self) -> io::Result<String> {
        let library = self.home.join("Library");
        let own = [
            self.data.clone(),
            library.join("Caches").join(&self.identifier),
            library
                .join("Saved Application State")
                .join(format!("{}.savedState", self.identifier)),
        ];
        for folder in &own {
            self.leads_nowhere_else(folder)?;
        }
        for folder in &self.scratch {
            if !is_scratch(&resolved(folder)) {
                return Err(leads_elsewhere(folder));
            }
        }
        let writes: String = own.iter().chain(&self.scratch).map(|path| subpath(path)).collect();
        let reads = READS.iter().map(|path| self.home.join(path));
        let reads: String = reads
            .filter(|path| self.leads_nowhere_else(path).is_ok())
            .map(|path| subpath(&path))
            .collect();
        let bundle = subpath(&self.bundle);
        Ok(format!(
            "(version 1)\n(allow default)\n\
             (deny network*)\n(allow network-outbound (literal {}))\n\
             (deny process-fork)\n(deny process-exec*)\n\
             (deny file-write*)\n(allow file-write*{writes} (literal \"/dev/null\"))\n\
             (deny file-read-data{} (subpath \"/Volumes\"))\n(allow file-read-data{bundle}{writes}{reads})\n",
            quoted(&self.socket),
            subpath(&self.home),
        ))
    }

    /// Refuses `folder` below the home folder if a link on the way there leads out of its place. The home folder itself
    /// may be reached over one.
    fn leads_nowhere_else(&self, folder: &Path) -> io::Result<()> {
        let within = folder.strip_prefix(&self.home).map_err(|_| leads_elsewhere(folder))?;
        if resolved(folder) == resolved(&self.home).join(within) {
            Ok(())
        } else {
            Err(leads_elsewhere(folder))
        }
    }
}

/// Whether `folder`, resolved, is one macOS keeps a user's temporary files and caches in, `/private/var/folders/x/y`.
fn is_scratch(folder: &Path) -> bool {
    let within = folder.strip_prefix("/private/var/folders");
    within.is_ok_and(|within| within.components().count() == 2)
}

fn leads_elsewhere(folder: &Path) -> io::Error {
    let leads = resolved(folder);
    io::Error::other(format!("{} leads to {}", folder.display(), leads.display()))
}

fn subpath(path: &Path) -> String {
    format!(" (subpath {})", quoted(path))
}

/// `path` as a string of the profile, resolved, since the sandbox compares what a path leads to.
fn quoted(path: &Path) -> String {
    let path = resolved(path);
    format!(
        "\"{}\"",
        path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// Puts this process into the hull `profile` for the rest of its life.
pub fn enter(profile: &str) -> io::Result<()> {
    let profile = CString::new(profile)?;
    let mut error = std::ptr::null_mut();
    // SAFETY: The profile ends with a NUL; the call writes a string or null into `error`.
    if unsafe { sandbox_init(profile.as_ptr(), 0, &raw mut error) } == 0 {
        return Ok(());
    }
    if error.is_null() {
        return Err(io::Error::other("the sandbox refused its profile"));
    }
    // SAFETY: A failed call leaves a string there, which is given back once it is copied.
    let why = unsafe {
        let why = CStr::from_ptr(error).to_string_lossy().into_owned();
        sandbox_free_error(error);
        why
    };
    Err(io::Error::other(why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_is_shut_but_for_what_the_program_is_for() {
        let places = Places {
            home: "/nowhere/me".into(),
            data: "/nowhere/me/Library/Application Support/own".into(),
            bundle: "/nowhere/app".into(),
            scratch: vec!["/var/folders/xx/own".into()],
            socket: "/nowhere/me/s\"ock".into(),
            identifier: "app.own".into(),
        };
        let profile = places.profile().unwrap();
        let shut = profile.find("(deny file-read-data (subpath \"/nowhere/me\")").unwrap();
        let open = profile.find("(allow file-read-data").unwrap();
        assert!(shut < open);
        assert!(profile.contains("(subpath \"/nowhere/me/Library/Messages\")"));
        assert!(profile.contains("(subpath \"/private/var/folders/xx/own\")"));
        assert!(profile.contains("(literal \"/nowhere/me/s\\\"ock\")"));
        for never in ["Documents", ".ssh", "Library/Mail", "Library/Application Support\")"] {
            assert!(!profile.contains(never), "{never}");
        }
    }

    #[test]
    fn a_folder_that_leads_elsewhere_is_never_opened() {
        let dir = ide_core::testing::scratch("hull-links");
        let home = dir.path().join("me");
        let places = |scratch: &Path| Places {
            home: home.clone(),
            data: home.join("Library/Application Support/own"),
            bundle: "/nowhere/app".into(),
            scratch: vec![scratch.into()],
            socket: home.join("sock"),
            identifier: "own".into(),
        };
        let private = home.join("Documents");
        for folder in [&private, &home.join("Library/Caches"), &home.join("Library/Messages")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let usual = Path::new("/var/folders/xx/own");
        assert!(places(usual).profile().unwrap().contains("me/Library/Messages\")"));
        assert!(places(&private).profile().is_err());
        assert!(places(Path::new("/var/folders")).profile().is_err());

        let link = |place: &str| {
            let place = home.join(place);
            std::os::unix::fs::symlink(&private, &place).unwrap();
            place
        };
        for own in ["Library/Caches/own", "Library/Application Support"] {
            let link = link(own);
            let refused = places(usual).profile().unwrap_err();
            assert!(refused.to_string().contains("leads to"), "{refused}");
            std::fs::remove_file(link).unwrap();
        }
        link("Library/Fonts");
        let profile = places(usual).profile().unwrap();
        assert!(!profile.contains("Documents") && !profile.contains("Library/Fonts"));
    }
}
