//! Agents that lead agents, and the orders of the Software Factory.

use super::{Group, Kind, THREAD, Tool, WORKSPACE, needs, tool};

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "start_thread",
        Group::Agents,
        "Start another coding agent on a task in a thread of its own, which the user sees beside yours. It knows \
         nothing of your conversation, so the prompt must stand on its own. Returns the thread's id; follow it with \
         `wait_for_threads`. At most three run at once, and an agent started this way cannot start others.",
        &[
            needs(
                "agent",
                Kind::Text,
                "The agent's id from `workspaces`, such as claude or codex.",
            ),
            needs("prompt", Kind::Text, "The whole task."),
            WORKSPACE,
        ],
    ),
    tool(
        "send_prompt",
        Group::Agents,
        "Send a message to a thread you started; it queues while the agent works.",
        &[THREAD, needs("text", Kind::Text, "The message.")],
    ),
    tool(
        "stop_thread",
        Group::Agents,
        "Stop the turn of a thread you started.",
        &[THREAD],
    ),
    tool(
        "close_thread",
        Group::Agents,
        "Close a thread you started, once you have what you need of it; it ends what still runs there.",
        &[THREAD],
    ),
    tool(
        "hand_over",
        Group::Agents,
        "Hand your own task to another agent, when the user asks for it. The app opens a thread for it with your \
         conversation and your summary; stop working on the task afterwards.",
        &[
            needs("agent", Kind::Text, "The agent's id from `workspaces`."),
            needs(
                "summary",
                Kind::Text,
                "What the goal is, what is done, what was tried without success, and what comes next.",
            ),
        ],
    ),
    tool(
        "new_order",
        Group::Agents,
        "Put a work order into the Software Factory, which plans, builds and checks it in a worktree of its own; the \
         user accepts the result.",
        &[
            needs(
                "text",
                Kind::Text,
                "What it should achieve and how to tell; the first line is its title.",
            ),
            WORKSPACE,
        ],
    ),
];
