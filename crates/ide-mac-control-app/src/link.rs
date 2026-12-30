//! What the server and the program say to each other over [`ide_mac_helper::link`].

use std::sync::Arc;

use ide_mac_control::Helper;
use ide_mac_control::wire::{Answer, Refused, Reply, Request};
use ide_mac_helper::link::{Asked, Away};

/// The program, as the server reaches it.
pub struct Program(ide_mac_helper::link::Program);

impl Program {
    /// The program launchd starts for `service`, if it is signed as `requirement`.
    pub fn at(service: &str, requirement: &str) -> Option<Program> {
        ide_mac_helper::link::Program::at(service, requirement).map(Program)
    }
}

impl Helper for Program {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        let failed = |error: serde_json::Error| Refused::Failed { why: error.to_string() };
        let bytes = serde_json::to_vec(request).map_err(failed)?;
        let said = self.0.ask(&bytes).map_err(|Away| Refused::Away)?;
        match serde_json::from_slice(&said).map_err(failed)? {
            Reply::Ok(answer) => Ok(answer),
            Reply::Err(refused) => Err(refused),
        }
    }
}

/// How the program answers what it is asked, with `helper`.
pub fn answering(helper: Arc<dyn Helper>) -> Box<dyn Fn(Asked) -> Vec<u8> + Send + Sync> {
    Box::new(move |asked| {
        let reply = match asked {
            Asked::Said(said) => match serde_json::from_slice::<Request>(&said) {
                Ok(request) => helper.ask(&request),
                Err(error) => Err(Refused::Failed { why: error.to_string() }),
            },
            Asked::ByAnother => Err(Refused::Caller),
            Asked::Senseless => Err(Refused::Unknown),
        };
        serde_json::to_vec(&Reply::from(reply)).unwrap_or_default()
    })
}
