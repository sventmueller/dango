//! The `preview` scenario: a Markdown file opens its preview in a panel to the right, with formulas, a diagram and a
//! picture of its folder drawn, follows typing and scrolling; an AI answer shows a drawn formula; a PDF file opens in
//! a tab of its own, a picture and on request an SVG drawing in a Quick Look tab, an HTML file in the browser beside
//! its editor. In an untrusted folder pictures from the web wait for the user to ask for them (E22).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use objc2_foundation::NSRange;

use super::helpers::{self, editor, type_at, utf16_len, window_of};
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::window::app;
use ide_ui_preview::probe as seen;

const SCENARIO: &str = "preview";

/// How long the first formulas and diagrams may take: the renderer's page loads its libraries with the first one.
const FIGURES: Duration = Duration::from_secs(45);
/// How long Quick Look takes to draw a picture and the window to lay it out, which no state tells.
const QUICK_LOOK: Duration = Duration::from_millis(1500);

/// A picture of 4 × 4 pixels.
const PNG: [u8; 73] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x26, 0x93, 0x09, 0x29, 0x00, 0x00, 0x00, 0x10, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xb8, 0xe0, 0xa0, 0x00, 0x47, 0x0c, 0xc4, 0x71, 0x00, 0xf9, 0x43, 0x13, 0x01,
    0xd7, 0x3a, 0xcd, 0xee, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A picture from the web that never loads: nothing listens on that port of this Mac.
const WEB_PICTURE: &str = "https://127.0.0.1:9/bild.png";

fn document() -> String {
    let mut text = String::from(
        "# Vorschau\n\nFormel $E = mc^2$ im Text.\n\n$$\\int_0^1 x\\,dx$$\n\n```mermaid\ngraph TD; A-->B\n```\n\n\
         ![lokal](bild.png)\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n",
    );
    for n in 1..=80 {
        text.push_str(&format!("Absatz {n} mit etwas Text, damit die Vorschau scrollt.\n\n"));
    }
    text
}

/// A PDF of one empty page, with the offsets its cross-reference table needs.
fn pdf() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj {object} endobj\n", n + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    out.into_bytes()
}

fn folder(name: &str) -> PathBuf {
    helpers::make_project(name, &[]).unwrap_or_else(|_| helpers::root(name))
}

pub(super) fn run() {
    let root = folder("preview-project");
    let _ = std::fs::write(root.join("doc.md"), document());
    let _ = std::fs::write(root.join("bild.png"), PNG);
    let _ = std::fs::write(root.join("heft.pdf"), pdf());
    let _ = image::save_buffer(
        root.join("bildschirmfoto.png"),
        &vec![200; 2880 * 1800 * 3],
        2880,
        1800,
        image::ExtendedColorType::Rgb8,
    );
    let _ = std::fs::write(
        root.join("logo.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"><circle cx=\"20\" cy=\"20\" r=\"16\" fill=\"teal\"/></svg>\n",
    );
    let _ = std::fs::write(root.join("seite.html"), "<html><body><h1>Seite</h1></body></html>\n");
    helpers::open_trusted(&root);
    helpers::wait_for_window(&root.clone(), move |_| open_preview(root));
}

fn open_preview(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up_saying(SCENARIO, "the folder gets its window", root.display().to_string());
    };
    controller.tabs().open_file(&root.join("doc.md"));
    let Some(view) = editor(&controller, "doc.md") else {
        return give_up_saying(
            SCENARIO,
            "the file opens in an editor",
            crate::probe::tab_titles(&controller).join(", "),
        );
    };
    let tabs = crate::probe::window_tabs(&controller);
    check(
        "a Markdown file opens with its preview right of the editor in its tab, and the editor stays the focused one",
        tabs.iter().any(|docs| docs == &["doc.md", "Vorschau: doc.md"])
            && crate::editor::tab_of(&view).is_some_and(|editor| controller.tabs().selected() == Some(editor)),
        format!("{tabs:?}, focused {:?}", controller.tabs().selected()),
    );
    let path = root.join("doc.md");
    let shown = path.clone();
    helpers::wait_until(
        move || seen::text(app().previews(), &shown).is_some_and(|(text, _)| text.contains("Absatz 80")),
        move |ok| {
            let text = seen::text(app().previews(), &path)
                .map(|(text, _)| text)
                .unwrap_or_default();
            check(
                "the preview shows the document as text, its table among it",
                ok && text.starts_with("Vorschau") && text.contains("Formel") && text.contains("1\n2"),
                text.chars().take(80).collect::<String>(),
            );
            wait_for_figures(root);
        },
    );
}

/// Waits until the two formulas, the diagram and the picture of the folder are pictures in the preview.
fn wait_for_figures(root: PathBuf) {
    let since = Instant::now();
    let path = root.join("doc.md");
    let drawn = move || seen::text(app().previews(), &path).map_or(0, |(_, attachments)| attachments);
    helpers::wait_within(FIGURES, move || drawn() >= 4, move |_| figures(root, since));
}

fn figures(root: PathBuf, since: Instant) {
    let pictures = seen::text(app().previews(), &root.join("doc.md")).map_or(0, |(_, attachments)| attachments);
    check(
        "formulas, the diagram and the picture of the folder show as pictures",
        pictures >= 4,
        format!("{pictures} pictures after {:.1} s", since.elapsed().as_secs_f64()),
    );
    if let Some(window) = window_of(&root).and_then(|c| c.window()) {
        snapshot(&window, "preview");
    }
    typing(root);
}

fn typing(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let Some(view) = editor(&controller, "doc.md") else {
        return give_up(SCENARIO, "doc.md opens in an editor");
    };
    let end_of_heading = utf16_len("# Vorschau");
    type_at(&view, NSRange::new(end_of_heading, 0), " neu");
    let path = root.join("doc.md");
    let shown = path.clone();
    helpers::wait_until(
        move || seen::text(app().previews(), &shown).is_some_and(|(text, _)| text.starts_with("Vorschau neu")),
        move |ok| {
            let text = seen::text(app().previews(), &path)
                .map(|(text, _)| text)
                .unwrap_or_default();
            check(
                "typing in the editor shows in the preview",
                ok,
                text.lines().next().unwrap_or_default().to_string(),
            );
            // Saved, so quitting asks nothing.
            if let Some(view) = window_of(&root).and_then(|c| editor(&c, "doc.md")) {
                ide_ui_editor::probe::save_view(&view);
            }
            scrolling(root);
        },
    );
}

fn scrolling(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let Some(view) = editor(&controller, "doc.md") else {
        return give_up(SCENARIO, "doc.md opens in an editor");
    };
    let text = view.document().text().to_string();
    // Far enough from the end that the editor can bring it to its top at any text size and window height.
    if let Some(byte) = text.find("Absatz 40 ") {
        ide_ui_editor::probe::scroll_to_byte(&view, byte);
    }
    let path = root.join("doc.md");
    let shown = path.clone();
    helpers::wait_until(
        move || seen::top_line(app().previews(), &shown).is_some_and(|line| line.starts_with("Absatz 40 ")),
        move |ok| {
            check(
                "the preview scrolls with the editor",
                ok,
                format!(
                    "top: {:?}, at {:?}",
                    seen::top_line(app().previews(), &path),
                    seen::scrolled(app().previews(), &path)
                ),
            );
            if let Some(window) = window_of(&root).and_then(|c| c.window()) {
                snapshot(&window, "preview-scrolled");
            }
            smooth_scrolling(&root, &path);
            answers(root);
        },
    );
}

/// Each small step of one side moves the other a little, rather than in jumps from paragraph to paragraph; upwards,
/// across the start of the paragraph at the top, from a place the editor jumped to without laying out the text above.
fn smooth_scrolling(root: &Path, path: &Path) {
    let Some(view) = window_of(root).and_then(|c| editor(&c, "doc.md")) else {
        return helpers::gone();
    };
    let editor_top = || view.visibleRect().origin.y;
    let preview_top = || seen::scrolled(app().previews(), path).unwrap_or_default();
    let step = |lead: &dyn Fn(f64), top: &dyn Fn() -> f64, other: &dyn Fn() -> f64| {
        let start = top();
        let mut seen = vec![other()];
        for k in 1..=12 {
            lead(start - 4.0 * f64::from(k));
            ide_ui_preview::probe::settle(app().previews(), path);
            seen.push(other());
        }
        seen
    };
    let follows = |seen: &[f64]| seen.windows(2).all(|w| w[1] < w[0]);
    let by_editor = step(
        &|y| view.scrollPoint(objc2_foundation::NSPoint::new(0.0, y)),
        &editor_top,
        &preview_top,
    );
    check(
        "scrolling the editor in small steps moves the preview at every step",
        follows(&by_editor),
        format!("{by_editor:?}"),
    );
    let by_preview = step(
        &|y| seen::scroll_to(app().previews(), path, y),
        &preview_top,
        &editor_top,
    );
    check(
        "scrolling the preview in small steps moves the editor at every step",
        follows(&by_preview),
        format!("{by_preview:?}"),
    );
}

/// An AI answer shows the formula the preview had drawn as a picture, and asks for one it has not seen.
fn answers(root: PathBuf) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let drawn = ide_ui_agent::probe::answer_text(mtm, "Wie gesagt: $E = mc^2$.");
    let text = drawn.string().to_string();
    check(
        "an AI answer shows a formula the renderer drew as a picture",
        text.contains('\u{FFFC}') && !text.contains("mc^2"),
        text,
    );
    let fresh = ide_ui_agent::probe::answer_text(mtm, "Neu: $a^2 + b^2$.")
        .string()
        .to_string();
    let key = splat_render::js::Key::math(
        "a^2 + b^2",
        false,
        ide_ui_agent::probe::is_dark(mtm),
        &std::sync::Arc::from(""),
    );
    helpers::wait_until(
        move || ide_ui_agent::probe::asked_for_figure(&key),
        move |asked| {
            check(
                "an AI answer shows a formula as code until it is drawn, and asks for it",
                fresh.contains("a^2 + b^2") && asked,
                fresh,
            );
            pdf_and_html(root);
        },
    );
}

fn pdf_and_html(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    controller.tabs().open_file(&root.join("heft.pdf"));
    let pages = crate::probe::selected_view(&controller).map(|view| seen::page_count(&view));
    check(
        "a PDF file opens in a tab that shows its page",
        crate::probe::tab_titles(&controller).contains(&"heft.pdf".to_string()) && pages == Some(1),
        format!("{:?}, {pages:?} pages", crate::probe::tab_titles(&controller)),
    );
    documents_again(&controller, root);
}

fn picture(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    controller.tabs().open_file(&root.join("bild.png"));
    let quick_look = crate::probe::selected_view(&controller).is_some_and(|view| seen::is_quick_look(&view));
    check(
        "a picture opens in a tab that shows it through Quick Look",
        crate::probe::tab_titles(&controller).contains(&"bild.png".to_string()) && quick_look,
        format!("{:?}, Quick Look {quick_look}", crate::probe::tab_titles(&controller)),
    );
    // Quick Look draws in a process of its own and tells the view nothing when it has.
    helpers::after(QUICK_LOOK, move || {
        if let Some(window) = window_of(&root).and_then(|c| c.window()) {
            snapshot(&window, "preview-picture");
        }
        screenshot(root);
    });
}

/// A PDF opened again selects its tab, kept; a file that only claims to be a PDF opens no tab and says why.
fn documents_again(controller: &crate::window::WindowController, root: PathBuf) {
    let heft = root.join("heft.pdf");
    let tabs = crate::probe::tab_count(controller);
    let shown = crate::preview::open_document(controller, &heft, false);
    let selected = controller.tabs().selected() == controller.tabs().with_key(&heft.to_string_lossy());
    check(
        "a PDF opened again selects the tab it has, without a second one",
        shown && selected && crate::probe::tab_count(controller) == tabs,
        format!("{:?}", crate::probe::tab_titles(controller)),
    );
    let broken = root.join("kaputt.pdf");
    let _ = std::fs::write(&broken, "no PDF at all");
    let message = splat_i18n::tf("„{}“ lässt sich nicht öffnen.", &["kaputt.pdf"]);
    let said = helpers::answer_alert_saying(message, objc2_app_kit::NSAlertFirstButtonReturn);
    let taken = crate::preview::open_document(controller, &broken, true);
    helpers::wait_until(
        move || said.get() && helpers::no_alert(),
        move |said| {
            let titles = window_of(&root).map_or_else(Vec::new, |controller| crate::probe::tab_titles(&controller));
            check(
                "a file that only claims to be a PDF opens no tab, and an alert says it is no readable PDF",
                taken && said && !titles.contains(&"kaputt.pdf".to_string()),
                format!("alert {said}, {titles:?}"),
            );
            picture(root);
        },
    );
}

/// A picture wider than the window keeps the sidebar at its width, as a screenshot of a whole screen is.
fn screenshot(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let before = crate::probe::inspect(&controller).sidebar_width;
    controller.tabs().open_file(&root.join("bildschirmfoto.png"));
    // Quick Look draws in a process of its own and tells the view nothing when it has.
    helpers::after(QUICK_LOOK, move || {
        let Some(controller) = window_of(&root) else {
            return give_up(SCENARIO, "the folder's window is open");
        };
        let after = crate::probe::inspect(&controller).sidebar_width;
        check(
            "a picture wider than the window keeps the sidebar's width",
            (before - after).abs() < 1.0,
            format!("{before} pt before, {after} pt after"),
        );
        if let Some(window) = controller.window() {
            snapshot(&window, "preview-screenshot");
        }
        svg(root);
    });
}

/// An SVG file opens as text, and its drawing in a tab of its own on request.
fn svg(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let path = root.join("logo.svg");
    controller.tabs().open_file(&path);
    crate::preview::open_drawing(&controller, &path);
    let quick_look = crate::probe::selected_view(&controller).is_some_and(|view| seen::is_quick_look(&view));
    let titles = crate::probe::tab_titles(&controller);
    check(
        "an SVG file opens in an editor, and as a preview in a Quick Look tab of its own",
        editor(&controller, "logo.svg").is_some() && titles.contains(&"Vorschau: logo.svg".to_string()) && quick_look,
        format!("{titles:?}, Quick Look {quick_look}"),
    );
    // Quick Look draws in a process of its own and tells the view nothing when it has.
    helpers::after(QUICK_LOOK, move || {
        if let Some(window) = window_of(&root).and_then(|c| c.window()) {
            snapshot(&window, "preview-svg");
        }
        html(root);
    });
}

fn html(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    controller.tabs().open_file(&root.join("seite.html"));
    let Some(view) = editor(&controller, "seite.html") else {
        return give_up_saying(
            SCENARIO,
            "an HTML file opens in an editor",
            crate::probe::tab_titles(&controller).join(", "),
        );
    };
    let before = crate::browser::inspect(&controller).len();
    crate::preview::toggle_beside(&view);
    let seen = crate::browser::inspect(&controller);
    check(
        "the preview of an HTML file is the browser, beside its editor",
        seen.len() == before + 1
            && seen
                .iter()
                .any(|tab| tab.url.as_deref().is_some_and(|url| url.ends_with("seite.html")))
            && crate::probe::window_tabs(&controller)
                .iter()
                .any(|docs| docs.len() == 2 && docs[0] == "seite.html"),
        format!("{:?}", crate::probe::window_tabs(&controller)),
    );
    untrusted();
}

/// In a folder the user has not trusted, the pictures from the web wait for the user to ask for them.
fn untrusted() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let root = folder("preview-untrusted");
    let path = root.join("fremd.md");
    let _ = std::fs::write(&path, format!("# Fremd\n\n![netz]({WEB_PICTURE})\n"));
    crate::probe::list_workspace_at_once(&crate::window::app(), &root);
    crate::app::open_project(&crate::window::app(), mtm, root.clone());
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the untrusted folder gets its window");
    };
    controller.tabs().open_file(&path);
    if editor(&controller, "fremd.md").is_none() {
        return give_up(SCENARIO, "fremd.md opens in an editor");
    }
    let shown = path.clone();
    helpers::wait_until(
        move || seen::text(app().previews(), &shown).is_some_and(|(text, _)| text.starts_with("Fremd")),
        move |ok| web_pictures(&path, ok),
    );
}

fn web_pictures(path: &Path, laid_out: bool) {
    let placeholder = seen::text(app().previews(), path).is_some_and(|(_, attachments)| attachments == 1);
    let offered = seen::offers_web_pictures(app().previews(), path);
    let reported = seen::web_pictures_shown(app().previews(), path).unwrap_or_default();
    check(
        "in an untrusted folder a picture from the web stays a placeholder and is offered",
        laid_out && placeholder && offered == Some(true) && reported.is_empty(),
        format!("placeholder {placeholder}, offered {offered:?}, asked for {reported:?}"),
    );
    seen::load_web_pictures(app().previews(), path);
    let reported = seen::web_pictures_shown(app().previews(), path).unwrap_or_default();
    check(
        "the offer loads the pictures from the web of this document",
        seen::offers_web_pictures(app().previews(), path) == Some(false) && reported == [WEB_PICTURE],
        format!("{reported:?}"),
    );
    finish(SCENARIO);
}
