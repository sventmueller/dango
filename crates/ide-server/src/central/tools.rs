//! The tools of the central agent as the server carries them out (docs/phase-43.md, E624, E627,
//! E628). Each call shows in the
//! conversation, and whose content it brings is noted before the agent has it.

use std::sync::{Mutex, Weak};

use ide_central::drafts::Undone;
use ide_central::tools::{self as offered, find};
use ide_central::wire::{Event, Marks, Said, SettingsPage};
use ide_core::LockRepairing;
use ide_mcp::link::{Outcome, Part};
use ide_wire::{Refusal, refusal};
use serde_json::Value;
use splat_i18n::{t, tf};

use super::kept::{Halt, Run, during};
use super::reading::{self, Folders};
use super::{attached, drafts, mac, plans, services, work};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::limited::files::start;
use crate::limited::toolbox::Toolbox;

/// The most of an answer the agent gets, in bytes.
const ANSWER: usize = 60_000;

/// What a tool brought, with whose content it is.
pub(super) struct Answer {
    pub(super) text: String,
    pub(super) marks: Marks,
    /// The line about it in the conversation; none where it left an entry of its own.
    pub(super) step: Option<String>,
}

/// Why it brought nothing.
#[derive(Debug)]
pub(super) struct Refused {
    /// In English as the agent reads it.
    pub(super) why: String,
    /// What the user reads instead of the usual line, with the page of the settings that changes it.
    pub(super) barred: Option<(String, SettingsPage)>,
}

impl From<String> for Refused {
    fn from(why: String) -> Refused {
        Refused { why, barred: None }
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Refused {
        why.to_owned().into()
    }
}

impl From<Undone> for Refused {
    fn from(why: Undone) -> Refused {
        why.to_string().into()
    }
}

impl From<Refusal> for Refused {
    fn from(why: Refusal) -> Refused {
        why.reason.into()
    }
}

impl From<Refused> for Refusal {
    fn from(refused: Refused) -> Refusal {
        Refusal::coded(refusal::FAILED, refused.why)
    }
}

impl From<Halt> for Refused {
    fn from(halt: Halt) -> Refused {
        match halt {
            Halt::Stopped => "The user stopped you.".into(),
            Halt::Failed(why) => why.into(),
        }
    }
}

/// The tools for one run of the agent.
pub(super) struct CentralTools {
    hub: Weak<Hub>,
    run: Run,
    folders: Mutex<Folders>,
}

impl CentralTools {
    pub(super) fn new(hub: Weak<Hub>, run: Run) -> CentralTools {
        CentralTools {
            hub,
            run,
            folders: Mutex::default(),
        }
    }

    fn carry_out(&self, hub: &Hub, name: &str, arguments: &Value) -> Result<Answer, Refused> {
        let text = |name: &str| arguments.get(name).and_then(Value::as_str).unwrap_or_default();
        let list = |name: &str| -> Vec<String> {
            let items = arguments.get(name).and_then(Value::as_array).into_iter().flatten();
            items.filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let run = &self.run;
        let read = |brought: (String, Marks), step: String| Answer {
            text: brought.0,
            marks: brought.1,
            step: Some(step),
        };
        let state = || t("Stand der Projekte gelesen").to_owned();
        let folders = || self.folders.lock_or_reset("the folders of the central agent");
        Ok(match name {
            offered::OVERVIEW => read(reading::overview(hub)?, state()),
            offered::PROJECTS => read(reading::projects(hub)?, state()),
            offered::READ_THREAD => {
                let messages = arguments.get("messages").and_then(Value::as_u64).unwrap_or(20);
                let (project, brought) = reading::thread(hub, text("thread"), messages)?;
                read(brought, tf("Einen Thread in {} gelesen", &[&project]))
            }
            offered::AUTOMATIONS => read(reading::automations(hub)?, t("Automationen gelesen").to_owned()),
            offered::FIND_ACTIONS => {
                let connection = Some(text("connection")).filter(|name| !name.is_empty());
                let brought = services::find(hub, text("query"), connection)?;
                read(brought, t("Verbundene Dienste durchsucht").to_owned())
            }
            offered::USE_CONNECTOR => {
                let sent = arguments.get("arguments").cloned();
                let sent = sent.unwrap_or_else(|| Value::Object(serde_json::Map::new()));
                services::carry_out(hub, run, (text("connection"), text("action")), sent)?
            }
            offered::FOLDERS => read(reading::folders(hub)?, t("Freigegebene Ordner gelesen").to_owned()),
            offered::LIST_FILES | offered::SEARCH_FILES | offered::READ_FILE => {
                let folder = text("folder");
                let asked = [text("pattern"), text("path")].concat();
                let brought = folders().read(hub, name, folder, &asked)?;
                read(brought, tf("In „{}“ gelesen", &[folder]))
            }
            offered::SEARCH_TALK => read(
                reading::talk(hub, run, text("text"))?,
                t("Im Verlauf gesucht").to_owned(),
            ),
            offered::REMEMBER => remember(hub, run, text("text"))?,
            offered::GIVE_WORK => {
                let agent = Some(text("agent")).filter(|agent| !agent.is_empty());
                work::give(hub, run, (text("project"), agent), (text("text"), &list("attachments")))?
            }
            offered::CONTINUE_WORK => work::go_on(hub, run, text("thread"), (text("text"), &list("attachments")))?,
            offered::DRAFTS => read(drafts::told(hub)?, t("Entwürfe gelesen").to_owned()),
            offered::WRITE_MAIL => drafts::mail(hub, run, arguments)?,
            offered::WRITE_ENTRY => drafts::entry(hub, run, arguments)?,
            offered::CHANGE_DRAFT => drafts::rewrite(hub, run, arguments)?,
            offered::WRITE_REPLY => mac::reply(hub, run, [text("app"), text("chat"), text("text")])?,
            offered::READ_MAC => mac::read(hub, &arguments["query"])?,
            offered::CHANGE_CALENDAR => mac::change(hub, run, &arguments["change"])?,
            offered::REMIND => plans::remind(hub, run, arguments)?,
            offered::PROPOSE_REPORT => plans::propose(hub, run, arguments)?,
            _ => return Err(Refused::from("There is no such tool.")),
        })
    }

    /// What the tool `name` brought, with the picture beside its text.
    fn bring(&self, hub: &Hub, name: &str, arguments: &Value) -> Result<(Answer, Option<Part>), Refused> {
        if name != offered::READ_ATTACHMENT {
            return Ok((self.carry_out(hub, name, arguments)?, None));
        }
        let id = arguments["id"].as_str().unwrap_or_default();
        attached::read(hub, &self.run, id, arguments["from"].as_u64().unwrap_or_default())
    }
}

fn remember(hub: &Hub, run: &Run, text: &str) -> Result<Answer, Refused> {
    let noted = during(hub, run, |kept| {
        let said = kept.history.last_input();
        let marks = kept.history.marks();
        let noted = (kept.memory).propose(text, said.as_ref().map(|said| said.text.as_str()), marks, now());
        if let Ok(note) = &noted {
            let entry = Said::Noted {
                note: note.id.clone(),
                text: note.text.clone(),
                proposed: note.proposed,
            };
            kept.history.add(entry, now())?;
        }
        Ok(noted)
    })?;
    let note = noted.map_err(|why| super::memory::unkept(&why))?;
    super::tell(hub, &Event::MemoryChanged {});
    let text = if note.proposed {
        "It is proposed to the user, as you read what strangers wrote; it counts once they take it over."
    } else {
        "Noted."
    };
    Ok(Answer {
        text: text.to_owned(),
        marks: Marks::default(),
        step: None,
    })
}

impl Toolbox for CentralTools {
    fn names(&self) -> Vec<&'static str> {
        offered::ALL.iter().map(|tool| tool.name).collect()
    }

    fn known(&self) -> &str {
        ""
    }

    fn listed(&self) -> Vec<Value> {
        offered::ALL.iter().map(offered::Tool::listed).collect()
    }

    fn call(&self, name: &str, arguments: &Value) -> Outcome {
        let Some(hub) = self.hub.upgrade() else {
            return Outcome::failed("The server ends.");
        };
        let Some(tool) = find(name) else {
            return Outcome::failed(format!("There is no tool `{name}`."));
        };
        if let Some(why) = tool.misfit(arguments) {
            return Outcome::failed(why);
        }
        let done = self.bring(&hub, name, arguments);
        let noted = during(&hub, &self.run, |kept| {
            let entry = match &done {
                Ok((answer, _)) => {
                    kept.history.mark(answer.marks)?;
                    answer.step.clone().map(|text| Said::Step { text, failed: false })
                }
                Err(Refused {
                    barred: Some((text, page)),
                    ..
                }) => Some(Said::Barred {
                    text: text.clone(),
                    page: *page,
                }),
                Err(_) => Some(Said::Step {
                    text: failure(name).to_owned(),
                    failed: true,
                }),
            };
            if let Some(entry) = entry {
                kept.history.add(entry, now())?;
            }
            Ok(())
        });
        match (done, noted) {
            (_, Err(halt)) => Outcome::failed(Refused::from(halt).why),
            (Ok((answer, picture)), Ok(())) => {
                let mut outcome = Outcome::text(start(&answer.text, ANSWER));
                outcome.parts.extend(picture);
                outcome
            }
            (Err(refused), Ok(())) => Outcome::failed(start(&refused.why, ANSWER)),
        }
    }
}

/// The line about a call that brought nothing.
fn failure(name: &str) -> &'static str {
    match name {
        offered::GIVE_WORK | offered::CONTINUE_WORK => t("Ein Auftrag kam nicht zustande"),
        offered::USE_CONNECTOR | offered::FIND_ACTIONS => t("Ein verbundener Dienst ließ sich nicht lesen"),
        offered::REMEMBER => t("Eine Notiz kam nicht zustande"),
        offered::READ_ATTACHMENT => t("Ein Anhang ließ sich nicht lesen"),
        offered::WRITE_MAIL | offered::WRITE_ENTRY | offered::WRITE_REPLY | offered::CHANGE_DRAFT => {
            t("Ein Entwurf kam nicht zustande")
        }
        offered::REMIND => t("Eine Erinnerung kam nicht zustande"),
        offered::PROPOSE_REPORT => t("Ein Vorschlag kam nicht zustande"),
        offered::CHANGE_CALENDAR => t("Eine Änderung im Kalender kam nicht zustande"),
        _ => t("Etwas ließ sich nicht lesen"),
    }
}
