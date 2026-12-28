//! What an agent reads and shows the user.

use super::{Group, Kind, PATH, THREAD, Tool, WORKSPACE, needs, takes, tool};

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "workspaces",
        Group::Read,
        "List the open workspaces with their agent threads, terminals and work orders, each with its id and state, and \
         what waits for the user. Start here for the ids the other tools take.",
        &[],
    ),
    tool(
        "read_thread",
        Group::Read,
        "Read an agent thread, open or from `past_threads`: its state, what it asks the user and its latest messages.",
        &[
            THREAD,
            takes(
                "messages",
                Kind::Number,
                "How many of the latest messages; 20 by default, at most 200.",
            ),
            takes(
                "workspace",
                Kind::Text,
                "For a thread of `past_threads`: the workspace it was in; your own by default.",
            ),
        ],
    ),
    tool(
        "wait_for_threads",
        Group::Read,
        "Wait until every named thread is done or one needs the user, then say where each stands. Use it instead of \
         reading threads again and again.",
        &[
            needs("threads", Kind::Texts, "The threads' ids."),
            takes(
                "seconds",
                Kind::Number,
                "How long at most; 600 by default, at most 3600.",
            ),
        ],
    ),
    tool(
        "thread_changes",
        Group::Read,
        "List the files an agent thread changed, by its checkpoints, or with `file` the diff of one of them.",
        &[
            THREAD,
            takes("file", Kind::Text, "The file's path in the project."),
            takes(
                "checkpoint",
                Kind::Text,
                "The checkpoint's id, since which the diff counts; the thread's first by default.",
            ),
        ],
    ),
    tool(
        "past_threads",
        Group::Read,
        "List earlier agent threads of the project that are no longer open, newest first, or search them for a text, to \
         learn what was tried and decided before. Only Claude's can be searched and read.",
        &[
            takes("query", Kind::Text, "A text the user or the agent wrote."),
            takes("limit", Kind::Number, "How many at most; 20 by default, at most 100."),
            WORKSPACE,
        ],
    ),
    tool(
        "read_terminal",
        Group::Read,
        "Read the last lines of a terminal.",
        &[needs("terminal", Kind::Text, "The terminal's id from `workspaces`.")],
    ),
    tool(
        "ci_status",
        Group::Read,
        "List the CI runs of the branch with their jobs.",
        &[WORKSPACE],
    ),
    tool(
        "ci_log",
        Group::Read,
        "Read the end of a CI job's log.",
        &[needs("job", Kind::Text, "The job's id from `ci_status`."), WORKSPACE],
    ),
    tool(
        "read_order",
        Group::Read,
        "Read a work order of the Software Factory: its stage, checks and changed files.",
        &[needs("order", Kind::Text, "The order's id from `workspaces`.")],
    ),
    tool(
        "order_diff",
        Group::Read,
        "Read what a work order changed in one of the files `read_order` lists.",
        &[
            needs("order", Kind::Text, "The order's id from `workspaces`."),
            needs("file", Kind::Text, "The file's path in the project."),
        ],
    ),
    tool(
        "automations",
        Group::Read,
        "List what the server runs by a schedule, each with its next and last run and the runs that wait for the user.",
        &[WORKSPACE],
    ),
    tool(
        "usage",
        Group::Read,
        "Say how much of their plans the coding agents used and when that resets, as far as it is known, to choose an \
         agent for a longer task.",
        &[],
    ),
    tool(
        "notify_user",
        Group::Notify,
        "Show the user a short notification, when something they wait for happened or you need them. Your answer needs \
         none: the app tells them when you finish.",
        &[needs(
            "text",
            Kind::Text,
            "One or two sentences, at most 300 characters.",
        )],
    ),
    tool(
        "show_file",
        Group::Show,
        "Open a file in the user's editor, at a line if you name one. Only when the user should look at it.",
        &[PATH, takes("line", Kind::Number, "The line to show, from 1.")],
    ),
    tool(
        "show_changes",
        Group::Show,
        "Show the user the uncommitted changes of a file as a diff.",
        &[PATH],
    ),
    tool(
        "editor_state",
        Group::Show,
        "See what the user has open in the editor: the files, which are unsaved, and in the one in front the caret's \
         line and the selected text. Use it when they speak of this file or the selection.",
        &[],
    ),
];
