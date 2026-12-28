//! The `agent-browser` scenario: an agent uses every tool of its browser on a page of a server on this Mac: gestures,
//! keys, forms, dialogs, windows, files both ways, scripts, requests, another look, pictures and storage.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;

use ide_ui_browser::agent::{self as browser, Caller, Query, Who};
use ide_ui_browser::probe::{NAME_OF_THIS_MAC, click_in_agents_tab};
use objc2::MainThreadMarker;
use objc2_app_kit::NSOpenPanel;
use serde_json::{Value, json};

use super::agent::picture;
use super::agent_tools::steps::{self, Ids, Step, plain, step};
use super::agent_tools::{Stage, begin};
use super::{check, finish, give_up, give_up_saying, helpers};
use ide_ui_common::workspace_host::{AsWorkspace, Tabs};

const NAME: &str = "agent-browser";

/// The page writes what happens to it into `out`.
const PAGE: &str = r#"<!doctype html><title>Lab</title>
<style>body{margin:0;padding-top:40px} canvas{position:absolute;left:0;top:0} #tip{display:none} #menu:hover + #tip{display:block}
@media (prefers-color-scheme: dark){body{background:#111;color:#eee}} .tall{height:3000px}</style>
<canvas width=60 height=30></canvas><h1>Lab</h1><p id=out>nothing yet</p>
<button id=menu>Menu</button><div id=tip>Hint</div>
<button id=twice>Twice</button><button id=side>Side</button><button id=ask>Ask</button><button id=open>Window</button><button id=load>Load</button><button id=late>Late</button>
<button id=card draggable=true>Card</button><button id=bin>Bin</button>
<label>Name <input id=name></label><label><input type=checkbox id=agree> Agree</label>
<label>Color <select id=color><option>red</option><option>blue</option></select></label>
<label>File <input type=file id=file></label>
<a href="/report.csv" download>Report</a> <a href="/second">Second</a><div class=tall></div>
<script>
const at = (id) => document.getElementById(id), say = (text) => { at('out').textContent = text; };
document.querySelector('canvas').onclick = (event) => say(`canvas ${event.clientX} ${event.clientY}`);
at('menu').onmouseenter = () => say('hovered');
at('twice').ondblclick = () => say('twice');
at('side').oncontextmenu = (event) => { event.preventDefault(); say(`side ${event.shiftKey}`); };
at('ask').onclick = () => say(`${confirm('Sure?')} ${prompt('Name?')}`);
at('open').onclick = () => { window.name = 'lab'; window.open('/window'); };
at('load').onclick = async () => say(await (await fetch('/api/stock', { method: 'POST', body: 'what=tea' })).text());
at('late').onclick = () => setTimeout(() => say('late at last'), 700);
at('card').ondragstart = (event) => event.dataTransfer.setData('text/plain', 'card');
at('bin').ondragover = (event) => event.preventDefault();
at('bin').ondrop = (event) => say(`dropped ${event.dataTransfer.getData('text/plain')}`);
at('file').onchange = async (event) => say(`file ${event.target.files[0].name} ${await event.target.files[0].text()}`);
document.addEventListener('keydown', (event) => { if (event.ctrlKey && event.key.toLowerCase() === 'k') say('chord'); });
localStorage.setItem('kept', 'tea');
</script>"#;

fn serve() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // WebKit may open a connection ahead and send nothing on it, which must not hold up the page.
            std::thread::spawn(move || give(stream));
        }
    });
    Ok(port)
}

fn give(mut stream: TcpStream) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let asked = lines.next().transpose()?.unwrap_or_default();
    while lines.next().transpose()?.is_some_and(|line| !line.is_empty()) {}
    let (kind, body) = match asked.split(' ').nth(1).unwrap_or_default() {
        "/api/stock" => ("application/json", r#"{"tea":3}"#),
        "/report.csv" => ("text/csv", "tea;3\n"),
        "/second" => ("text/html", "<title>Second</title><h1>Second page</h1>"),
        "/window" => (
            "text/html",
            "<title>Window</title><h1>Window</h1><script>opener.document.getElementById('out').textContent = 'told by window';</script>",
        ),
        _ => ("text/html", PAGE),
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nSet-Cookie: seen=yes; HttpOnly\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Uses `tool` on the element `name` with `more` arguments.
fn on(says: &'static str, tool: &'static str, name: &'static str, more: Value) -> Step {
    let arguments = move |ids: &Ids| {
        let mut arguments = more.clone();
        arguments["element"] = ids.get(name).cloned().unwrap_or_default().into();
        arguments
    };
    step(says, tool, arguments, &[])
}

/// The page says `expected` in `out`.
fn out(says: &'static str, expected: &'static str) -> Step {
    let script = json!({"script": "document.getElementById('out').textContent"});
    step(says, "browser_evaluate", move |_| script.clone(), &[expected])
}

fn gestures() -> Vec<Step> {
    vec![
        on("it hovers", "browser_hover", "Menu", json!({})),
        out("the page hears the hover", "hovered"),
        plain(
            "the page's look follows the hover",
            "browser_read",
            json!({"find": "Hint"}),
            &["Hint"],
        ),
        plain("it reads the page again", "browser_read", json!({}), &["Menu"]),
        on("it clicks twice", "browser_click", "Twice", json!({"double": true})),
        out("the page hears both clicks", "twice"),
        on(
            "it clicks the other button",
            "browser_click",
            "Side",
            json!({"button": "right", "modifiers": ["Shift"]}),
        ),
        out("the page hears the button and the key", "side true"),
        step(
            "it drags",
            "browser_drag",
            |ids| json!({"element": ids.get("Card"), "onto": ids.get("Bin")}),
            &[],
        ),
        out("the page takes what is dropped", "dropped card"),
        plain("it presses keys", "browser_press_key", json!({"key": "Control+K"}), &[]),
        out("the page hears the keys", "chord"),
        plain(
            "it clicks a point",
            "browser_mouse",
            json!({"action": "click", "x": 12, "y": 9}),
            &[],
        ),
        out("the canvas hears where", "canvas 12 9"),
    ]
}

fn forms() -> Vec<Step> {
    vec![
        step(
            "it fills a form",
            "browser_fill_form",
            |ids| {
                json!({"fields": [
                    {"element": ids.get("Name"), "text": "Ada"},
                    {"element": ids.get("Agree"), "text": "true"},
                    {"element": ids.get("Color"), "text": "blue"},
                ]})
            },
            &[],
        ),
        plain(
            "every field holds its value",
            "browser_evaluate",
            json!({"script": "[at('name').value, at('agree').checked, at('color').value].join()"}),
            &["Ada,true,blue"],
        ),
        on("a question is cancelled", "browser_click", "Ask", json!({})),
        out("the page hears Cancel", "false null"),
        plain(
            "it picks another answer",
            "browser_dialog",
            json!({"action": "ok", "text": "Grace"}),
            &[],
        ),
        on("a question is answered", "browser_click", "Ask", json!({})),
        out("the page hears the answer", "true Grace"),
        on("it starts something slow", "browser_click", "Late", json!({})),
        plain(
            "it waits for a text",
            "browser_wait",
            json!({"text": "late at last", "seconds": 20}),
            &["Lab"],
        ),
        on(
            "it uploads a file of the project",
            "browser_upload",
            "File",
            json!({"paths": ["notes.txt"]}),
        ),
        plain(
            "the page gets the file",
            "browser_wait",
            json!({"text": "file notes.txt notes", "seconds": 20}),
            &[],
        ),
    ]
}

fn requests() -> Vec<Step> {
    vec![
        on("the page asks its server", "browser_click", "Load", json!({})),
        plain(
            "the answer shows",
            "browser_wait",
            json!({"text": "{\"tea\":3}", "seconds": 20}),
            &[],
        ),
        plain(
            "it lists the requests",
            "browser_network",
            json!({"filter": "stock"}),
            &["POST", "200", "/api/stock"],
        ),
        plain(
            "it answers in the server's place",
            "browser_mock",
            json!({"action": "add", "url": "/api/stock", "status": 200, "body": "mocked"}),
            &["/api/stock"],
        ),
        on("the page asks again", "browser_click", "Load", json!({})),
        plain(
            "the page gets the other answer",
            "browser_wait",
            json!({"text": "mocked", "seconds": 20}),
            &[],
        ),
        plain("it takes that back", "browser_mock", json!({"action": "clear"}), &[]),
        plain(
            "it sees cookies scripts cannot",
            "browser_storage",
            json!({"kind": "cookies", "action": "list"}),
            &["seen"],
        ),
        plain(
            "it sees the storage",
            "browser_storage",
            json!({"kind": "local", "action": "list"}),
            &["kept", "tea"],
        ),
        plain(
            "it sets an entry",
            "browser_storage",
            json!({"kind": "local", "action": "set", "name": "more", "value": "milk"}),
            &[],
        ),
        plain(
            "the page has the entry",
            "browser_evaluate",
            json!({"script": "localStorage.more"}),
            &["milk"],
        ),
    ]
}

fn looks() -> Vec<Step> {
    let size = json!({"script": "`${innerWidth} ${matchMedia('(prefers-color-scheme: dark)').matches}`"});
    vec![
        plain(
            "it takes another size and look",
            "browser_emulate",
            json!({"width": 390, "height": 700, "scheme": "dark"}),
            &[],
        ),
        plain("the page follows", "browser_evaluate", size, &["390 true"]),
        plain(
            "it takes a picture of the whole page",
            "browser_screenshot",
            json!({"full_page": true, "save": true}),
            &["image/", ".png"],
        ),
        plain(
            "the size stays",
            "browser_evaluate",
            json!({"script": "innerWidth"}),
            &["390"],
        ),
        on(
            "it takes a picture of an element",
            "browser_screenshot",
            "Color",
            json!({}),
        ),
        plain("it gives all back", "browser_emulate", json!({"reset": true}), &[]),
        plain("it saves a PDF", "browser_pdf", json!({}), &["page.pdf"]),
        on(
            "it marks an element",
            "browser_highlight",
            "Load",
            json!({"text": "Look here"}),
        ),
    ]
}

fn ways() -> Vec<Step> {
    vec![
        plain("the mark goes", "browser_highlight", json!({}), &[]),
        on("a page opens a window", "browser_click", "Window", json!({})),
        plain(
            "the window reaches its opener",
            "browser_wait",
            json!({"text": "told by window", "seconds": 20}),
            &[],
        ),
        plain(
            "the window is a tab",
            "browser_tabs",
            json!({"action": "list"}),
            &["Lab", "/window"],
        ),
        plain(
            "it selects the tab",
            "browser_tabs",
            json!({"action": "select", "tab": 2}),
            &["Window"],
        ),
        plain(
            "it closes the tab",
            "browser_tabs",
            json!({"action": "close", "tab": 2}),
            &[],
        ),
        plain(
            "the first tab is back",
            "browser_read",
            json!({"find": "Second"}),
            &["Second"],
        ),
        step(
            "it downloads",
            "browser_click",
            |ids| json!({"element": ids.get("Report")}),
            &[],
        ),
        plain("the file is kept", "browser_wait", json!({"seconds": 2}), &[]),
        plain(
            "the file is listed",
            "browser_tabs",
            json!({"action": "list"}),
            &["report.csv"],
        ),
        step(
            "it follows a link",
            "browser_click",
            |ids| json!({"element": ids.get("Second")}),
            &["Second"],
        ),
        plain("it goes back", "browser_navigate", json!({"action": "back"}), &["Lab"]),
        plain(
            "it goes forward",
            "browser_navigate",
            json!({"action": "forward"}),
            &["Second"],
        ),
        plain(
            "it loads again",
            "browser_navigate",
            json!({"action": "reload"}),
            &["Second"],
        ),
    ]
}

pub(crate) fn run() {
    begin(NAME, &[], |stage| {
        let port = match serve() {
            Ok(port) => port,
            Err(error) => return give_up_saying(NAME, "the page server starts", error.to_string()),
        };
        let url = json!({"url": format!("http://127.0.0.1:{port}/")});
        let first = vec![
            plain("it opens the page", "browser_open", url, &["Lab"]),
            plain("it reads the page", "browser_read", json!({}), &["nothing yet"]),
        ];
        let before = first
            .into_iter()
            .chain(gestures())
            .chain(forms())
            .chain(requests())
            .chain(looks());
        steps::take(stage, before.collect(), move |stage, ids| {
            shows(stage, move |stage| {
                chosen_by_user(stage, move |stage| {
                    steps::go_on(stage, ways(), ids, move |stage, _| from_afar(&stage, port));
                });
            });
        });
    });
}

/// Takes a picture of the tab with the mark in it.
fn shows(stage: Stage, then: impl FnOnce(Stage) + 'static) {
    let tab = helpers::window_of(&stage.root).and_then(|controller| {
        let workspace = controller.as_workspace();
        let tab = workspace.tab_with_key(&format!("agent-browser:{}", stage.thread))?;
        workspace.select_tab_by_id(tab);
        Some(tab)
    });
    check("the browser has a tab", tab.is_some(), "");
    helpers::when_drawn(stage.root.clone(), move |root| {
        if let Some(controller) = helpers::window_of(&root) {
            picture(&controller, NAME);
        }
        then(stage);
    });
}

/// The page's file field asks the user in the open panel where they click it themselves, with no call under way.
fn chosen_by_user(stage: Stage, then: impl FnOnce(Stage) + 'static) {
    let Some(controller) = helpers::window_of(&stage.root) else {
        return give_up(NAME, "the window is there for a click of the user");
    };
    let agents = Rc::clone(controller.context().browser().agents());
    let clicked = click_in_agents_tab(&agents, controller.as_workspace().id(), "file");
    let panel = move || {
        let sheet = controller.window()?.attachedSheet()?;
        sheet.downcast::<NSOpenPanel>().ok()
    };
    helpers::wait_for(panel, move |panel| {
        check(
            "a click of the user on a file field opens the open panel",
            clicked && panel.is_some(),
            "",
        );
        let Some(panel) = panel else { return then(stage) };
        let closing = panel.clone();
        // SAFETY: The panel's own Cancel action, sent without a sender.
        unsafe { panel.cancel(None) };
        helpers::wait_within(
            helpers::WAIT,
            move || !closing.isVisible(),
            move |closed| {
                check("Cancel closes it without a file", closed, "");
                then(stage);
            },
        );
    });
}

/// The pages of an agent on another machine reach the port that leads there and no other server of this Mac.
fn from_afar(stage: &Stage, port: u16) {
    let (Some(controller), Some(mtm), Ok(other)) = (helpers::window_of(&stage.root), MainThreadMarker::new(), serve())
    else {
        return give_up(NAME, "a second server starts");
    };
    let agents = Rc::clone(controller.context().browser().agents());
    let caller = Caller {
        who: Who {
            machine: Some("/another/machine".into()),
            workspace: controller.as_workspace().id(),
            agent: "afar".into(),
        },
        errand: "afar".into(),
        allow: Rc::new(|_, _, decide| decide(true)),
        ports: vec![port],
    };
    let url = format!("http://127.0.0.1:{port}/second");
    browser::open(&Rc::clone(&agents), mtm, &caller.clone(), (&url, false), move |page| {
        let title = page.map_or_else(|why| why.to_string(), |page| page.title);
        check(
            "an agent elsewhere sees its own machine's page",
            title == "Second",
            title,
        );
        let reach = |host: &str, port: u16| {
            format!("await fetch('http://{host}:{port}/', {{mode: 'no-cors'}}).then(() => 'reached', () => 'kept out')")
        };
        let script = format!(
            "return [{}, {}, {}, {}, typeof RTCPeerConnection].join()",
            reach("127.0.0.1", port),
            reach("127.0.0.1", other),
            reach(NAME_OF_THIS_MAC, port),
            reach(NAME_OF_THIS_MAC, other),
        );
        let query = Query::Evaluate {
            script,
            element: String::new(),
        };
        browser::ask(&agents, &caller, query, move |told| {
            let told = told.unwrap_or_else(|why| why.to_string());
            check(
                "it reaches no other server of this Mac, neither by address nor by name nor by WebRTC",
                told.contains("reached,kept out,reached,kept out,undefined"),
                told,
            );
            finish(NAME);
        });
    });
}
