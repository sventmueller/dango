//! What the user set for the central agent besides its projects: who answers, and what it may read.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::history::DAYS;
use crate::seal::Vault;
use crate::wire::{Operator, VisibleConnections};

pub(crate) const FILE: &str = "sources";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    pub operator: Option<Operator>,
    pub connections: VisibleConnections,
    /// Folders it may read, resolved.
    pub folders: Vec<PathBuf>,
    /// How many days the conversation is kept.
    pub days: u32,
}

impl Default for Chosen {
    fn default() -> Chosen {
        Chosen {
            operator: None,
            connections: VisibleConnections::default(),
            folders: Vec::new(),
            days: DAYS,
        }
    }
}

/// What `content` keeps, as it goes to another server: neither the model nor a connection or a folder is the same there.
pub(crate) fn carried(content: &[u8]) -> serde_json::Result<Vec<u8>> {
    let chosen: Chosen = serde_json::from_slice(content)?;
    // Whoever left a service out would find it released there.
    let connections = match chosen.connections {
        VisibleConnections::All { except } if except.is_empty() => VisibleConnections::default(),
        _ => VisibleConnections::Only {
            connections: Vec::new(),
        },
    };
    serde_json::to_vec(&Chosen {
        connections,
        days: chosen.days,
        ..Chosen::default()
    })
}

pub struct Sources {
    vault: Arc<Vault>,
    chosen: Chosen,
}

impl Sources {
    pub fn open(vault: Arc<Vault>) -> io::Result<Sources> {
        let chosen = vault.read(FILE)?.unwrap_or_default();
        Ok(Sources { vault, chosen })
    }

    pub fn chosen(&self) -> &Chosen {
        &self.chosen
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Chosen)) -> io::Result<()> {
        let mut chosen = self.chosen.clone();
        change(&mut chosen);
        self.vault.write(FILE, &chosen)?;
        self.chosen = chosen;
        Ok(())
    }
}
