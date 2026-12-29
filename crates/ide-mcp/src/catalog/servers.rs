//! The other servers the user connected with this one, which have projects, agents and services of their own.

use super::{Group, Kind, Tool, needs, takes, tool};

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "servers",
        Group::Read,
        "List the user's other servers with their projects and what they let this one do there, and how the work you gave \
         them stands.",
        &[takes(
            "work",
            Kind::Text,
            "Only how this work stands, by its id from `work_on_server`.",
        )],
    ),
    tool(
        "work_on_server",
        Group::Agents,
        "Have another server of the user's do something in one of its projects: `agent` starts a thread there, `continue` \
         goes on with one you started, and without either it becomes a work order. The user has to allow each text on that \
         server first. You learn only whether it waits, runs or is done, never what was said there. Returns an id for \
         `servers`; never repeat work whose state is unclear.",
        &[
            needs("server", Kind::Text, "The server's id from `servers`."),
            needs(
                "text",
                Kind::Text,
                "The whole task; for a work order its first line is the title.",
            ),
            takes(
                "project",
                Kind::Text,
                "The project's id from `servers`; not with `continue`.",
            ),
            takes(
                "agent",
                Kind::Text,
                "The agent of a new thread, one of the project's from `servers`.",
            ),
            takes(
                "continue",
                Kind::Text,
                "The id of earlier work of a thread to go on with.",
            ),
        ],
    ),
];
