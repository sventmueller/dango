//! The status line under the composer: how full the context is, compaction, retries and the last error on the left,
//! what the session cost or how much of the plan is used on the right.

use std::cell::Cell;

use ide_thread::{EntryKind, Lane, Notice, Thread};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSBezierPath, NSColor, NSStackView, NSTextField, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::format;
use super::style;
use super::ui;
use crate::AgentKey;
use crate::context_view::ContextGauges;
use crate::usage::Usage as PlanUsage;
use ide_ui_common::paint;
use ide_ui_common::util::{guarded, ns};

#[derive(Default)]
pub(crate) struct RingIvars {
    fraction: Cell<f64>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `ContextRing` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentContextRing"]
    #[ivars = RingIvars]
    pub(crate) struct ContextRing;

    unsafe impl NSObjectProtocol for ContextRing {}

    impl ContextRing {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            guarded((), || {
                let bounds = self.bounds();
                let inset = 1.5;
                let rect = NSRect::new(
                    NSPoint::new(bounds.origin.x + inset, bounds.origin.y + inset),
                    NSSize::new(bounds.size.width - 2.0 * inset, bounds.size.height - 2.0 * inset),
                );
                let track = NSBezierPath::bezierPathWithOvalInRect(rect);
                track.setLineWidth(2.0);
                paint::faint_ground().setStroke();
                track.stroke();
                let fraction = self.ivars().fraction.get().clamp(0.0, 1.0);
                if fraction <= 0.0 {
                    return;
                }
                let center = NSPoint::new(rect.origin.x + rect.size.width / 2.0, rect.origin.y + rect.size.height / 2.0);
                let arc = NSBezierPath::bezierPath();
                arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                    center,
                    rect.size.width / 2.0,
                    90.0,
                    90.0 - 360.0 * fraction,
                    true,
                );
                arc.setLineWidth(2.0);
                let color = if fraction > 0.8 {
                    paint::orange()
                } else {
                    paint::text_muted()
                };
                color.setStroke();
                arc.stroke();
            });
        }
    }
);

/// The side of the ring at the default text size.
const RING: f64 = 13.0;

impl ContextRing {
    fn new(mtm: MainThreadMarker) -> Retained<ContextRing> {
        let this = Self::alloc(mtm).set_ivars(RingIvars::default());
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let ring: Retained<ContextRing> = unsafe { msg_send![super(this), init] };
        ui::fixed_width(&ring, style::chat(RING));
        ui::fixed_height(&ring, style::chat(RING));
        ring
    }

    fn set(&self, fraction: f64) {
        if (self.ivars().fraction.get() - fraction).abs() > 0.001 {
            self.ivars().fraction.set(fraction);
            self.setNeedsDisplay(true);
        }
    }
}

pub(crate) struct StatusLine {
    pub(crate) view: Retained<NSStackView>,
    /// Opens the context's breakdown from the ring and its text.
    gauge: Retained<objc2_app_kit::NSButton>,
    ring: Retained<ContextRing>,
    context: Retained<NSTextField>,
    cost: Retained<NSTextField>,
    activity: Retained<NSTextField>,
    problem: Retained<NSTextField>,
}

impl StatusLine {
    /// The status line of the agent tab with `key`, whose context gauge joins the tabs' `gauges`, with the line of
    /// the composer's dictation where the app has one; a click on the gauge goes to `target`.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        key: AgentKey,
        gauges: &ContextGauges,
        dictation: Option<&NSTextField>,
        target: &AnyObject,
    ) -> StatusLine {
        let ring = ContextRing::new(mtm);
        let small = |color: Retained<NSColor>| {
            let label = ui::label(mtm, "", &style::chat_small(), &color);
            ui::hug(&label);
            label
        };
        let context = small(paint::text_muted());
        let cost = small(paint::text_muted());
        let activity = small(paint::text_muted());
        let problem = ui::label(mtm, "", &style::chat_small(), &paint::red());
        let spacer = ui::spacer(mtm);
        // What the session holds and does on the left, what it costs or how much of the plan is used on the right.
        let view = ui::row(mtm, 6.0, &[&ring, &context, &activity, &problem, &spacer, &cost]);
        ui::keep_spacing(&view, 6.0);
        ui::keep_insets(&view, ui::insets(0.0, 4.0, 0.0, 4.0));
        if let Some(line) = dictation {
            view.insertArrangedSubview_atIndex(line, 3);
        }
        view.setAccessibilityElement(true);
        view.setAccessibilityRole(Some(ide_ui_common::constant!(objc2_app_kit::NSAccessibilityGroupRole)));
        view.setAccessibilityLabel(Some(&ns(t("Status"))));
        let gauge = super::context_view::gauge(gauges, mtm, key, &view, &ring, &context, target);
        StatusLine {
            view,
            gauge,
            ring,
            context,
            cost,
            activity,
            problem,
        }
    }

    /// Takes the text size the user chose for the agent tabs.
    pub(crate) fn text_size_changed(&self) {
        for label in [&self.context, &self.cost, &self.activity, &self.problem] {
            label.setFont(Some(&style::chat_small()));
        }
        let side = Some(style::chat(RING));
        ui::resize(&self.ring, side, side);
        self.ring.setNeedsDisplay(true);
    }

    /// Shows the state of `thread`, with what `plan` knows of the plan's usage and the breakdown on view among
    /// the `gauges`.
    pub(crate) fn show(&self, plan: &PlanUsage, gauges: &ContextGauges, thread: &Thread, account: &str) {
        let usage = thread.usage();
        match (usage.context_used, usage.context_size) {
            (Some(used), Some(size)) if size > 0 => {
                let fraction = used as f64 / size as f64;
                self.ring.set(fraction);
                self.ring.setHidden(false);
                set_text(
                    &self.context,
                    &tf("{} % Kontext", &[&format!("{:.0}", (fraction * 100.0).min(100.0))]),
                );
                set_tip(
                    &self.context,
                    Some(&tf("{} von {} Tokens", &[&format::tokens(used), &format::tokens(size)])),
                );
            }
            (Some(used), None) => {
                self.ring.setHidden(true);
                set_text(&self.context, &tf("{} Tokens Kontext", &[&format::tokens(used)]));
            }
            _ => {
                self.ring.setHidden(true);
                let reported = super::context_view::token_text(usage);
                let (text, tip) = reported.map_or((String::new(), None), |(text, tip)| (text, Some(tip)));
                set_text(&self.context, &text);
                set_tip(&self.context, tip.as_deref());
            }
        }
        let (cost, details) = super::context_view::spend_text(plan, thread, account);
        set_text(&self.cost, &cost);
        set_tip(&self.cost, details.as_deref());
        super::context_view::follow(gauges, &self.gauge, usage);
        let (activity, problem) = turn_notes(thread);
        set_text(&self.activity, &activity);
        set_text(&self.problem, &problem);
        let summary = [
            self.context.stringValue().to_string(),
            self.cost.stringValue().to_string(),
            activity,
            problem,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        let value = ns(&summary);
        // SAFETY: A string is a valid accessibility value of a group.
        unsafe { self.view.setAccessibilityValue(Some(&value)) };
    }
}

/// Shows `text` on `label`, whose layout and drawing an unchanged text does not disturb.
fn set_text(label: &NSTextField, text: &str) {
    let text = ns(text);
    if *label.stringValue() != *text {
        label.setStringValue(&text);
    }
}

fn set_tip(label: &NSTextField, tip: Option<&str>) {
    let tip = tip.map(ns);
    if label.toolTip() != tip {
        label.setToolTip(tip.as_deref());
    }
}

/// What the current turn is doing beyond its answer, and its last error: from the notices since the last message the
/// user sent.
fn turn_notes(thread: &Thread) -> (String, String) {
    let entries = thread.entries(&Lane::Main);
    let start = entries
        .iter()
        .rposition(|e| matches!(e.kind, EntryKind::UserMessage(_)))
        .unwrap_or(0);
    let mut activity = Vec::new();
    let mut problem = String::new();
    // A long turn compacts again and again; the line names the last time, the transcript each one.
    let compacted = entries[start..].iter().rev().find_map(|entry| match &entry.kind {
        EntryKind::Notice(notice @ Notice::Compaction { .. }) => notice.freed_tokens(),
        _ => None,
    });
    activity.extend(compacted.map(|freed| tf("Verdichtet · {} Tokens frei", &[&format::tokens(freed)])));
    for entry in &entries[start..] {
        let EntryKind::Notice(notice) = &entry.kind else {
            continue;
        };
        match notice {
            Notice::Retrying {
                attempt, max_attempts, ..
            } if thread.status() != ide_thread::Status::Idle => {
                activity.push(tf(
                    "Wiederhole … (Versuch {} von {})",
                    &[&(attempt + 1).to_string(), &max_attempts.to_string()],
                ));
            }
            Notice::Error { .. } => problem = super::cards::summary(thread, entry),
            _ => {}
        }
    }
    (activity.join(" · "), problem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_thread::{ThreadId, Update};

    fn compacted(thread: &mut Thread, before: u64, after: u64) {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: None,
            at: std::time::UNIX_EPOCH,
            entry: EntryKind::Notice(Notice::Compaction {
                manual: false,
                tokens_before: before,
                tokens_after: Some(after),
            }),
        });
    }

    #[test]
    fn a_turn_that_compacts_again_and_again_names_its_last_compaction_once() {
        let mut thread = Thread::new(ThreadId::from("t"), "claude", "/tmp");
        compacted(&mut thread, 366_860, 30_150);
        compacted(&mut thread, 367_252, 27_122);
        compacted(&mut thread, 367_611, 23_630);
        assert_eq!(turn_notes(&thread).0, "Verdichtet · 344 k Tokens frei");
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
