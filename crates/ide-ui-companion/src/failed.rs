//! Why a command of the iPhone was not carried out.

use ide_core::explain::Explained;

/// Why a command was not carried out, or may not have been, with why in one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    Refused(Explained),
    /// It may have taken effect or not, so the iPhone sends it again only under its id.
    Unclear(Explained),
}

impl From<Explained> for Failed {
    fn from(why: Explained) -> Failed {
        Failed::Refused(why)
    }
}

impl From<ide_ui_agent::Unsent> for Failed {
    fn from(unsent: ide_ui_agent::Unsent) -> Failed {
        match unsent {
            ide_ui_agent::Unsent::Refused(why) => Failed::Refused(why),
            ide_ui_agent::Unsent::Unclear(why) | ide_ui_agent::Unsent::Unknowable(why) => Failed::Unclear(why),
        }
    }
}
