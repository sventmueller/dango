//! The reads and decodes the graphics protocols wait for (E27): a file, temporary file, shared memory object or asset a
//! program names, inflated where it came deflated, and an image file format decoded, all through the owner's `Loader`.
//! A terminal whose owner defers them (`Terminal::defer_loads`) hands each out as a `LoadRequest` and keeps the output
//! after it until the owner brings back what it came to, so the owner can wait for it away from the screen's lock.

use super::{Loader, Medium, Pixels};
use crate::model::{self, Format, Model};

/// Why a load failed, as kitty's protocol words it; the other protocols do not answer.
pub(crate) type Failure = &'static str;

/// Every way a named file can fail to be read, which the protocol wants told apart by nothing.
pub(crate) const UNREADABLE: Failure = "EBADF:Failed to read image file";
pub(crate) const NOT_INFLATED: Failure = "EINVAL:the compressed data does not inflate";
pub(crate) const NOT_DECODED: Failure = "EINVAL:the PNG does not decode";
pub(crate) const NO_DECODER: Failure = "EINVAL:PNG is not supported here";
/// The terminals of the app together hold as many transmissions under way as they may.
pub(crate) const TOO_MUCH_LOADING: Failure = "ENOSPC:too many images are loading";
const NO_MODEL: Failure = "EINVAL:the model does not read";

/// The most bytes a kitty transmission may carry before or after inflating.
pub(crate) const MOST_DATA: usize = 400 << 20;

/// Where the bytes of a load are.
#[derive(Debug)]
pub(crate) enum Source {
    /// Sent with the command.
    Sent(Vec<u8>),
    /// Named by the program: `size` bytes from `offset`, all where 0.
    Named {
        medium: Medium,
        name: String,
        offset: u64,
        size: u64,
    },
}

impl Source {
    fn read(self, loader: Option<&dyn Loader>) -> Option<Vec<u8>> {
        match self {
            Source::Sent(bytes) => Some(bytes),
            Source::Named {
                medium,
                name,
                offset,
                size,
            } => loader?.read(medium, &name, offset, size),
        }
    }
}

/// What a load does.
#[derive(Debug)]
pub(crate) enum Work {
    /// A kitty transmission: its bytes, inflated, then decoded where it is a PNG (`f=100`).
    Image {
        source: Source,
        inflate: bool,
        decode: bool,
    },
    /// An iTerm2 file, decoded.
    Picture(Vec<u8>),
    /// A Ratty model with the pictures it embeds decoded; `key` is the number the model gets.
    Model {
        source: Source,
        format: Format,
        normalize: bool,
        key: u64,
    },
}

/// What a load came to.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// Raw pixels, to be read as the command's format says.
    Bytes(Vec<u8>),
    /// A decoded picture.
    Pixels(Pixels),
    Model(Model),
}

impl Work {
    /// Whether the owner may take long over it: it names a file, or it needs the decoder.
    pub(crate) fn waits(&self) -> bool {
        match self {
            Work::Image { source, decode, .. } => *decode || matches!(source, Source::Named { .. }),
            Work::Picture(_) => true,
            Work::Model { source, format, .. } => *format == Format::Glb || matches!(source, Source::Named { .. }),
        }
    }

    /// Does the work with `loader`; without one, nothing named is read and nothing decoded.
    pub(crate) fn perform(self, loader: Option<&dyn Loader>) -> Result<Outcome, Failure> {
        match self {
            Work::Image {
                source,
                inflate,
                decode,
            } => {
                let data = source.read(loader).ok_or(UNREADABLE)?;
                let data = if inflate {
                    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, MOST_DATA)
                        .map_err(|_| NOT_INFLATED)?
                } else {
                    data
                };
                if !decode {
                    return Ok(Outcome::Bytes(data));
                }
                let loader = loader.ok_or(NO_DECODER)?;
                loader.decode(&data).map(Outcome::Pixels).ok_or(NOT_DECODED)
            }
            Work::Picture(bytes) => loader
                .and_then(|loader| loader.decode(&bytes))
                .map(Outcome::Pixels)
                .ok_or(NOT_DECODED),
            Work::Model {
                source,
                format,
                normalize,
                key,
            } => {
                let bytes = source.read(loader).ok_or(UNREADABLE)?;
                let decode = loader.map(|loader| |picture: &[u8]| loader.decode(picture));
                let decode = decode.as_ref().map(|decode| decode as &model::Decode<'_>);
                model::read(format, &bytes, normalize, decode, key)
                    .map(Outcome::Model)
                    .map_err(|_| NO_MODEL)
            }
        }
    }
}

/// A read or decode a terminal waits for, from `Terminal::take_loads`.
#[derive(Debug)]
pub struct LoadRequest {
    pub(crate) id: u64,
    pub(crate) work: Work,
    /// Its bytes counted against the shared budget until it is done.
    pub(crate) _held: Option<super::budget::Held>,
}

impl LoadRequest {
    /// The number `Terminal::abandon_load` knows it by.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Reads and decodes through `loader`, which may take as long as the loader does; `Terminal::finish_load` takes
    /// the result.
    pub fn perform(self, loader: &dyn Loader) -> Loaded {
        Loaded {
            id: self.id,
            outcome: self.work.perform(Some(loader)),
        }
    }
}

#[derive(Debug)]
pub struct Loaded {
    pub(crate) id: u64,
    pub(crate) outcome: Result<Outcome, Failure>,
}

impl Loaded {
    /// The number of the request it answers.
    pub fn id(&self) -> u64 {
        self.id
    }
}
