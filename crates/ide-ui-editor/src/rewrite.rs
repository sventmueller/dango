//! Rewriting the selection with a model (E571, E572): the command opens a panel under the selection, or at the caret to
//! have new text written there; what the user types in it goes with the selection and the lines around it to the model
//! of the settings, whose answer shows as a diff while it comes in. Only taking it changes the document, as one undo
//! step, so no language server, autosave or checkpoint ever sees a proposal. The passage follows edits elsewhere; an
//! edit of the passage itself ends its proposal. Only in trusted folders, never for files on edit prediction's
//! exclusion list, and only after gitleaks read exactly the text that goes out.

mod send;
pub mod source;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::explain::Explained;
use ide_ui_common::panel::announce;
use ide_ui_common::text_view::rect_of;
use ide_ui_common::workspace_host::Trust;
use ide_writer::{Source, Writer};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSBeep, NSControl, NSMenuItem, NSScrollView, NSView};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize};
use splat_i18n::{t, tf};

use self::send::{Back, Job};
use self::source::{PURPOSE, Providers};
use crate::followers::Turn;
use crate::held::rewrite::diff::Sheet;
use crate::held::rewrite::flow::{Flow, Outcome, Phase};
use crate::held::rewrite::panel::{Command, MARK, Panel};
use crate::held::rewrite::place::{self, MARGIN, Side};
use crate::held::rewrite::{Moved, Passage, Session};
use crate::util::{constant, ns};
use crate::view::{EditorTextView, Follower, find_editor_in};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// Why the text of `view` is not rewritten; else the project's folder and the file's path.
fn place_of(view: &EditorTextView) -> Result<(PathBuf, PathBuf), &'static str> {
    let not_here = t("Umschreiben geht nur in vertrauten Ordnern.");
    let path = view.document().path().map(Path::to_path_buf).ok_or(not_here)?;
    let workspace = view.workspace().ok_or(not_here)?;
    let root = workspace.project_root().filter(|root| path.starts_with(root));
    let root = root.filter(|_| workspace.is_trusted()).ok_or(not_here)?;
    if crate::prediction::model::excluded(&path, &view.cx().predictions().chosen().exclude) {
        return Err(send::on_the_list());
    }
    if crate::editors::is_excerpt(view) {
        return Err(t("Umschreiben geht nur im Tab der Datei."));
    }
    if view.document().read_only().is_some() || !view.isEditable() {
        return Err(t("Das Dokument ist schreibgeschützt."));
    }
    Ok((root, path))
}

/// Greys the menu's item out where nothing is rewritten and says why; `None` for every other item.
pub(crate) fn validate(view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    if item.action()? != sel!(ideRewrite:) {
        return None;
    }
    let why = place_of(view).err();
    item.setToolTip(why.map(ns).as_deref());
    Some(why.is_none())
}

/// Runs `f` with the rewriting `view` shows, if it shows one.
fn with<R>(view: &EditorTextView, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    view.ivars().around.rewrite.borrow_mut().session.as_mut().map(f)
}

fn panel(view: &EditorTextView) -> Option<Retained<Panel>> {
    with(view, |session| session.panel.clone())
}

/// Opens the panel for the main selection of `view`, or goes back to the one that already works on a proposal.
pub(crate) fn open(view: &EditorTextView) {
    let busy = with(view, |session| {
        let offers = session.flow.offers();
        offers.stop || offers.accept
    });
    if busy == Some(true) {
        if let Some(panel) = panel(view) {
            panel.focus();
        }
        return;
    }
    if let Err(why) = place_of(view) {
        NSBeep();
        return announce(view.mtm(), why);
    }
    let typed = panel(view).map(|panel| panel.instruction()).unwrap_or_default();
    close(view);
    let selected = view.selectedRange();
    let range = selected.location..selected.location + selected.length;
    view.scrollRangeToVisible(NSRange::new(range.end, 0));
    let Some((scroll, around)) = surroundings(view) else {
        return;
    };
    let mtm = view.mtm();
    let panel = Panel::new(mtm, view, view.font_size(), asking(range.is_empty()));
    panel.with(|views| {
        views.field.setStringValue(&ns(&typed));
        around.addSubview(&views.mark);
    });
    around.addSubview(&panel);
    let mut flow = Flow::new();
    match PURPOSE.writer(&Providers) {
        Ok(writer) => name(&panel, &writer),
        Err(why) => flow.refuse(why.to_string()),
    }
    let clip = scroll.contentView();
    clip.setPostsFrameChangedNotifications(true);
    let editor = Weak::from(view);
    let resized = constant!(objc2_app_kit::NSViewFrameDidChangeNotification);
    let watch = crate::util::observe(mtm, resized, Some(&clip), move |_| {
        if let Some(editor) = editor.load() {
            follow_soon(&editor);
        }
    });
    let passage = Passage::new(&view.document(), &range);
    view.ivars().around.rewrite.borrow_mut().session = Some(Session {
        flow,
        passage,
        panel: panel.clone(),
        side: Side::Below,
        extent: 0.0..0.0,
        stale: false,
        _watch: watch,
    });
    if let Some(layout) = view.textLayoutManager() {
        layout.textViewportLayoutController().layoutViewport();
    }
    let extent = measure(view);
    let seen = clip.documentVisibleRect();
    let side = Side::of(
        &(extent.start - seen.origin.y..extent.end - seen.origin.y),
        seen.size.height,
    );
    with(view, |session| session.side = side);
    if let Err(why) = short_enough(view, &range) {
        with(view, |session| session.flow.refuse(why.to_string()));
    }
    refresh(view, false);
    panel.focus();
}

/// Says in `panel` that `writer` gets what is sent.
fn name(panel: &Panel, writer: &Writer) {
    panel.name_model(&tf("Modell: {} · {}", &[&writer.model, &writer.provider]));
}

/// The scroll view of `view` and the view that holds it, over whose text the panel goes.
fn surroundings(view: &EditorTextView) -> Option<(Retained<NSScrollView>, Retained<NSView>)> {
    let scroll = view.enclosingScrollView()?;
    // SAFETY: The view hierarchy keeps a view's superview alive while the main thread runs this.
    let around = unsafe { scroll.superview() }?;
    Some((scroll, around))
}

/// What the field asks for before the first instruction.
fn asking(inserts: bool) -> &'static str {
    if inserts {
        t("Beschreib den Text, der hier entstehen soll")
    } else {
        t("Beschreib, wie die Auswahl umgeschrieben wird")
    }
}

fn short_enough(view: &EditorTextView, range: &Range<usize>) -> Result<Range<usize>, &'static str> {
    let document = view.document();
    let byte = |at: usize| document.text().utf16_to_byte(at);
    match (byte(range.start), byte(range.end)) {
        (Ok(start), Ok(end)) if end - start <= ide_writer::rewrite::LONGEST => Ok(start..end),
        (Ok(_), Ok(_)) => Err(t("Die Auswahl ist zu lang zum Umschreiben. Wähle weniger Text aus.")),
        _ => Err(t(
            "Den Text gibt es nicht mehr, deshalb ist der Vorschlag verfallen. Wähle neuen Text aus.",
        )),
    }
}

/// A button of the panel, or the key that stands for it, was used in `view`.
pub(crate) fn perform(view: &EditorTextView, sender: Option<&AnyObject>) {
    let tag = sender
        .and_then(|sender| sender.downcast_ref::<NSControl>())
        .map(|c| c.tag());
    match tag.and_then(Command::of) {
        Some(Command::Send) => send(view),
        Some(Command::Stop) => stop(view),
        Some(Command::Accept) => accept(view),
        Some(Command::Drop) => drop_proposal(view),
        None => {}
    }
}

/// A command of the keyboard reached `view` itself: Esc closes the panel; whether it took it.
pub(crate) fn command(view: &EditorTextView, command: Sel) -> bool {
    let takes = command == sel!(cancelOperation:) && panel(view).is_some();
    if takes {
        drop_proposal(view);
    }
    takes
}

/// Asks the model for what the panel's field says, after asking the user once for a provider outside the Mac. The
/// settings may name another model than when the panel opened, which the panel then says first.
fn send(view: &EditorTextView) {
    let Some(panel) = panel(view).filter(|panel| !panel.instruction().is_empty()) else {
        return;
    };
    if let Err(why) = place_of(view) {
        return refuse(view, why);
    }
    let source = match PURPOSE.source(&Providers) {
        Ok(source) => source,
        Err(why) => return refuse(view, why),
    };
    name(&panel, &PURPOSE.writer_of(&source));
    let Some(id) = source.consent_id().filter(|id| !PURPOSE.consented(id)) else {
        return start(view, source);
    };
    let Some(window) = view.window() else { return };
    let (cx, serial) = (Rc::clone(view.cx()), view.serial());
    source::ask_consent(&window, &source.name(), move || {
        let kept = ide_ui_common::unsaved::kept("saving the consent for rewriting", PURPOSE.consent(&id));
        if let Some(view) = find_editor_in(&cx, serial).filter(|_| kept) {
            start(&view, source);
        }
    });
}

/// Says in the panel why nothing is asked.
fn refuse(view: &EditorTextView, why: &str) {
    with(view, |session| session.flow.refuse(why.to_string()));
    refresh(view, false);
    say(view);
}

fn start(view: &EditorTextView, source: Source) {
    let (root, path) = match place_of(view) {
        Ok(place) => place,
        Err(why) => return refuse(view, why),
    };
    track(view);
    let range = with(view, |session| session.passage.range(&view.document())).flatten();
    let Some(range) = range else {
        return refresh(view, false);
    };
    let range = match short_enough(view, &range) {
        Ok(range) => range,
        Err(why) => return refuse(view, why),
    };
    let Some(panel) = panel(view) else { return };
    let (instruction, writer) = (panel.instruction(), PURPOSE.writer_of(&source));
    name(&panel, &writer);
    let (run, begun) = {
        let mut state = view.ivars().around.rewrite.borrow_mut();
        state.runs += 1;
        let run = state.runs;
        let begun = state.session.as_mut().and_then(|session| {
            let cancel = session.flow.begin(run, instruction.clone(), writer.clone())?;
            Some((cancel, session.flow.earlier(&writer).cloned()))
        });
        (run, begun)
    };
    let Some((cancel, earlier)) = begun else { return };
    let (id, name) = crate::predict::language(view);
    let plain = id == PLAIN;
    let (text, markdown) = {
        let document = view.document();
        let markdown = document
            .language()
            .is_some_and(ide_document::syntax::Language::is_markdown);
        (document.text().clone(), markdown)
    };
    let job = Job {
        text,
        range,
        file: send::file(&path, &root, (!plain).then_some(name), plain || markdown),
        earlier,
        instruction,
        source,
        cancel,
        path,
        root,
        exclude: view.cx().predictions().chosen().exclude.clone(),
    };
    refresh(view, true);
    let back = Back::new(view, run);
    if let Err(Explained(why)) = crate::util::spawn("rewrite", move || send::work(&job, back)) {
        finished(view, run, Outcome::Blocked(why));
    }
}

/// The language id of a file without a language.
const PLAIN: &str = "plaintext";

/// The checked request `run` of `view` went out.
fn sent(view: &EditorTextView, run: u64) {
    if with(view, |session| session.flow.sent(run)) == Some(true) {
        refresh(view, true);
    }
}

/// The answer to `run` came as far as `sheet` shows.
fn piece(view: &EditorTextView, run: u64, sheet: Sheet) {
    if with(view, |session| session.flow.piece(run, sheet)) == Some(true) {
        refresh(view, true);
    }
}

/// The request `run` of `view` ended with `outcome`.
fn finished(view: &EditorTextView, run: u64, outcome: Outcome) {
    let Some(instruction) = with(view, |session| session.flow.finish(run, outcome)).flatten() else {
        return;
    };
    let whole = with(view, |session| {
        matches!(session.flow.phase(), Phase::Ready | Phase::Refined)
    });
    if whole == Some(true)
        && let Some(panel) = panel(view)
    {
        panel.ask_anew(&instruction, t("Sag, was am Vorschlag anders sein soll"));
    }
    refresh(view, false);
    say(view);
}

fn stop(view: &EditorTextView) {
    with(view, |session| session.flow.stop());
    refresh(view, false);
    if let Some(panel) = panel(view) {
        panel.focus();
    }
    say(view);
}

/// Puts the proposal in the passage's place as one undo step and closes the panel.
fn accept(view: &EditorTextView) {
    track(view);
    let range = with(view, |session| {
        let ready = session.flow.offers().accept;
        ready.then(|| session.passage.range(&view.document())).flatten()
    });
    let Some(range) = range.flatten() else {
        return follow(view);
    };
    let old = NSRange::new(range.start, range.len());
    if let Err(why) = place_of(view) {
        return refuse(view, why);
    }
    if !crate::bounds::allows(view, old) {
        return refuse(
            view,
            t("Die Datei hat an anderer Stelle ungesicherte Änderungen. Sichere sie zuerst."),
        );
    }
    let Some(text) = with(view, |session| session.flow.accept()).flatten() else {
        return;
    };
    close(view);
    focus(view);
    let Some(storage) = view.storage() else { return };
    let new = ns(&text);
    crate::util::undo_step(view, || {
        if view.shouldChangeTextInRange_replacementString(old, Some(&new)) {
            storage.replaceCharactersInRange_withString(old, &new);
            view.didChangeText();
        }
    });
    let caret = NSRange::new(range.start + new.length(), 0);
    view.setSelectedRange(caret);
    // Scrolling has TextKit 2 lay the edited lines out again, without which an undo in the same turn trips its
    // assertion "NSTextContainer range out of document range".
    view.scrollRangeToVisible(caret);
    crate::vim::caret_placed(view);
    announce(view.mtm(), t("Vorschlag übernommen"));
}

/// Closes the panel without a change of the text and ends its request.
fn drop_proposal(view: &EditorTextView) {
    with(view, |session| session.flow.drop_all());
    close(view);
    focus(view);
}

/// Takes the panel of `view` away and with it the request it waits for.
fn close(view: &EditorTextView) {
    let session = view.ivars().around.rewrite.borrow_mut().session.take();
    if let Some(session) = session {
        session.panel.remove();
        // The panel's own button or field may still be handling the event that closed it.
        let _ = Retained::autorelease_ptr(session.panel.clone());
    }
}

fn focus(view: &EditorTextView) {
    if let Some(window) = view.window() {
        window.makeFirstResponder(Some(view));
    }
}

/// Shows in the panel how far its rewriting is, with `follow` at the end of the proposal, as it comes in.
fn refresh(view: &EditorTextView, follow: bool) {
    let shown = with(view, |session| {
        let flow = &session.flow;
        (session.panel.clone(), flow.offers(), flow.note(), flow.sheet().cloned())
    });
    if let Some((panel, offers, note, sheet)) = shown {
        panel.update(offers, note.as_ref());
        panel.show(sheet, follow);
        arrange(view);
    }
}

/// Says for VoiceOver what a request came to.
fn say(view: &EditorTextView) {
    let text = with(view, |session| match session.flow.note() {
        Some(note) => note.text,
        None => t("Vorschlag bereit").to_string(),
    });
    if let Some(text) = text {
        announce(view.mtm(), &text);
    }
}

/// The passage of a rewriting follows the text.
pub(crate) const PASSAGE: Follower =
    Follower::once(ide_core::signpost::name!("edit: rewrite"), Turn::Track, |view, _| {
        text_changed(view);
    })
    .restarting(text_changed);

fn text_changed(view: &EditorTextView) {
    track(view);
    follow_soon(view);
}

/// Has the passage of `view` follow the edits since the last call. While the rewriting is in use, the call
/// `follow_soon` asks for makes up for it.
fn track(view: &EditorTextView) {
    let document = view.document();
    let Ok(mut state) = view.ivars().around.rewrite.try_borrow_mut() else {
        return;
    };
    let Some(session) = state.session.as_mut() else { return };
    let before = session.flow.phase().clone();
    match session.passage.follow(&document) {
        Moved::Untouched => {}
        Moved::Changed => session.flow.passage_changed(false),
        Moved::Gone => session.flow.passage_changed(true),
    }
    session.stale |= *session.flow.phase() != before;
}

/// Has the panel follow the text on the next turn of the run loop, as TextKit is still processing the edit or the
/// layout that moved it.
pub(crate) fn follow_soon(view: &EditorTextView) {
    if view
        .ivars()
        .around
        .rewrite
        .try_borrow()
        .is_ok_and(|state| state.session.is_some())
    {
        view.later(sel!(ideRewriteFollow), 0.0);
    }
}

/// The text of `view` or its layout changed: the panel says so where that ended its proposal, and moves along.
pub(crate) fn follow(view: &EditorTextView) {
    track(view);
    let stale = with(view, |session| std::mem::take(&mut session.stale));
    measure(view);
    if stale == Some(true) {
        refresh(view, false);
        say(view);
    } else {
        arrange(view);
    }
}

/// The text of `view` scrolled.
pub(crate) fn scrolled(view: &EditorTextView) {
    arrange(view);
}

/// The text of `view` has another size now.
pub(crate) fn font_changed(view: &EditorTextView) {
    if let Some(panel) = panel(view) {
        panel.set_font_size(view.font_size());
        follow_soon(view);
    }
}

/// Whether `responder` is in the panel of `view`.
pub(crate) fn holds(view: &EditorTextView, responder: &NSView) -> bool {
    panel(view).is_some_and(|panel| responder.isDescendantOf(&panel))
}

/// Finds out where the passage of `view` lies in the text now, from its top to its bottom, and keeps it for the
/// scrolling: over lines a scroll just brought on screen TextKit 2 answers places it corrects only once it drew them.
fn measure(view: &EditorTextView) -> Range<f64> {
    let range = with(view, |session| session.passage.range(&view.document())).flatten();
    let extent = extent(
        view,
        &range.unwrap_or_else(|| {
            let at = view.selectedRange().location;
            at..at
        }),
    );
    with(view, |session| session.extent = extent.clone());
    extent
}

/// The top and the bottom of the UTF-16 `range` of `view`, infinite where it lies beyond the text on screen.
fn extent(view: &EditorTextView, range: &Range<usize>) -> Range<f64> {
    let visible = crate::place::visible_utf16(view);
    let end = last_shown(view, range);
    let line = |at: usize| {
        if at < visible.start {
            return f64::NEG_INFINITY..f64::NEG_INFINITY;
        }
        if at > visible.end {
            return f64::INFINITY..f64::INFINITY;
        }
        let rect = rect_of(view, at..at).unwrap_or(NSRect::ZERO);
        rect.origin.y..rect.origin.y + rect.size.height
    };
    line(range.start).start..line(end).end
}

/// The end of `range`, or that of its last line's text where it ends with a line break.
fn last_shown(view: &EditorTextView, range: &Range<usize>) -> usize {
    let document = view.document();
    let text = document.text();
    let Some(last) = range.end.checked_sub(1).filter(|last| *last >= range.start) else {
        return range.end;
    };
    let content = text
        .utf16_to_byte(last)
        .ok()
        .and_then(|byte| text.line_content(text.line_of(byte)))
        .and_then(|content| text.byte_to_utf16(content.end).ok());
    content.map_or(range.end, |end| range.end.min(end).max(range.start))
}

/// Puts the panel beside the passage within the text on screen, and the mark along the passage.
fn arrange(view: &EditorTextView) {
    let Some((panel, side, extent)) = with(view, |session| {
        (session.panel.clone(), session.side, session.extent.clone())
    }) else {
        return;
    };
    let Some((scroll, around)) = surroundings(view) else {
        return;
    };
    let seen = scroll.contentView().documentVisibleRect();
    if seen.size.height < 1.0 {
        return;
    }
    let passage = extent.start - seen.origin.y..extent.end - seen.origin.y;
    let (width, height) = (place::width(seen.size.width), seen.size.height);
    let tall = panel.fit(width, height);
    let put = |part: &NSView, x: f64, y: f64, size: NSSize| {
        let at = NSPoint::new(seen.origin.x + x, (seen.origin.y + y).round());
        part.setFrame(view.convertRect_toView(NSRect::new(at, size), Some(&around)));
    };
    let top = place::top(side, &passage, tall, height);
    put(&panel, MARGIN, top, NSSize::new(width, tall));
    let (from, to) = (passage.start.max(0.0), passage.end.min(height));
    panel.with(|views| {
        views.mark.setHidden(to <= from);
        if to > from {
            put(&views.mark, 0.0, from, NSSize::new(MARK, to - from));
        }
    });
}
