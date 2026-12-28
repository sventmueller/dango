//! The demo's prompt rows, as `cargo xtask companion --demo -- -rows` pictures them: a prompt in each state of its
//! row and a line that arrived with an own photo (E412, E413); `-unreachable` adds why the last read failed (E419),
//! `-markdown` ends the thread in an agent's message with
//! tables and links, and `-pictures` scrolls to the tools' pictures and opens the first under `-pictures open` (E507).

use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use ide_companion::prompts::Unsent;
use ide_companion::{Demo, Line, Role, ThreadView, with_images};
use objc2::rc::{Retained, Weak};
use objc2::{AnyThread, DefinedClass, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIBezierPath, UIColor, UIGraphicsImageRenderer, UIGraphicsImageRendererContext, UIImage,
    UITableViewScrollPosition,
};
use splat_i18n::t;

use super::{ThreadController, unclear};
use crate::feed::{Row, Sending};

const PHOTO_COMMAND: &str = "demo-photo";
const ROWS: &str = "-rows";
const MARKDOWN: &str = "-markdown";
const PICTURES: &str = "-pictures";
const FORMATTED: &str = "**Dango asks first, Playwright does more.** The notes are in [phase-40.md](docs/phase-40.md), the release is \
    **[Dango 1.0.61](https://github.com/sventmueller/dango/releases/tag/v1.0.61)**.\n\n\
    | Feature | Dango | Playwright |\n|---|---|---|\n\
    | Reading, clicking, typing, forms, dialogs, uploads | yes | yes |\n\
    | Requests | list; details only for `fetch`/XHR | list and details |\n\
    | Browsers | WebKit | Chromium, Firefox, [WebKit](https://webkit.org) |\n\n\
    A small one:\n\n| Crate | Tests |\n|:--|--:|\n| ide-mcp | 1,179 |\n| ide-vt | 97 |\n\nMore at https://playwright.dev.";
/// How long the demo's thread takes to lay out and its pictures to come.
const SETTLES: Duration = Duration::from_secs(2);

fn argument(name: &str) -> Option<Option<String>> {
    let arguments: Vec<String> = std::env::args().collect();
    let at = arguments.iter().position(|a| a == name)?;
    Some(arguments.get(at + 1).filter(|next| !next.starts_with('-')).cloned())
}

/// The demo's thread of the session of `thread`, ending in a line that arrived with an own photo under `-rows`; under
/// `-unreachable` the footer says the last read failed.
pub(super) fn view(thread: &ThreadController) -> Option<ThreadView> {
    let mut view = Demo.thread(&thread.session())?;
    if argument("-unreachable").is_some() {
        thread.ivars().footer.set_reason(Some(t("Nicht erreichbar").to_owned()));
    }
    if argument(ROWS).is_some() {
        if let Some(folder) = crate::sent_images::folder() {
            let path = crate::sent_images::file(&folder, PHOTO_COMMAND, 0);
            thread.ivars().composer.photos.borrow_mut().put(path, photo());
        }
        let id = view.lines.iter().map(|line| line.id).max().unwrap_or(0) + 100;
        view.lines.push(Line {
            id,
            role: Role::User,
            text: with_images("Make the button match this screenshot.", "1 image"),
            tool: None,
            streaming: false,
            command: Some(PHOTO_COMMAND.into()),
            pictures: 0,
            below: Vec::new(),
        });
    }
    if argument(MARKDOWN).is_some() {
        view.lines.push(Line {
            id: view.lines.iter().map(|line| line.id).max().unwrap_or(0) + 200,
            role: Role::Agent,
            text: FORMATTED.into(),
            tool: None,
            streaming: false,
            command: None,
            pictures: 0,
            below: Vec::new(),
        });
    }
    Some(view)
}

/// Scrolls to the tools' pictures under `-pictures`, and opens the first under `-pictures open`.
fn show_pictures(thread: &ThreadController) {
    let Some(open) = argument(PICTURES) else { return };
    let weak = Weak::from(thread);
    crate::later::after(thread.mtm(), SETTLES, move |mtm| {
        let Some(thread) = weak.load() else { return };
        let Some(history) = thread.ivars().history.get() else {
            return;
        };
        let found = history.find(|row| match row {
            Row::Pictures { all, sent: false } => all.first().copied(),
            _ => None,
        });
        let Some((at, first)) = found else { return };
        let path = NSIndexPath::indexPathForRow_inSection(at, 0);
        history.set_stuck(false);
        history
            .table
            .scrollToRowAtIndexPath_atScrollPosition_animated(&path, UITableViewScrollPosition::Middle, false);
        if open.as_deref() == Some("open") {
            crate::later::after(mtm, SETTLES, move |_| {
                if let Some(thread) = weak.load().filter(|thread| thread.presentedViewController().is_none()) {
                    thread.ivars().strips.tapped(&thread, first);
                }
            });
        }
    });
}

/// Adds the demo's prompt rows once under `-rows`, and opens the unclear one's choices under `-rows unclear`.
fn show_rows(thread: &ThreadController) {
    let Some(open) = argument(ROWS) else { return };
    if thread.ivars().feed.borrow().sent("demo-sending").is_some() {
        return;
    }
    let now = crate::clock::local();
    let states = [
        (
            "demo-expired",
            "Also check the signup form.",
            Sending::Unsent(Unsent::Expired),
        ),
        (
            "demo-refused",
            "Run the tests again.",
            Sending::Refused(t("Die Sitzung ist beendet.").to_owned()),
        ),
        ("demo-unclear", "Commit the fix.", Sending::Unclear),
        ("demo-sending", "Then open a pull request.", Sending::Pending),
    ];
    {
        let mut feed = thread.ivars().feed.borrow_mut();
        for (id, text, state) in states {
            feed.prompt(id, text, Vec::new(), now);
            if state != Sending::Pending {
                feed.failed(id, state);
            }
        }
    }
    thread.redraw();
    if open.as_deref() == Some("unclear") {
        let found = (thread.ivars().history.get()).and_then(|history| {
            history.find(|row| matches!(row, Row::Prompt { id, .. } if id == "demo-unclear").then_some(()))
        });
        if let Some((at, ())) = found {
            unclear::offer(thread, "demo-unclear", &NSIndexPath::indexPathForRow_inSection(at, 0));
        }
    }
}

/// Once the demo's `thread` appeared: fills the waiting question's panel when launched with `-ask [empty|pick|type]`,
/// adds the prompt rows with `-rows` and shows the tools' pictures with `-pictures`, as `cargo xtask companion --demo`
/// pictures them without taps.
pub(super) fn fill(thread: &ThreadController) {
    show_rows(thread);
    show_pictures(thread);
    let Some(how) = argument("-ask") else { return };
    if let Some(panel) = thread.ivars().asks.panel() {
        panel.fill(how.as_deref().unwrap_or("empty"));
    }
}

/// A small landscape drawn in place of a photo the user took.
fn photo() -> Retained<UIImage> {
    let size = CGSize::new(512.0, 384.0);
    let renderer = UIGraphicsImageRenderer::initWithSize(UIGraphicsImageRenderer::alloc(), size);
    let draw = RcBlock::new(move |_: NonNull<UIGraphicsImageRendererContext>| {
        let fill = |r: f64, g: f64, b: f64, path: &UIBezierPath| {
            UIColor::colorWithRed_green_blue_alpha(r, g, b, 1.0).setFill();
            path.fill();
        };
        fill(
            0.53,
            0.75,
            0.95,
            &UIBezierPath::bezierPathWithRect(CGRect::new(CGPoint::ZERO, size)),
        );
        let sun = CGRect::new(CGPoint::new(340.0, 60.0), CGSize::new(90.0, 90.0));
        fill(1.0, 0.82, 0.3, &UIBezierPath::bezierPathWithOvalInRect(sun));
        for (peak, base, (r, g, b)) in [
            ((150.0, 150.0), (-60.0, 380.0), (0.3, 0.55, 0.4)),
            ((330.0, 200.0), (120.0, 560.0), (0.22, 0.45, 0.32)),
        ] {
            let hill = UIBezierPath::bezierPath();
            hill.moveToPoint(CGPoint::new(base.0, 384.0));
            hill.addLineToPoint(CGPoint::new(peak.0, peak.1));
            hill.addLineToPoint(CGPoint::new(base.1, 384.0));
            hill.closePath();
            fill(r, g, b, &hill);
        }
    });
    // SAFETY: the block is valid for the call, which runs it before returning.
    unsafe { renderer.imageWithActions(RcBlock::as_ptr(&draw)) }
}
