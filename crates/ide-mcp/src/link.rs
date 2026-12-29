//! What the program and the app say to each other: one JSON value per line over the app's socket. The program begins
//! with a [`Hello`]; each [`Asked`] gets one [`Told`] with its id.

use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use ide_wire::Endpoint;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest line either side takes, which leaves room for a picture of a page.
const LONGEST: u64 = 48 << 20;

/// Who is at the other end; the app takes it as a name to go by, not as a proof.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hello {
    /// The app's thread whose agent started the program.
    pub thread: Option<String>,
    /// The agent the program is registered with, for one the app did not start.
    pub client: Option<String>,
    /// The folder the agent works in.
    pub folder: PathBuf,
    /// What the server gave the thread's program, by [`crate::PROOF_VAR`]; programs before 1.0.61 send none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    pub id: u64,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// The tools on offer now.
    Tools,
    Call {
        name: String,
        arguments: Value,
    },
    /// The agent no longer waits for call `id`.
    Cancel,
}

/// The id of a [`Told`] nobody asked for: the tools changed, so the agent should list them again. Earlier programs pass
/// over an id they do not know.
pub const CHANGED: u64 = u64::MAX;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub id: u64,
    pub answer: Answer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// As `tools/list` names them.
    Tools(Vec<Value>),
    Called(Outcome),
}

/// What a call came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub parts: Vec<Part>,
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Text(String),
    Picture { media_type: String, base64: String },
}

/// Why a call came to nothing, in English as the agent reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason(String);

impl From<String> for Reason {
    fn from(why: String) -> Reason {
        Reason(why)
    }
}

impl From<&str> for Reason {
    fn from(why: &str) -> Reason {
        Reason(why.to_owned())
    }
}

impl From<Reason> for String {
    fn from(why: Reason) -> String {
        why.0
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Outcome {
    pub fn text(text: impl Into<String>) -> Outcome {
        Outcome {
            parts: vec![Part::Text(text.into())],
            failed: false,
        }
    }

    pub fn failed(why: impl Into<String>) -> Outcome {
        Outcome {
            parts: vec![Part::Text(why.into())],
            failed: true,
        }
    }
}

/// Where the app listens, with `folder` its [`crate::FOLDER`].
pub fn endpoint(folder: &Path) -> Endpoint {
    // Apps of several data folders run at once, and the sandbox keeps commands away from folders of this name.
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(folder, &mut hasher);
    let name = format!(
        "{}{:012x}",
        ide_process::sandbox::SERVER_FALLBACK_PREFIX,
        std::hash::Hasher::finish(&hasher) >> 16
    );
    Endpoint::new(folder, &ide_process::sandbox::user_temp_dir().join(name))
}

/// Writes `value` as one line.
pub fn write_line(to: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// The next line's value, `None` at the end; a line longer than the limit or without a value is an error.
pub fn read_line<T: DeserializeOwned>(from: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    let read = from.by_ref().take(LONGEST).read_until(b'\n', &mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        let kind = if u64::try_from(read).is_ok_and(|read| read >= LONGEST) {
            io::ErrorKind::InvalidData
        } else {
            io::ErrorKind::UnexpectedEof
        };
        return Err(kind.into());
    }
    Ok(Some(serde_json::from_slice(&line)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_data_folders_with_too_long_paths_have_sockets_of_their_own() {
        let long = |name: &str| Path::new("/").join("x".repeat(120)).join(name);
        let (one, other) = (endpoint(&long("one")).socket(), endpoint(&long("other")).socket());
        assert_ne!(one, other);
        assert!(one.as_os_str().len() <= ide_wire::MAX_SOCKET_PATH, "{one:?}");
    }

    #[test]
    fn messages_survive_the_way_and_a_cut_line_is_an_error() {
        let asked = Asked {
            id: 7,
            what: What::Call {
                name: "push".into(),
                arguments: serde_json::json!({"workspace": "a\nb"}),
            },
        };
        let mut bytes = Vec::new();
        write_line(&mut bytes, &asked).unwrap();
        write_line(&mut bytes, &Hello::default()).unwrap();
        let mut from = bytes.as_slice();
        assert_eq!(read_line::<Asked>(&mut from).unwrap(), Some(asked));
        assert_eq!(read_line::<Hello>(&mut from).unwrap(), Some(Hello::default()));
        assert_eq!(read_line::<Hello>(&mut from).unwrap(), None);
        assert!(read_line::<Hello>(&mut b"{}".as_slice()).is_err());
    }
}
