//! The entries of the conversation as views, but for the cards the user decides on, which `card` draws.

use ide_central::model::card::TaskFace;
use ide_central::model::draft::size;
use ide_central::model::talk::{Remark, remark};
use ide_central::wire::{DraftAttachment, ProjectRef, Said, SettingsPage, TalkEntry, Task};
use ide_ui_agent_cards::text::CardText;
use ide_ui_agent_kit::markdown::{self, Tone};
use ide_ui_agent_kit::{State, format, style, ui};
use ide_ui_common::paint;
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAccessibility, NSFont, NSTextAlignment, NSView};
use splat_i18n::{t, tf};

use super::{HubView, items, parts};

/// What an entry is drawn with.
pub(super) struct Ctx<'a> {
    pub(super) mtm: MainThreadMarker,
    pub(super) kit: &'a State,
    /// Who answers the buttons.
    pub(super) target: &'a HubView,
    /// The width of the column now.
    pub(super) width: f64,
    /// Whether the text an entry folds away shows.
    pub(super) is_open: bool,
    /// Whether the user can ask again what this entry says went wrong.
    pub(super) may_repeat: bool,
}

/// An entry that is drawn; its text where more of it is still to come.
pub(super) struct Drawn {
    pub(super) view: Retained<NSView>,
    pub(super) writes: Option<Retained<CardText>>,
}

impl From<Retained<NSView>> for Drawn {
    fn from(view: Retained<NSView>) -> Drawn {
        Drawn { view, writes: None }
    }
}

fn tag(entry: &TalkEntry) -> isize {
    isize::try_from(entry.id).unwrap_or(-1)
}

/// The view of `entry`; none for one that says nothing yet and for a card.
pub(super) fn draw(ctx: &Ctx<'_>, entry: &TalkEntry) -> Option<Drawn> {
    let drawn: Drawn = match &entry.said {
        Said::User {
            text, project, files, ..
        } => user(ctx, entry.id, (text, files), project.as_ref()).into(),
        Said::Agent { text, .. } if text.is_empty() => return None,
        Said::Agent { text, agent, writes } => answer(ctx, text, agent, *writes),
        Said::Task(task) => self::task(ctx, tag(entry), task).into(),
        Said::Found { connection, text, .. } => {
            let words = tf("Ergebnis aus {}", &[connection]);
            folded(ctx, tag(entry), &words, "magnifyingglass", text).into()
        }
        Said::Anew { summary } if !summary.is_empty() => {
            let words = remark(&entry.said)?;
            folded(ctx, tag(entry), &words.text, words.symbol, summary).into()
        }
        Said::Card(_) => return None,
        said => noted(ctx, tag(entry), said, &remark(said)?).into(),
    };
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(entry.at);
    drawn.view.setToolTip(Some(&ns(&format::time_of_day(at))));
    Some(drawn)
}

/// What the user said, what they attached below it and the project they picked, each at the trailing edge.
fn user(
    ctx: &Ctx<'_>,
    entry: u64,
    (text, files): (&str, &[DraftAttachment]),
    project: Option<&ProjectRef>,
) -> Retained<NSView> {
    let mut parts: Vec<Retained<NSView>> = Vec::new();
    // A message of files alone has no words.
    if !text.is_empty() {
        let bubble = parts::bubble(ctx.mtm, text);
        ui::group(&bubble, &tf("Du: {}", &[text]));
        parts.push(bubble);
    }
    for (place, file) in files.iter().enumerate() {
        let action: (&AnyObject, _) = (ctx.target, sel!(ideHubFile:));
        let named = (file.name.as_str(), size(file.size));
        parts.push(parts::file(ctx.mtm, named, action, items::file_tag(entry, place)));
    }
    if let Some(project) = project {
        let words = tf("Für {}", &[&project.name]);
        let label = ui::label(ctx.mtm, &words, &style::chat_small(), &paint::text_muted());
        label.setAlignment(NSTextAlignment::Right);
        parts.push(up(label));
    }
    let views: Vec<&NSView> = parts.iter().map(|part| &**part).collect();
    match views.as_slice() {
        [_] => parts.remove(0),
        _ => Retained::into_super(ui::column(ctx.mtm, 3.0, &views)),
    }
}

fn answer(ctx: &Ctx<'_>, text: &str, agent: &str, writes: bool) -> Drawn {
    let view = if writes {
        CardText::streaming(ctx.mtm, &ctx.kit.figures(), text, ctx.width, Tone::Primary)
    } else {
        let laid = markdown::render(ctx.mtm, text, style::chat(style::BODY), Tone::Primary);
        CardText::new(ctx.mtm, &laid, ctx.width, true)
    };
    view.setAccessibilityLabel(Some(&ns(&tf("Antwort von {}", &[agent]))));
    view.setDelegate(Some(ProtocolObject::from_ref(ctx.target)));
    Drawn {
        view: view.as_view(),
        writes: writes.then_some(view),
    }
}

fn task(ctx: &Ctx<'_>, tag: isize, task: &Task) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let face = TaskFace::of(task);
    let tint = if face.fails { paint::red() } else { paint::icon_muted() };
    let icon = ui::icon(mtm, face.symbol, "", style::chat(16.0), &tint);
    icon.setAccessibilityElement(false);
    let title = ui::label(
        mtm,
        &face.title,
        &NSFont::boldSystemFontOfSize(style::chat(style::BODY)),
        &paint::text(),
    );
    title.setToolTip(Some(&ns(&task.text)));
    let below = ui::label(mtm, &face.below, &style::chat_small(), &paint::text_muted());
    let mut lines: Vec<Retained<NSView>> = vec![up(title), up(below)];
    if !face.line.is_empty() {
        let line = ui::label(mtm, &face.line, &style::chat_small(), &paint::text_muted());
        line.setToolTip(Some(&ns(&face.line)));
        lines.push(up(line));
    }
    let lines: Vec<&NSView> = lines.iter().map(|line| &**line).collect();
    let texts = ui::column(mtm, 2.0, &lines);
    let across = objc2_app_kit::NSLayoutConstraintOrientation::Horizontal;
    texts.setHuggingPriority_forOrientation(1.0, across);
    for line in &lines {
        line.setContentHuggingPriority_forOrientation(1.0, across);
    }
    ui::hug(&icon);
    let row = ui::row(mtm, 10.0, &[&icon, &texts]);
    row.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    if face.opens {
        let action: (&AnyObject, _) = (ctx.target, sel!(ideHubOpenTask:));
        row.addArrangedSubview(&parts::push(mtm, t("Öffnen"), &face.title, action, tag));
    }
    let card = parts::card(mtm, &row);
    ui::group(&card, &[&*face.title, &face.below, &face.line].join(", "));
    card
}

fn up(field: Retained<objc2_app_kit::NSTextField>) -> Retained<NSView> {
    Retained::into_super(Retained::into_super(field))
}

/// A line that stands for `text`, which shows below it on request.
fn folded(ctx: &Ctx<'_>, tag: isize, words: &str, symbol: &str, text: &str) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let line = parts::wrapping(mtm, words, &style::chat_small(), &paint::text_muted());
    let title = if ctx.is_open { t("Ausblenden") } else { t("Anzeigen") };
    let toggle = ui::link(mtm, title, ctx.target, sel!(ideHubFold:), tag);
    ide_ui_common::util::set_label(&toggle, Some(&tf("{}: {}", &[title, words])));
    ui::hug(&toggle);
    let head = parts::with_symbol(mtm, (symbol, &paint::icon_muted()), &line);
    head.addArrangedSubview(&toggle);
    if !ctx.is_open {
        return Retained::into_super(head);
    }
    let shown = markdown::plain(text, &style::chat_small(), &paint::text());
    let content = CardText::new(mtm, &shown, ctx.width - 26.0, true);
    let card = parts::card(mtm, &content);
    Retained::into_super(ui::column(mtm, 6.0, &[&head, &card]))
}

/// A line of its own, with the way on where there is one.
fn noted(ctx: &Ctx<'_>, tag: isize, said: &Said, remark: &Remark) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let is_notice = matches!(said, Said::Notice { .. });
    let color = if is_notice { paint::text() } else { paint::text_muted() };
    let tint = if remark.fails {
        paint::red()
    } else {
        paint::icon_muted()
    };
    let words = parts::wrapping(mtm, &remark.text, &style::chat_small(), &color);
    let line = parts::with_symbol(mtm, (remark.symbol, &tint), &words);
    let mut ways = Vec::new();
    if matches!(said, Said::Noted { .. }) {
        ways.push(ui::link(
            mtm,
            t("Gedächtnis öffnen"),
            ctx.target,
            sel!(ideHubMemory:),
            tag,
        ));
    }
    if matches!(said, Said::Drafted { .. }) {
        let open = ui::link(mtm, t("Entwurf öffnen"), ctx.target, sel!(ideHubDraft:), tag);
        ide_ui_common::util::set_label(&open, Some(&tf("{}: {}", &[t("Entwurf öffnen"), &remark.text])));
        ways.push(open);
    }
    if let Said::Barred { page, .. } = said {
        let title = match page {
            SettingsPage::MacSources => Some(t("Quellen des Macs einstellen …")),
            SettingsPage::Connectors => Some(t("Dienste einstellen …")),
            SettingsPage::Central => Some(t("Zentrale einstellen …")),
            SettingsPage::Unknown => None,
        };
        ways.extend(title.map(|title| ui::link(mtm, title, ctx.target, sel!(ideHubBarred:), tag)));
    }
    if is_notice && ctx.may_repeat {
        ways.push(ui::link(mtm, t("Erneut senden"), ctx.target, sel!(ideHubRepeat:), tag));
        ways.push(ui::link(
            mtm,
            t("Agent und Modell …"),
            ctx.target,
            sel!(ideHubSettings:),
            tag,
        ));
    }
    if ways.is_empty() {
        return Retained::into_super(line);
    }
    let ways: Vec<&NSView> = ways.iter().map(|way| &***way as &NSView).collect();
    let ways = ui::row(mtm, 14.0, &ways);
    ways.setEdgeInsets(ui::insets(0.0, style::chat(22.0), 0.0, 0.0));
    let both = ide_ui_common::build::column(mtm, style::chat(4.0), &[]);
    ui::add_full_width(&both, &line);
    both.addArrangedSubview(&ways);
    Retained::into_super(both)
}

/// The day the entries below it are from.
pub(super) fn day(mtm: MainThreadMarker, words: &str) -> Retained<NSView> {
    let label = ui::label(mtm, words, &style::chat_small(), &paint::text_faint());
    label.setAlignment(NSTextAlignment::Center);
    up(label)
}

/// What stands at the end while the agent works and nothing of its answer shows yet.
pub(super) fn working(mtm: MainThreadMarker) -> Retained<NSView> {
    let words = t("Die Zentrale arbeitet …");
    let label = ui::label(mtm, words, &style::chat_small(), &paint::text_muted());
    let row = ui::row(mtm, 8.0, &[&ui::spinner(mtm), &label, &ui::spacer(mtm)]);
    ui::group(&row, words);
    Retained::into_super(row)
}

/// The way to what was said before the first entry.
pub(super) fn earlier(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSView> {
    let link = ui::link(mtm, t("Frühere Nachrichten laden"), target, sel!(ideHubEarlier:), 0);
    Retained::into_super(ui::row(mtm, 0.0, &[&ui::spacer(mtm), &link, &ui::spacer(mtm)]))
}
