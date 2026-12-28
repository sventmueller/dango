//! The project's tests and the debugger.

use super::{Argument, Group, Kind, PATH, Tool, needs, takes, tool};

const TEST: Argument = takes(
    "test",
    Kind::Text,
    "A test by its whole name, its last part, or any part no other test is called by.",
);
const FILE: Argument = takes("path", Kind::Text, "Only the tests in this file.");
const FAILED: Argument = takes("failed", Kind::Flag, "Only the tests that failed in their last run.");
const SESSION: Argument = takes(
    "session",
    Kind::Number,
    "The session's number from `debug_state`; your newest by default.",
);
const THREAD: Argument = takes(
    "thread",
    Kind::Number,
    "The thread's number; the one that stopped by default.",
);
const FRAME: Argument = takes(
    "frame",
    Kind::Number,
    "The frame's place in the call stack; 0, the innermost, by default.",
);
const DEPTH: Argument = takes(
    "depth",
    Kind::Number,
    "How many levels of what values hold; 1 by default, at most 3.",
);

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "tests",
        Group::Running,
        "List the project's tests with their file, line and last result, as the user's Tests panel shows them. Runs \
         nothing.",
        &[TEST, FILE, FAILED],
    ),
    tool(
        "run_tests",
        Group::Running,
        "Run the project's tests in the user's Tests panel, all of them if you name none, and get the counts with each \
         failure's message and place. They run in the project's folder on the saved files.",
        &[
            TEST,
            FILE,
            FAILED,
            takes(
                "seconds",
                Kind::Number,
                "How long to wait for the end; 300 by default, at most 600. The tests go on afterwards.",
            ),
        ],
    ),
    tool("stop_tests", Group::Running, "Stop the tests you started.", &[]),
    tool(
        "debug_start",
        Group::Running,
        "Start the debugger with one of a launch configuration, a test or a program, and get where it stopped with the \
         call stack and variables, or how it ended. Set breakpoints first. The user sees the session.",
        &[
            takes(
                "configuration",
                Kind::Text,
                "The name of a launch configuration from `debug_state`.",
            ),
            takes("test", Kind::Text, "The name of one test, as `tests` lists it."),
            takes(
                "program",
                Kind::Text,
                "The source file of a program, absolute or from your working folder.",
            ),
            takes(
                "path",
                Kind::Text,
                "The file of the test, where several tests share the name.",
            ),
            takes(
                "seconds",
                Kind::Number,
                "How long to wait for the program to stop, its build included; 120 by default, at most 600.",
            ),
        ],
    ),
    tool(
        "debug_state",
        Group::Running,
        "Show the debug sessions, breakpoints and launch configurations of the project, and of one session the call \
         stack, variables and end of the console. You may read the user's sessions too.",
        &[SESSION, THREAD, FRAME, DEPTH],
    ),
    tool(
        "debug_breakpoint",
        Group::Running,
        "Set a breakpoint, or remove one an agent set. The user's own breakpoints stay as they are.",
        &[
            needs("action", Kind::OneOf(&["set", "remove"]), "What to do."),
            PATH,
            needs("line", Kind::Number, "The line, from 1."),
            takes("condition", Kind::Text, "Stop only where this expression is true."),
            takes(
                "hits",
                Kind::Text,
                "Stop only after so many hits, such as 5, as the debug adapter writes it.",
            ),
            takes(
                "log",
                Kind::Text,
                "Write this to the console instead of stopping; {expressions} are filled in.",
            ),
        ],
    ),
    tool(
        "debug_step",
        Group::Running,
        "Let a session you started go on, and get where it stops next or how it ended.",
        &[
            needs(
                "action",
                Kind::OneOf(&["continue", "over", "into", "out", "pause"]),
                "How far: to the next breakpoint, over the line, into its call, out of the function, or stop it now.",
            ),
            SESSION,
            THREAD,
            takes(
                "seconds",
                Kind::Number,
                "How long to wait for it to stop; 30 by default, at most 600. It runs on afterwards.",
            ),
        ],
    ),
    tool(
        "debug_evaluate",
        Group::Running,
        "Evaluate an expression in a frame of a stopped session you started. It can change the program's state.",
        &[
            needs("expression", Kind::Text, "The expression, in the program's language."),
            SESSION,
            THREAD,
            FRAME,
            DEPTH,
        ],
    ),
    tool(
        "debug_stop",
        Group::Running,
        "End a debug session you started, and its program.",
        &[SESSION],
    ),
];
