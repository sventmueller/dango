//! The agent's browser.

use super::{ELEMENT, Group, Kind, Tool, needs, takes, tool};

pub(super) const TOOLS: &[Tool] = &[
    tool(
        "browser_open",
        Group::Browser,
        "Open a page in your own browser tab, which the user can watch. It shares no logins with the user's tabs. The \
         user is asked once for each site beyond this Mac.",
        &[needs("url", Kind::Text, "The address, such as http://localhost:5173.")],
    ),
    tool(
        "browser_navigate",
        Group::Browser,
        "Go back or forward in the tab's history, or load the page again.",
        &[needs(
            "action",
            Kind::OneOf(&["back", "forward", "reload"]),
            "Where to.",
        )],
    ),
    tool(
        "browser_tabs",
        Group::Browser,
        "List your browser tabs and the files your browser keeps, or open, select or close a tab. The other browser \
         tools use the selected tab. A window a page opens becomes a tab of yours, but is not selected.",
        &[
            needs(
                "action",
                Kind::OneOf(&["list", "new", "select", "close"]),
                "What to do.",
            ),
            takes(
                "tab",
                Kind::Number,
                "The tab's number, for `select` and `close`; the selected one by default.",
            ),
            takes("url", Kind::Text, "The address a new tab opens."),
        ],
    ),
    tool(
        "browser_read",
        Group::Browser,
        "Read the page: its text and the elements you can use, each with an id for the other browser tools.",
        &[
            takes(
                "element",
                Kind::Text,
                "Read only what is in this element of the last `browser_read`.",
            ),
            takes("find", Kind::Text, "Read only the lines with this text."),
        ],
    ),
    tool(
        "browser_click",
        Group::Browser,
        "Click an element of the page.",
        &[
            ELEMENT,
            takes(
                "button",
                Kind::OneOf(&["left", "middle", "right"]),
                "The mouse button; left by default.",
            ),
            takes("double", Kind::Flag, "Click twice."),
            takes(
                "modifiers",
                Kind::Texts,
                "The keys held meanwhile: Shift, Control, Alt or Meta.",
            ),
        ],
    ),
    tool(
        "browser_hover",
        Group::Browser,
        "Move the mouse over an element, for menus and hints that show then.",
        &[ELEMENT],
    ),
    tool(
        "browser_drag",
        Group::Browser,
        "Drag one element onto another.",
        &[
            ELEMENT,
            needs("onto", Kind::Text, "The id of the element to drop it on."),
        ],
    ),
    tool(
        "browser_type",
        Group::Browser,
        "Fill a field of the page, replacing what it holds, or choose the option of a list.",
        &[
            ELEMENT,
            needs("text", Kind::Text, "The text."),
            takes("submit", Kind::Flag, "Submit its form afterwards."),
        ],
    ),
    tool(
        "browser_fill_form",
        Group::Browser,
        "Fill several fields at once.",
        &[needs(
            "fields",
            Kind::Fields,
            "Each field's id and its text: the option of a list, true or false for a checkbox, true for a radio button.",
        )],
    ),
    tool(
        "browser_press_key",
        Group::Browser,
        "Press a key or a combination in the page. The clipboard is not available.",
        &[
            needs(
                "key",
                Kind::Text,
                "Such as Enter, Escape, ArrowDown, a or Control+Shift+K.",
            ),
            takes(
                "element",
                Kind::Text,
                "The element to press it in; where the focus is by default.",
            ),
        ],
    ),
    tool(
        "browser_mouse",
        Group::Browser,
        "Use the mouse at a point of the visible part of the page, for a canvas or a map; elements are better used by \
         their ids.",
        &[
            needs(
                "action",
                Kind::OneOf(&["move", "click", "double", "down", "up", "wheel"]),
                "What to do.",
            ),
            needs("x", Kind::Number, "Pixels of the page from its visible left edge."),
            needs("y", Kind::Number, "Pixels of the page from its visible top edge."),
            takes(
                "right",
                Kind::Signed,
                "How far `wheel` scrolls to the right, in pixels.",
            ),
            takes("down", Kind::Signed, "How far `wheel` scrolls down, in pixels."),
        ],
    ),
    tool(
        "browser_scroll",
        Group::Browser,
        "Scroll the page by about a screen.",
        &[needs("direction", Kind::OneOf(&["up", "down"]), "Where to.")],
    ),
    tool(
        "browser_wait",
        Group::Browser,
        "Wait until the page shows or no longer shows a text, or for some seconds.",
        &[
            takes("text", Kind::Text, "The text to appear."),
            takes("gone", Kind::Text, "The text to disappear."),
            takes(
                "seconds",
                Kind::Number,
                "How long at most, up to 120; 30 by default. Without a text exactly.",
            ),
        ],
    ),
    tool(
        "browser_dialog",
        Group::Browser,
        "Choose how the selected tab answers the page's confirm and prompt questions from now on. It cancels them by \
         default.",
        &[
            needs("action", Kind::OneOf(&["ok", "cancel"]), "The button to press."),
            takes(
                "text",
                Kind::Text,
                "What a prompt gets with ok; its own suggestion by default.",
            ),
        ],
    ),
    tool(
        "browser_upload",
        Group::Browser,
        "Give files to a file field of the page or to a button that asks for files. Only files of your project or your \
         browser's own folder. The user is asked each time for a site beyond this Mac.",
        &[
            ELEMENT,
            needs("paths", Kind::Texts, "The files, absolute or from your working folder."),
        ],
    ),
    tool(
        "browser_screenshot",
        Group::Browser,
        "Take a picture of the visible part of the page, to check how it looks or to prove that it works.",
        &[
            takes("full_page", Kind::Flag, "Take the whole page."),
            takes(
                "element",
                Kind::Text,
                "Take only this element of the last `browser_read`.",
            ),
            takes(
                "save",
                Kind::Flag,
                "Also keep it as a PNG in your browser's folder and name its path.",
            ),
        ],
    ),
    tool(
        "browser_pdf",
        Group::Browser,
        "Save the page as a PDF in your browser's folder, which is deleted once your last tab closes.",
        &[],
    ),
    tool(
        "browser_console",
        Group::Browser,
        "List the errors and messages the page wrote to its console since it loaded.",
        &[],
    ),
    tool(
        "browser_evaluate",
        Group::Browser,
        "Run JavaScript in the page and get its result as JSON.",
        &[
            needs(
                "script",
                Kind::Text,
                "An expression, or statements with a return; await works. The element is there as `element`.",
            ),
            takes(
                "element",
                Kind::Text,
                "The element it is about. The script then runs beside the page and does not see its variables.",
            ),
        ],
    ),
    tool(
        "browser_network",
        Group::Browser,
        "List the requests of the page since it loaded, or show one of its fetch and XHR requests with headers and \
         bodies.",
        &[
            takes("filter", Kind::Text, "Only requests whose address holds this."),
            takes("request", Kind::Text, "The number of the request to show whole."),
        ],
    ),
    tool(
        "browser_mock",
        Group::Browser,
        "Have fetch and XHR requests of the selected tab answered without the server, or fail. Holds until cleared, \
         also for the next pages.",
        &[
            needs("action", Kind::OneOf(&["add", "list", "clear"]), "What to do."),
            takes(
                "url",
                Kind::Text,
                "Part of the address, or the whole with * for any text.",
            ),
            takes("method", Kind::Text, "Only this method, such as POST."),
            takes("status", Kind::Number, "The status answered; 200 by default."),
            takes(
                "content_type",
                Kind::Text,
                "The type of the body; application/json by default.",
            ),
            takes("body", Kind::Text, "The body answered."),
            takes("block", Kind::Flag, "Let the request fail instead."),
        ],
    ),
    tool(
        "browser_emulate",
        Group::Browser,
        "Show the page as on another device. What you leave out stays as it is.",
        &[
            takes("reset", Kind::Flag, "Give everything back first."),
            takes("width", Kind::Number, "The width in pixels, together with `height`."),
            takes("height", Kind::Number, "The height in pixels."),
            takes(
                "scheme",
                Kind::OneOf(&["dark", "light"]),
                "The colors the page is asked for.",
            ),
            takes(
                "media",
                Kind::OneOf(&["print", "screen"]),
                "The medium the page is styled for.",
            ),
            takes(
                "mobile",
                Kind::Flag,
                "Name itself an iPhone's browser. Touch is not emulated.",
            ),
            takes("user_agent", Kind::Text, "The name of the browser instead."),
        ],
    ),
    tool(
        "browser_storage",
        Group::Browser,
        "List, set, delete or clear the cookies or the storage of the page's own site.",
        &[
            needs("kind", Kind::OneOf(&["cookies", "local", "session"]), "Which storage."),
            needs(
                "action",
                Kind::OneOf(&["list", "set", "delete", "clear"]),
                "What to do.",
            ),
            takes("name", Kind::Text, "The entry; needed for `set` and `delete`."),
            takes("value", Kind::Text, "Its value for `set`."),
        ],
    ),
    tool(
        "browser_highlight",
        Group::Browser,
        "Mark an element with a note for the user who watches, or take the mark away.",
        &[
            takes("element", Kind::Text, "The element; without one the mark goes."),
            takes("text", Kind::Text, "The note."),
        ],
    ),
];
