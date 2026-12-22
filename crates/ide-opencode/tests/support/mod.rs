//! What the test files share: the checker for the schema and a session against the stand-in.

#![expect(dead_code, reason = "each test file uses its own part of them")]

pub(crate) mod run;
pub(crate) mod schema;
