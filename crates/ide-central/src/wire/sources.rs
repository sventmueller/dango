//! Who answers as the central agent, and what it may read besides the projects.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// An agent with the model of the server it runs on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operator {
    /// The id of [`OperatorChoice`].
    pub agent: String,
    /// The id of [`OfferedModel`].
    pub model: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operators {
    /// None until the user chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Operator>,
    /// What a client may offer first while nothing is chosen: the agent the user worked with last, where it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested: Option<Operator>,
    /// The own agent first.
    pub agents: Vec<OperatorChoice>,
    /// Those set up on the server.
    pub models: Vec<OfferedModel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperatorChoice {
    pub id: String,
    pub name: String,
    /// Why it cannot be chosen as it is installed now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The ids of the models it can work with.
    pub models: Vec<String>,
    /// Whether it is signed in on the server, as for threads, and answers with that; none where it has no sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription: Option<bool>,
    /// What the user does so that it can answer with its sign-in, in their words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// What the user ran in a terminal of a server before 6.10 to sign an agent in for the central workspace alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInLine {
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedModel {
    pub id: String,
    /// The service and the model.
    pub name: String,
    pub model: String,
}

/// Which connected services it reads from, by the ids of their connections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "show", rename_all = "snake_case")]
pub enum VisibleConnections {
    /// Every one, also those still to come, but for these.
    All {
        except: Vec<String>,
    },
    Only {
        connections: Vec<String>,
    },
}

impl VisibleConnections {
    pub fn holds(&self, connection: &str) -> bool {
        match self {
            VisibleConnections::All { except } => !except.iter().any(|id| id == connection),
            VisibleConnections::Only { connections } => connections.iter().any(|id| id == connection),
        }
    }
}

impl Default for VisibleConnections {
    fn default() -> VisibleConnections {
        // As a thread has every service that is connected; it only reads there on its own.
        VisibleConnections::All { except: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralSources {
    pub connections: VisibleConnections,
    pub choices: Vec<ConnectionChoice>,
    pub folders: Vec<FolderChoice>,
    /// How many days the conversation is kept.
    pub days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionChoice {
    pub connection: String,
    pub name: String,
    pub visible: bool,
}

/// A folder it may read, never write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderChoice {
    pub folder: PathBuf,
    /// Why it cannot be read now, such as because it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}
