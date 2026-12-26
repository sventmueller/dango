//! What the tests of this crate write for.

use ide_core::settings::{Key, Sharing};

use crate::purpose::{Purpose, Words};

pub(crate) const WORDS: Words = Words {
    provider_gone: "gone",
    key_missing: "no key",
    no_model: "no model",
};

pub(crate) const PURPOSE: Purpose = Purpose {
    model: Key::user("testModel", Sharing::Shared, || None),
    consent: Key::user("testConsent", Sharing::PerMac, Vec::new),
    system: "You write a test.",
    max_tokens: 4321,
    claude_model: "haiku",
    label: "test text",
    words: || WORDS,
};
