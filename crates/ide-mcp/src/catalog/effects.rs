//! What the user is asked about every time.

use super::{Argument, Group, Kind, Tool, WORKSPACE, needs, takes, tool};

const TERMINAL: Argument = needs("terminal", Kind::Text, "The terminal's id from `workspaces`.");
const AUTOMATION: Argument = needs("id", Kind::Text, "Its id from `automations`.");

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "run_in_terminal",
        Group::Effects,
        "Open a terminal the user sees and run a command in it, such as a development server that should outlive your \
         turn. The user is asked each time; use your own shell for everything else.",
        &[needs("command", Kind::Text, "The command line."), WORKSPACE],
    ),
    tool(
        "type_in_terminal",
        Group::Effects,
        "Type a text or press keys in a terminal the user sees, such as an answer to a program that waits there. Not \
         for coding agents or passwords, which are the user's. The user is asked each time.",
        &[
            TERMINAL,
            takes("text", Kind::Text, "The text, which may have several lines."),
            takes("enter", Kind::Flag, "Press Enter after the text; true by default."),
            takes(
                "keys",
                Kind::Texts,
                "Instead of a text: up, down, left, right, enter, escape, tab, back_tab, new_line, or ctrl_c alone.",
            ),
        ],
    ),
    tool(
        "close_terminal",
        Group::Effects,
        "Close a terminal and end what runs in it. The user is asked each time.",
        &[TERMINAL],
    ),
    tool(
        "open_workspace",
        Group::Effects,
        "Put a folder on the list of workspaces, such as a new worktree, so that threads and terminals can open there. \
         Only a folder the user already trusts, as it lies in a trusted one. The user is asked each time.",
        &[
            needs("folder", Kind::Text, "The folder's absolute path."),
            takes("name", Kind::Text, "Its name in the list; the folder's by default."),
        ],
    ),
    tool(
        "commit",
        Group::Effects,
        "Commit every change of the workspace after a check for secrets. The user is asked each time.",
        &[needs("message", Kind::Text, "The commit message."), WORKSPACE],
    ),
    tool(
        "push",
        Group::Effects,
        "Push the branch. The user is asked each time.",
        &[WORKSPACE],
    ),
    tool(
        "rerun_ci",
        Group::Effects,
        "Run the failed jobs of a CI run again. The user is asked each time.",
        &[needs("run", Kind::Text, "The run's id from `ci_status`."), WORKSPACE],
    ),
    tool(
        "steer_order",
        Group::Effects,
        "Steer a work order of the Software Factory: comment on its plan, send its result back to the builder, answer \
         one of its questions, go on after a pause, resume after a failure, or abort it. Approving and accepting stay \
         with the user, who is asked each time.",
        &[
            needs("order", Kind::Text, "The order's id from `workspaces`."),
            needs(
                "act",
                Kind::OneOf(&["comment", "send_back", "answer", "continue", "resume", "abort"]),
                "What to do.",
            ),
            takes("text", Kind::Text, "The words, for comment, send_back and answer."),
            takes(
                "request",
                Kind::Text,
                "The question's id from `read_order`, for answer.",
            ),
        ],
    ),
    tool(
        "set_automation",
        Group::Effects,
        "Have the server run a script, a prompt or an order of the Software Factory by a schedule, in the server's \
         time, or change an automation by its id, keeping what you leave out. The user is asked each time.",
        &[
            takes("id", Kind::Text, "The one to change, from `automations`."),
            takes("name", Kind::Text, "Its name; a new one needs it."),
            takes("script", Kind::Text, "What `sh` runs in the project."),
            takes(
                "prompt",
                Kind::Text,
                "Instead of a script: the whole task for an agent, which has the project's programs and connected services like any thread.",
            ),
            takes("agent", Kind::Text, "The agent for the prompt, from `workspaces`."),
            takes(
                "mode",
                Kind::Text,
                "The permission mode it works in, no freer than yours; the closest to yours by default.",
            ),
            takes(
                "order",
                Kind::Text,
                "Instead of either: the goal of an order that ends with checks and the user's acceptance.",
            ),
            takes("criteria", Kind::Text, "What the order must meet, one per line."),
            takes(
                "full",
                Kind::Flag,
                "Give the order a planner and a reviewer; false by default.",
            ),
            takes(
                "issues",
                Kind::Number,
                "Instead of a text: how many issues a maintainer released one run takes at most, 1 to 20.",
            ),
            takes("every_minutes", Kind::Number, "Runs it this often, or"),
            takes("at", Kind::Text, "at a time of day such as 07:30, and then"),
            takes(
                "days",
                Kind::Texts,
                "only on these days: mon, tue, wed, thu, fri, sat, sun; or",
            ),
            takes("day_of_month", Kind::Number, "once a month on this day; or"),
            takes("date", Kind::Text, "a single time on this day, such as 2026-12-31."),
            takes(
                "most_minutes",
                Kind::Number,
                "How long a run may take; 720 by default, which is the most.",
            ),
            takes("on", Kind::Flag, "Whether it runs by its schedule; true for a new one."),
            WORKSPACE,
        ],
    ),
    tool(
        "run_automation",
        Group::Effects,
        "Run an automation now. The user is asked each time.",
        &[AUTOMATION, WORKSPACE],
    ),
    tool(
        "remove_automation",
        Group::Effects,
        "Remove an automation. The user is asked each time.",
        &[AUTOMATION, WORKSPACE],
    ),
];
