//! A database on its way through the sheet that connects it: what the user typed, and what is missing of it.

use ide_connectors::wire::{Database, Engine, Postgres};
use ide_core::explain::Explained;
use splat_i18n::t;

/// The port PostgreSQL has unless somebody changed it.
pub(crate) const PORT: &str = "5432";

/// What stands in the fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    /// Whether it is an SQLite file rather than a PostgreSQL server.
    pub is_file: bool,
    pub host: String,
    pub port: String,
    pub database: String,
    pub user: String,
    pub path: String,
    pub writable: bool,
}

/// The field something is wrong in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Host,
    Port,
    Database,
    User,
    Path,
}

impl Draft {
    /// The database as the server takes it, which checks the rest, or what is missing.
    pub(crate) fn database(&self) -> Result<Database, (Field, Explained)> {
        let wrong = |field, why: &str| (field, Explained(why.to_owned()));
        let filled = |text: &str, field, why| {
            let text = text.trim();
            (!text.is_empty())
                .then(|| text.to_owned())
                .ok_or_else(|| wrong(field, why))
        };
        let engine = if self.is_file {
            let path = self.path.trim();
            if !path.starts_with('/') {
                let why = t("Gib den ganzen Pfad der Datei ein. Er beginnt mit /.");
                return Err(wrong(Field::Path, why));
            }
            Engine::Sqlite(path.into())
        } else {
            let host = filled(&self.host, Field::Host, t("Gib den Datenbankserver ein."))?;
            let port = self.port.trim().parse().ok().filter(|port| *port != 0);
            let port = port.ok_or_else(|| wrong(Field::Port, t("Der Port ist eine Zahl zwischen 1 und 65535.")))?;
            Engine::Postgres(Postgres {
                host,
                port,
                database: filled(
                    &self.database,
                    Field::Database,
                    t("Gib den Namen der Datenbank auf dem Server ein."),
                )?,
                user: filled(
                    &self.user,
                    Field::User,
                    t("Gib den Benutzernamen für die Datenbank ein."),
                )?,
            })
        };
        Ok(Database {
            engine,
            writable: self.writable,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(draft: &Draft) -> Field {
        draft.database().unwrap_err().0
    }

    #[test]
    fn a_server_needs_its_host_port_database_and_user() {
        let mut draft = Draft {
            port: PORT.into(),
            ..Draft::default()
        };
        assert_eq!(wrong(&draft), Field::Host);
        draft.host = " db.example ".into();
        assert_eq!(wrong(&draft), Field::Database);
        draft.database = "shop".into();
        assert_eq!(wrong(&draft), Field::User);
        draft.user = "reader".into();
        let server = Postgres {
            host: "db.example".into(),
            port: 5432,
            user: "reader".into(),
            database: "shop".into(),
        };
        let database = draft.database().unwrap();
        assert_eq!((database.engine, database.writable), (Engine::Postgres(server), false));
        for port in ["", "0", "65536", "x"] {
            draft.port = port.into();
            assert_eq!(wrong(&draft), Field::Port, "{port}");
        }
    }

    #[test]
    fn a_file_needs_its_whole_path_alone() {
        let mut draft = Draft {
            is_file: true,
            writable: true,
            ..Draft::default()
        };
        for path in ["", "shop.db", "~/shop.db"] {
            draft.path = path.into();
            assert_eq!(wrong(&draft), Field::Path, "{path}");
        }
        draft.path = " /srv/shop.db ".into();
        let database = draft.database().unwrap();
        assert_eq!(database.engine, Engine::Sqlite("/srv/shop.db".into()));
        assert!(database.writable);
    }
}
