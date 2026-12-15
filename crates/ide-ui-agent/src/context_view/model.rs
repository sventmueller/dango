//! How the context breakdown divides up, without the views: each row's share and shade, the bar's spans and the
//! largest parts of each group.

use ide_thread::{ContextBreakdown, ContextGroup, ContextKind, ContextPart, ContextRow};

/// Parts listed per group before the rest is counted.
const PARTS_SHOWN: usize = 6;

/// The order the groups of parts show in.
const GROUPS: [ContextGroup; 6] = [
    ContextGroup::MemoryFile,
    ContextGroup::McpTool,
    ContextGroup::Agent,
    ContextGroup::Skill,
    ContextGroup::SystemTool,
    ContextGroup::Message,
];

/// The colour a row has in the bar and beside its name, before it becomes a system colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shade {
    Free,
    Buffer,
    Deferred,
    SystemPrompt,
    SystemTools,
    Mcp,
    Agents,
    Memory,
    Skills,
    Messages,
    Other,
}

/// The shade of `row`: by its kind, and for content by its id.
pub(crate) fn shade(row: &ContextRow) -> Shade {
    match row.kind {
        ContextKind::Free => return Shade::Free,
        ContextKind::Buffer => return Shade::Buffer,
        ContextKind::Deferred => return Shade::Deferred,
        ContextKind::Used => {}
    }
    match row.id.as_deref() {
        Some("system_prompt") => Shade::SystemPrompt,
        Some("system_tools") => Shade::SystemTools,
        Some("mcp_tools" | "mcp_instructions") => Shade::Mcp,
        Some("custom_agents") => Shade::Agents,
        Some("memory_files") => Shade::Memory,
        Some("skills") => Shade::Skills,
        Some("messages") => Shade::Messages,
        _ => Shade::Other,
    }
}

/// `tokens` as a share of `breakdown`'s window, which counts as at least one token.
pub(crate) fn share(breakdown: &ContextBreakdown, tokens: u64) -> f64 {
    tokens as f64 / breakdown.size.max(1) as f64
}

/// The rows the bar draws, with their shares in order: those in the window that hold anything.
pub(crate) fn segments(breakdown: &ContextBreakdown) -> Vec<(f64, &ContextRow)> {
    breakdown
        .rows
        .iter()
        .filter(|r| r.kind != ContextKind::Deferred && r.tokens > 0)
        .map(|r| (share(breakdown, r.tokens), r))
        .collect()
}

/// Where compacting by itself starts, as a share of the window.
pub(crate) fn compact_mark(breakdown: &ContextBreakdown) -> Option<f64> {
    breakdown.auto_compact_at.map(|at| share(breakdown, at))
}

/// The start and width of each of `shares` laid side by side from `x` across `width`.
pub(crate) fn spans(shares: impl IntoIterator<Item = f64>, x: f64, width: f64) -> Vec<(f64, f64)> {
    let mut at = x;
    shares
        .into_iter()
        .map(|share| {
            let span = (share * width).max(0.0);
            let start = at;
            at += span;
            (start, span)
        })
        .collect()
}

/// Where the mark at `mark` stands, one point wide and centred, in a bar from `x` across `width`; none outside it.
pub(crate) fn mark_start(mark: Option<f64>, x: f64, width: f64) -> Option<f64> {
    mark.filter(|m| (0.0..=1.0).contains(m)).map(|m| x + m * width - 0.5)
}

/// The groups that have parts, each with its largest parts, at most `PARTS_SHOWN`, and how many more it has.
pub(crate) fn groups(breakdown: &ContextBreakdown) -> Vec<(ContextGroup, Vec<&ContextPart>, usize)> {
    GROUPS
        .into_iter()
        .filter_map(|group| {
            let mut parts: Vec<&ContextPart> = breakdown.parts.iter().filter(|p| p.group == group).collect();
            if parts.is_empty() {
                return None;
            }
            parts.sort_by_key(|p| std::cmp::Reverse(p.tokens));
            let rest = parts.len().saturating_sub(PARTS_SHOWN);
            parts.truncate(PARTS_SHOWN);
            Some((group, parts, rest))
        })
        .collect()
}

/// Whether `cost` is above nothing but below the smallest step `dollars` shows.
pub(crate) fn below_smallest(cost: f64) -> bool {
    cost > 0.0 && cost < SMALLEST
}

/// The smallest amount `dollars` shows.
pub(crate) const SMALLEST: f64 = 0.001;

#[cfg(test)]
mod tests;
