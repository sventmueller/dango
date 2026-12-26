//! What the owner reads and decodes for the graphics protocols and models, and the pixels it hands over.

pub use ide_vt_shapes::Pixels;

/// Where the bytes of an image come from when a program names them instead of sending them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    /// A regular file by its path (kitty `t=f`).
    File,
    /// A temporary file, deleted once read (kitty `t=t`).
    TemporaryFile,
    /// A POSIX shared memory object by its name (kitty `t=s`).
    SharedMemory,
    /// A file by its path relative to the working directory of the program in front (Ratty's `path=`), checked to
    /// hold only plain names.
    Asset,
}

/// What the owner does for the graphics protocols: reading what a program names and decoding image file formats in
/// the sandboxed decoder. Either may refuse, which the program learns only as one failure.
pub trait Loader: Send + Sync {
    /// `size` bytes (all where 0) from `offset` of what `name` names; none where it may not or cannot be read.
    fn read(&self, medium: Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>>;
    /// The pixels of an image file such as a PNG; none where it does not decode.
    fn decode(&self, bytes: &[u8]) -> Option<Pixels>;
    /// Whether a font the terminal draws with has `c`, for the Glyph Protocol's query; none where it cannot tell
    /// quickly.
    fn covers(&self, _c: char) -> Option<bool> {
        None
    }
    /// How long the output may wait for one of its reads or decodes before the image is given up.
    fn deadline(&self) -> std::time::Duration {
        LOAD_DEADLINE
    }
}

/// A sandboxed decoder may take its own ten seconds for one try, so a shorter wait would give up images it still
/// delivers on a busy Mac.
const LOAD_DEADLINE: std::time::Duration = std::time::Duration::from_secs(12);
