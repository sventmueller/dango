//! A subagent's card: what it is to do, how far it got and what it used, and its own timeline once opened.

use ide_thread::{EntryId, Lane, Subagent, TaskStatus, ToolCall, ToolView};
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSColor, NSView};
use splat_i18n::{t, tf};

use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::util::{activate, pin_edges};

use super::super::format;
use super::super::markdown::Tone;
use super::super::style;
use super::super::ui;
use super::{Ctx, Part, build, disclosure, head, markdown_text, output_text, pack};

mod model;

/// How far a subagent's timeline is set in.
const INDENT: f64 = 14.0;

pub fn status_text(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => t("Wartet"),
        TaskStatus::Running => t("Läuft"),
        TaskStatus::Paused => t("Pausiert"),
        TaskStatus::Completed => t("Fertig"),
        TaskStatus::Failed => t("Fehlgeschlagen"),
        TaskStatus::Stopped => t("Gestoppt"),
    }
}

/// The facts of a subagent on one line: status, running time, tokens, tool calls and the last tool.
pub(super) fn facts(ctx: &Ctx<'_>, sub: &Subagent) -> String {
    let mut parts = vec![status_text(sub.status).to_string()];
    let elapsed = model::running_time(sub, super::since(ctx, sub.started));
    parts.push(format::elapsed(elapsed));
    if sub.tokens > 0 {
        parts.push(tf("{} Tokens", &[&format::tokens(sub.tokens)]));
    }
    if sub.tool_uses > 0 {
        parts.push(tf("{} Werkzeugaufrufe", &[&sub.tool_uses.to_string()]));
    }
    if let Some(tool) = &sub.last_tool {
        parts.push(tf("zuletzt {}", &[tool]));
    }
    parts.join(" · ")
}

pub(super) fn card(ctx: &Ctx<'_>, id: EntryId, call: &ToolCall) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let ToolView::Agent {
        description,
        agent_type,
        ..
    } = &call.view
    else {
        return ui::label(mtm, &call.title, &style::chat_body(), &paint::text())
            .into_super()
            .into_super();
    };
    let sub = ctx.thread.subagent(&call.call_id);
    let name = agent_type.clone().unwrap_or_else(|| call.name.clone());
    let running = sub.is_some_and(|s| s.status == TaskStatus::Running);
    let mut trailing: Vec<Retained<NSView>> = Vec::new();
    if running {
        trailing.push(ui::spinner(mtm).into_super());
    }
    if sub.is_some_and(model::stoppable) {
        trailing.push(
            ui::button(mtm, t("Stopp"), ctx.target, sel!(ideAgentStopTask:), pack(id, 0))
                .into_super()
                .into_super(),
        );
    }
    let refs: Vec<&NSView> = trailing.iter().map(|v| &**v).collect();
    let mut parts: Vec<Retained<NSView>> = vec![head(ctx, &name, description, &refs).into_super()];
    if let Some(sub) = sub {
        parts.push(facts_line(ctx, sub));
        if let Some(summary) = model::progress(sub) {
            parts.push(
                ui::wrapping(mtm, summary, &style::chat_small(), &paint::text_muted(), ctx.width)
                    .into_super()
                    .into_super(),
            );
        }
    }
    let lane = Lane::Subagent(call.call_id.clone());
    let count = ctx
        .thread
        .entries(&lane)
        .iter()
        .filter(|entry| !crate::cards::hooks::is_hidden_hook(entry))
        .count();
    if count > 0 {
        let open = ctx.is_open(id, Part::Subagent);
        let chevron = disclosure(ctx, id, Part::Subagent);
        let title = tf("Verlauf · {} Einträge", &[&count.to_string()]);
        let link = ui::link(
            mtm,
            &title,
            ctx.target,
            sel!(ideAgentToggle:),
            pack(id, Part::Subagent as u8),
        );
        let spacer = ui::spacer(mtm);
        parts.push(ui::row(mtm, 2.0, &[&chevron, &link, &spacer]).into_super());
        if open {
            parts.push(nested(ctx, &lane));
        } else {
            let asks = model::waiting(ctx.thread, &lane);
            let inner = Ctx {
                nested: true,
                ..ctx.narrower(0.0)
            };
            parts.extend(asks.into_iter().map(|entry| build(&inner, entry)));
        }
    }
    let report = model::report(sub, || call.output.as_ref().map(output_text));
    // The opened timeline ends with the same report.
    let shown = count == 0 || !ctx.is_open(id, Part::Subagent);
    if let Some(report) = report.filter(|r| shown && !r.trim().is_empty()) {
        parts.push(markdown_text(ctx, &report, Tone::Primary).as_view());
    }
    let refs: Vec<&NSView> = parts.iter().map(|v| &**v).collect();
    ui::column(mtm, 5.0, &refs).into_super()
}

fn facts_line(ctx: &Ctx<'_>, sub: &Subagent) -> Retained<NSView> {
    let color = match sub.status {
        TaskStatus::Failed => paint::red(),
        TaskStatus::Stopped => paint::orange(),
        _ => paint::text_muted(),
    };
    ui::label(ctx.mtm, &facts(ctx, sub), &style::chat_small(), &color)
        .into_super()
        .into_super()
}

/// The subagent's own timeline, set in behind a line, its latest entries only.
fn nested(ctx: &Ctx<'_>, lane: &Lane) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let inner = Ctx {
        nested: true,
        ..ctx.narrower(style::chat(INDENT) + 2.0)
    };
    let entries: Vec<_> = ctx
        .thread
        .entries(lane)
        .iter()
        .filter(|entry| !crate::cards::hooks::is_hidden_hook(entry))
        .cloned()
        .collect();
    let skipped = model::skipped(entries.len());
    let mut cards: Vec<Retained<NSView>> = Vec::new();
    if skipped > 0 {
        cards.push(
            ui::label(
                mtm,
                &tf("{} frühere Einträge ausgeblendet", &[&skipped.to_string()]),
                &style::chat_small(),
                &paint::text_faint(),
            )
            .into_super()
            .into_super(),
        );
    }
    for entry in &entries[skipped..] {
        cards.push(build(&inner, entry));
    }
    let refs: Vec<&NSView> = cards.iter().map(|v| &**v).collect();
    let column = ui::column(mtm, 8.0, &refs);
    let bar = ui::framed(
        mtm,
        &column,
        &NSColor::clearColor(),
        Some(&NSColor::clearColor()),
        0.0,
        ui::insets(2.0, INDENT, 2.0, 0.0),
    );
    let line = build::bare_box(mtm);
    let holder = NSView::new(mtm);
    holder.setTranslatesAutoresizingMaskIntoConstraints(false);
    holder.addSubview(&bar);
    holder.addSubview(&line);
    line.setFillColor(&paint::border());
    line.setBorderWidth(0.0);
    pin_edges(&bar, &holder);
    activate([
        line.leadingAnchor()
            .constraintEqualToAnchor_constant(&holder.leadingAnchor(), style::chat(3.0)),
        line.widthAnchor().constraintEqualToConstant(2.0),
        line.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        line.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
    ]);
    holder
}
