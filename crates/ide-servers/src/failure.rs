//! Why a call to a server has no answer.

use ide_server_client::CallError;
use ide_wire::{Refusal, Reply};
use splat_i18n::t;

/// Why a call about the list has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// No server answered in time.
    Unreachable,
    /// The server said no, for this reason.
    Refused(Refusal),
}

impl Failure {
    pub fn unexpected(reply: &Reply) -> Failure {
        Failure::Refused(format!("{reply:?}").into())
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unreachable => f.write_str(t("Der Server ist nicht erreichbar.")),
            Failure::Refused(why) => f.write_str(&why.reason),
        }
    }
}

/// The answer `result` holds, a refusal as the failure it is.
pub fn answer(result: Result<Reply, CallError>) -> Result<Reply, Failure> {
    match result {
        Ok(Reply::Refused(why)) | Err(CallError::Refused(why)) => Err(Failure::Refused(why)),
        Ok(reply) => Ok(reply),
        Err(CallError::Closed | CallError::Expired) => Err(Failure::Unreachable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_carries_the_servers_reason_and_a_lost_server_is_unreachable() {
        let refused = answer(Ok(Reply::refused("no")));
        assert_eq!(refused, Err(Failure::Refused("no".into())));
        assert_eq!(
            answer(Err(CallError::Refused("busy".into()))),
            Err(Failure::Refused("busy".into()))
        );
        assert_eq!(answer(Err(CallError::Expired)), Err(Failure::Unreachable));
        assert_eq!(answer(Err(CallError::Closed)), Err(Failure::Unreachable));
        assert_eq!(answer(Ok(Reply::Done)), Ok(Reply::Done));
        assert_eq!(
            Failure::Unreachable.to_string(),
            splat_i18n::t("Der Server ist nicht erreichbar.")
        );
    }
}
