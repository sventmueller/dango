//! The voice of the app as far as it needs no iPhone (E522): the conversation's state, the API's events, the functions
//! the model calls, the dictating, and what is read aloud of the central workspace. `voice` holds the sound, the connection and the buttons.

pub(crate) mod conversation;
pub(crate) mod dictating;
pub(crate) mod hub;
pub(crate) mod key_form;
pub(crate) mod orders;
pub(crate) mod reading;
pub(crate) mod realtime;
pub(crate) mod state;
pub(crate) mod tools;
