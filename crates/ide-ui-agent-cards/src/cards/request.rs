//! What the agent asks the user: permission to run a tool, questions with options, approval of a plan.

use ide_thread::shell::{self, AlwaysAsk, Destructive};
use ide_thread::{
    Decision, EntryId, EntryKind, Lane, PermissionOption, PermissionRequest, PlanApproval, Question, QuestionItem,
    RequestState, RuleScope, Subagent, ToolView,
};
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBorderType, NSButton, NSButtonType, NSColor, NSFont, NSScrollView, NSStackView, NSTextField,
    NSTextView, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use serde_json::Value;
use splat_i18n::{t, tf};

use super::super::format;
use super::super::markdown::Tone;
use super::super::plan;
use super::super::style;
use super::super::text::CardText;
use super::super::ui;
use super::{Ctx, Part, disclosure, markdown_text, pack};
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::util::ns;

/// What a permission card's buttons send in their tag beside the entry.
pub const ALLOW_ONCE: u8 = 1;
/// The tag of allowing always, with the rule the request suggests.
pub const ALLOW_ALWAYS: u8 = 2;
pub const DENY: u8 = 3;
/// The tag of refusing and keeping a rule that refuses such calls from then on; never the default.
pub const DENY_ALWAYS: u8 = 4;

/// How much of a rule the button that stores it shows; its tooltip shows all of it.
const RULE_LENGTH: usize = 48;

/// What a plan's answer buttons send in their tag beside the entry.
pub const PLAN_APPROVE: u8 = 1;
/// The tag of the button that sends the plan back with the user's comments.
pub const PLAN_REVISE: u8 = 2;
pub const PLAN_REJECT: u8 = 3;
/// Where "Kommentieren" takes the marked passage from, as its tag says beside the entry.
pub const PLAN_IN_CARD: u8 = 0;
/// The tag of "Kommentieren" in the plan's document tab.
pub const PLAN_IN_DOC: u8 = 1;

/// The text the user edits before allowing: a command as such, other input as JSON.
pub fn editable_input(tool: &str, input: &Value) -> String {
    match edited_field(tool, input)
        .and_then(|field| input.get(field))
        .and_then(Value::as_str)
    {
        Some(text) => text.to_string(),
        None => serde_json::to_string_pretty(input).unwrap_or_default(),
    }
}

/// The field of `input` the user edits as plain text: the command, the new text of an edit, the content written.
fn edited_field(tool: &str, input: &Value) -> Option<&'static str> {
    let field = match tool {
        "Bash" => "command",
        "Edit" => "new_string",
        "Write" => "content",
        _ => return None,
    };
    input.get(field).and_then(Value::as_str).map(|_| field)
}

/// What the user edits before allowing, as the editor's caption.
pub fn edited_caption(tool: &str, input: &Value) -> Option<&'static str> {
    match edited_field(tool, input)? {
        "new_string" => Some(t("Ersetzt durch – vor dem Erlauben änderbar")),
        "content" => Some(t("Neuer Inhalt – vor dem Erlauben änderbar")),
        _ => None,
    }
}

/// The input the edited text stands for; `None` when it is not valid.
pub fn edited_input(tool: &str, original: &Value, text: &str) -> Option<Value> {
    match edited_field(tool, original) {
        Some(field) => {
            let mut input = original.clone();
            input[field] = Value::from(text);
            Some(input)
        }
        None => match serde_json::from_str(text) {
            Ok(input @ Value::Object(_)) => Some(input),
            Ok(_) | Err(_) => None,
        },
    }
}

/// Why the request's command needs a question every time, if it does: the command of the input, or for an agent that
/// names it only there, of the title, which may be prose and so counts only for a destructive git command in it.
pub fn always_asks(request: &PermissionRequest) -> Option<AlwaysAsk> {
    match shell::command_of(&request.input) {
        Some(_) => shell::always_asks_input(&request.input),
        None => shell::destructive_git(request.title.as_deref()?).map(AlwaysAsk::Destructive),
    }
}

/// Where a stored rule applies, as the user reads it.
pub fn scope_name(scope: &RuleScope) -> String {
    match scope {
        RuleScope::Session => t("diese Sitzung").to_string(),
        RuleScope::ProjectLocal => t("dieses Projekt, nur für dich").to_string(),
        RuleScope::Project => t("dieses Projekt").to_string(),
        RuleScope::User => t("alle Projekte").to_string(),
        RuleScope::Other(other) => other.clone(),
        RuleScope::Unknown(scope) => scope.kind().to_owned(),
    }
}

pub fn permission(ctx: &Ctx<'_>, id: EntryId, request: &PermissionRequest) -> Retained<NSView> {
    match &request.state {
        RequestState::Pending => pending_permission(ctx, id, request),
        RequestState::Decided(decision) => {
            let (symbol, color, text) = match decision {
                Decision::Allowed { always, edited } => {
                    let mut text = tf("{} erlaubt", &[&request.tool_name]);
                    if *edited {
                        text.push_str(&format!(" · {}", t("bearbeitet")));
                    }
                    if *always {
                        text.push_str(&format!(" · {}", t("Regel gespeichert")));
                    }
                    ("checkmark.shield", paint::green(), text)
                }
                Decision::Denied { message } => {
                    let mut text = tf("{} abgelehnt", &[&request.tool_name]);
                    if let Some(message) = message.as_ref().filter(|m| !m.is_empty()) {
                        text.push_str(&format!(" · {message}"));
                    }
                    ("xmark.shield", paint::red(), text)
                }
                _ => ("shield", paint::text_muted(), t("Entschieden").to_string()),
            };
            status_line(ctx, symbol, &color, &text)
        }
        RequestState::Withdrawn => status_line(
            ctx,
            "shield.slash",
            &paint::text_faint(),
            &tf("Anfrage für {} zurückgezogen", &[&request.tool_name]),
        ),
        RequestState::Unknown(_) => status_line(ctx, "shield", &paint::text_muted(), t("Entschieden")),
    }
}

fn status_line(ctx: &Ctx<'_>, symbol: &str, color: &NSColor, text: &str) -> Retained<NSView> {
    let icon = ui::icon(ctx.mtm, symbol, text, style::chat(11.0), color);
    let label = ui::label(ctx.mtm, text, &style::chat_small(), &paint::text_muted());
    let spacer = ui::spacer(ctx.mtm);
    ui::row(ctx.mtm, 5.0, &[&icon, &label, &spacer]).into_super()
}

/// The line in the timeline for the request `what`, which its pinned card takes the answer to.
pub fn waits_below(ctx: &Ctx<'_>, what: &str) -> Retained<NSView> {
    let text = format!("{what} · {}", t("Wartet auf dich"));
    status_line(ctx, "arrow.down.circle", &paint::orange(), &text)
}

/// The pinned line of a plan that waits, whose text and answers are in the timeline and in its document.
pub fn pinned_plan(ctx: &Ctx<'_>, id: EntryId) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let icon = ui::icon(
        mtm,
        "list.bullet.clipboard",
        t("Plan"),
        style::chat(13.0),
        &paint::accent(),
    );
    let title = ui::label(
        mtm,
        t("Plan zur Freigabe"),
        &style::bold(style::chat(style::BODY)),
        &paint::text(),
    );
    let open = ui::link(
        mtm,
        t("Als Dokument öffnen"),
        ctx.target,
        sel!(ideAgentPlanOpen:),
        pack(id, 0),
    );
    let row = ui::row(mtm, 6.0, &[&icon, &title, &ui::spacer(mtm), &open]);
    ui::framed(mtm, &row, &paint::accent(), None, 8.0, ui::insets(8.0, 12.0, 8.0, 12.0)).into_super()
}

fn pending_permission(ctx: &Ctx<'_>, id: EntryId, request: &PermissionRequest) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let inner = ctx.width - 2.0 - style::chat(24.0);
    let call = request
        .tool_call
        .as_deref()
        .and_then(|key| ctx.thread.entry_by_key(key));
    let subagent = call
        .and_then(|entry| ctx.thread.place(entry.id))
        .and_then(|(lane, _)| match lane {
            Lane::Subagent(owner) => ctx.thread.subagent(owner),
            Lane::Main => None,
        });
    let view = call.and_then(|entry| match &entry.kind {
        EntryKind::ToolCall(call) => Some(&call.view),
        _ => None,
    });
    let mut parts: Vec<Retained<NSView>> = vec![permission_head(ctx, request, subagent, view, inner)];
    let mut note = |text: String| {
        parts.push(
            ui::wrapping(mtm, &text, &style::chat_small(), &paint::text_muted(), inner)
                .into_super()
                .into_super(),
        );
    };
    if let Some(task) = subagent.map(|s| s.description.as_str()).filter(|d| !d.is_empty()) {
        note(tf("Aufgabe: {}", &[task]));
    }
    let subject = view.and_then(|view| subject(ctx, view));
    if let Some(subject) = &subject {
        note(subject.clone());
    }
    let repeats = |text: &str| {
        subject.as_deref().is_some_and(|s| s.contains(text))
            || request.blocked_path.as_deref().is_some_and(|p| p.ends_with(text))
    };
    if let Some(description) = request.description.as_ref().filter(|d| !repeats(d)) {
        note(description.clone());
    }
    let reason = always_asks(request).map(always_asks_text);
    if let Some(reason) = reason.as_ref().or(request.reason.as_ref()) {
        note(tf("Grund: {}", &[reason]));
    }
    if let Some(path) = request.blocked_path.as_deref().map(|p| format::short_path(p, ctx.cwd))
        && !subject.as_deref().is_some_and(|s| s.ends_with(&path))
    {
        note(tf("Pfad: {}", &[&path]));
    }
    let edits = ctx.thread.agent() == ide_session::agents::CLAUDE && !request.is_of_app();
    if edits {
        if let Some(ToolView::Edit { edits, .. }) = view
            && let [edit] = edits.as_slice()
        {
            let small = |text: &str| ui::label(mtm, text, &style::chat_small(), &paint::text_muted());
            parts.push(small(t("Bisher")).into_super().into_super());
            let old = edit.old.lines().take(10).collect::<Vec<_>>().join("\n");
            parts.push(super::mono_text(ctx, &old, inner, &paint::text_muted()).as_view());
        }
        if let Some(caption) = edited_caption(&request.tool_name, &request.input) {
            parts.push(
                ui::label(mtm, caption, &style::chat_small(), &paint::text_muted())
                    .into_super()
                    .into_super(),
            );
        }
        parts.push(editor(ctx, id, request, inner).into_super());
    } else if !request.input.is_null() && request.tool_call.is_none() {
        // ACP answers a permission with one of the agent's options and cannot carry a changed input; the tool's own
        // card shows the input where there is one.
        let command = shell::command_of(&request.input).filter(|_| request.is_of_app());
        let text = command.unwrap_or_else(|| editable_input(&request.tool_name, &request.input));
        parts.push(super::mono_text(ctx, &text, inner, &paint::text()).as_view());
    }
    parts.push(permission_buttons(ctx, id, request));
    let refs: Vec<&NSView> = parts.iter().map(|v| &**v).collect();
    let column = ui::column(mtm, 7.0, &refs);
    ui::framed(
        mtm,
        &column,
        &paint::orange(),
        None,
        8.0,
        ui::insets(10.0, 12.0, 10.0, 12.0),
    )
    .into_super()
}

/// The card's head: who asks to use which tool, wrapping rather than cut off.
fn permission_head(
    ctx: &Ctx<'_>,
    request: &PermissionRequest,
    subagent: Option<&Subagent>,
    view: Option<&ToolView>,
    inner: f64,
) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let tool = match view {
        Some(ToolView::Mcp { server, tool }) => tf("{} · {}", &[server, tool]),
        _ => request.title.clone().unwrap_or_else(|| request.tool_name.clone()),
    };
    let who = match subagent {
        Some(sub) => tf(
            "Subagent „{}“",
            &[sub.agent_type.as_deref().unwrap_or("general-purpose")],
        ),
        None => ide_session::agents::agent_name(ctx.thread.agent()).to_string(),
    };
    let icon = ui::icon(
        mtm,
        "exclamationmark.shield",
        t("Freigabe"),
        style::chat(13.0),
        &paint::orange(),
    );
    // The app asks a whole question itself.
    let asks = match &request.title {
        Some(title) if request.is_of_app() => title.clone(),
        _ => tf("{} möchte {} verwenden", &[&who, &tool]),
    };
    let title = ui::wrapping(
        mtm,
        &asks,
        &style::bold(style::chat(style::BODY)),
        &paint::text(),
        inner - style::chat(8.0 + 18.0),
    );
    let spacer = ui::spacer(mtm);
    ui::row(mtm, 6.0, &[&icon, &title, &spacer]).into_super()
}

/// What the call works on, where the editor below does not show it: the file, the address, the search.
fn subject(ctx: &Ctx<'_>, view: &ToolView) -> Option<String> {
    match view {
        ToolView::Read { path, .. } | ToolView::Edit { path, .. } | ToolView::Write { path, .. } => {
            Some(tf("Pfad: {}", &[&format::short_path(path, ctx.cwd)]))
        }
        ToolView::Fetch { url, prompt } => Some(match prompt {
            Some(prompt) => format!("{url}\n{prompt}"),
            None => url.clone(),
        }),
        ToolView::WebSearch { query } | ToolView::Search { pattern: query, .. } => Some(tf("„{}“", &[query])),
        _ => None,
    }
}

/// Whether the rule stands for rights the own agent's thread keeps until it ends, such as a wider sandbox.
fn for_this_thread(ctx: &Ctx<'_>, scope: &RuleScope) -> bool {
    #[cfg(feature = "own-agent")]
    let own = ctx.thread.agent() == ide_agent::session::AGENT_ID;
    #[cfg(not(feature = "own-agent"))]
    let own = {
        let _ = ctx;
        false
    };
    own && *scope == RuleScope::Session
}

fn permission_buttons(ctx: &Ctx<'_>, id: EntryId, request: &PermissionRequest) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let once = ui::button(
        mtm,
        t("Einmal erlauben"),
        ctx.target,
        sel!(ideAgentPermission:),
        pack(id, ALLOW_ONCE),
    );
    if !request.default_to_no {
        once.setKeyEquivalent(&ns(""));
        once.setBezelColor(Some(&paint::accent_ground()));
    }
    let mut buttons: Vec<Retained<NSView>> = vec![once.into_super().into_super()];
    let rules: Vec<&PermissionOption> = request
        .options
        .iter()
        .filter(|o| matches!(o, PermissionOption::AllowAlways { .. }))
        .collect();
    if !rules.is_empty() && always_asks(request).is_none() {
        let title = if let [PermissionOption::AllowAlways { rule, scope, .. }] = rules.as_slice() {
            let rule = format::first_line(rule, RULE_LENGTH);
            if for_this_thread(ctx, scope) {
                tf("Für diesen Thread erlauben: {}", &[&rule])
            } else {
                tf("Immer erlauben: {}", &[&rule])
            }
        } else {
            t("Immer erlauben …").to_string()
        };
        let always = ui::button(
            mtm,
            &title,
            ctx.target,
            sel!(ideAgentPermission:),
            pack(id, ALLOW_ALWAYS),
        );
        if let [PermissionOption::AllowAlways { rule, scope, .. }] = rules.as_slice() {
            let tip = format!("{rule}\n{}", tf("Gilt für {}", &[&scope_name(scope)]));
            always.setToolTip(Some(&ns(&tip)));
        }
        buttons.push(always.into_super().into_super());
    }
    // Refusing without the agent's own option would stop its turn.
    for (option, title, what) in [
        (PermissionOption::Deny, t("Ablehnen"), DENY),
        (PermissionOption::DenyAlways, t("Immer ablehnen"), DENY_ALWAYS),
    ] {
        if request.options.contains(&option) {
            let button = ui::button(mtm, title, ctx.target, sel!(ideAgentPermission:), pack(id, what));
            buttons.push(button.into_super().into_super());
        }
    }
    buttons.push(ui::spacer(mtm));
    let refs: Vec<&NSView> = buttons.iter().map(|v| &**v).collect();
    ui::row(mtm, 8.0, &refs).into_super()
}

/// The input the tool would run with, editable; the same editor as before when the card is built again.
fn editor(ctx: &Ctx<'_>, id: EntryId, request: &PermissionRequest, width: f64) -> Retained<NSScrollView> {
    let text = editable_input(&request.tool_name, &request.input);
    let lines = text.lines().count().clamp(1, 10);
    let height = lines as f64 * style::chat(15.5) + 10.0;
    let font = style::mono(style::chat(style::CODE));
    if let Some(kept) = ctx.inputs.borrow().editors.get(&id.get()) {
        if let Some(view) = kept.documentView().and_then(|view| view.downcast::<NSTextView>().ok()) {
            follow_font(view.font(), &font, || view.setFont(Some(&font)));
        }
        ui::resize(kept, None, Some(height));
        return kept.clone();
    }
    let mtm = ctx.mtm;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(lines >= 10);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.heightAnchor().constraintEqualToConstant(height).setActive(true);
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setRichText(false);
    view.setFont(Some(&font));
    view.setAutomaticQuoteSubstitutionEnabled(false);
    view.setAutomaticDashSubstitutionEnabled(false);
    view.setAutomaticTextReplacementEnabled(false);
    view.setAutomaticSpellingCorrectionEnabled(false);
    view.setTextContainerInset(NSSize::new(4.0, 4.0));
    view.setUserInterfaceLayoutDirection(objc2_app_kit::NSUserInterfaceLayoutDirection::LeftToRight);
    view.setString(&ns(&text));
    view.setAllowsUndo(true);
    view.setAccessibilityLabel(Some(&ns(t("Eingabe des Werkzeugs, vor dem Erlauben änderbar"))));
    scroll.setDocumentView(Some(&view));
    ide_ui_common::ground::boxed(&scroll);
    ctx.inputs.borrow_mut().editors.insert(id.get(), scroll.clone());
    scroll
}

/// Runs `set` when a kept control still shows its text in another size than `font`, so typing is not disturbed.
fn follow_font(shown: Option<Retained<NSFont>>, font: &NSFont, set: impl FnOnce()) {
    if shown.is_none_or(|shown| shown.pointSize() != font.pointSize()) {
        set();
    }
}

/// A text field kept across rebuilds of the card, for free text.
fn field(ctx: &Ctx<'_>, id: EntryId, what: u8, placeholder: &str) -> Retained<NSTextField> {
    if let Some(kept) = ctx.inputs.borrow().fields.get(&(id.get(), what)) {
        let font = style::chat_body();
        follow_font(kept.font(), &font, || kept.setFont(Some(&font)));
        return kept.clone();
    }
    let field = NSTextField::textFieldWithString(&ns(""), ctx.mtm);
    field.setPlaceholderString(Some(&ns(placeholder)));
    field.setFont(Some(&style::chat_body()));
    field.setTranslatesAutoresizingMaskIntoConstraints(false);
    ctx.inputs.borrow_mut().fields.insert((id.get(), what), field.clone());
    field
}

pub fn question(ctx: &Ctx<'_>, id: EntryId, question: &Question) -> Retained<NSView> {
    let mtm = ctx.mtm;
    match &question.state {
        RequestState::Decided(Decision::Answered(answers)) => {
            let lines: Vec<String> = answers
                .iter()
                .map(|a| format!("{} → {}", a.question, a.answer))
                .collect();
            let text = ui::wrapping(
                mtm,
                &lines.join("\n"),
                &style::chat_body(),
                &paint::text(),
                ctx.width - style::chat(6.0 + 14.0),
            );
            let icon = ui::icon(
                mtm,
                "questionmark.bubble",
                t("Rückfrage"),
                style::chat(12.0),
                &paint::text_muted(),
            );
            let line = ui::row(mtm, 6.0, &[&icon, &text]);
            line.setAlignment(objc2_app_kit::NSLayoutAttribute::FirstBaseline);
            return line.into_super();
        }
        RequestState::Decided(_) | RequestState::Withdrawn => {
            return status_line(
                ctx,
                "questionmark.bubble",
                &paint::text_faint(),
                t("Rückfrage ohne Antwort"),
            );
        }
        RequestState::Unknown(_) => {
            return status_line(ctx, "questionmark.bubble", &paint::text_faint(), t("Entschieden"));
        }
        RequestState::Pending => {}
    }
    let waiting = question.request_id.is_some();
    let mut parts: Vec<Retained<NSView>> = Vec::new();
    for (n, item) in question.items.iter().enumerate().take(16) {
        let index = u8::try_from(n).unwrap_or(0);
        parts.extend(question_item(ctx, id, index, item, waiting));
    }
    // Declining a question goes on with the turn for every agent, so a question that waits has the cross.
    if waiting && let Some(first) = parts.first().cloned() {
        let close = ui::symbol_button(
            ctx.mtm,
            "xmark",
            t("Ablehnen"),
            style::chat(11.0),
            ctx.target,
            sel!(ideAgentDecline:),
            pack(id, 0),
        );
        let spacer = ui::spacer(ctx.mtm);
        let top = ui::row(ctx.mtm, 6.0, &[&first, &spacer, &close]);
        top.setAlignment(objc2_app_kit::NSLayoutAttribute::Top);
        parts[0] = top.into_super();
    }
    let refs: Vec<&NSView> = parts.iter().map(|v| &**v).collect();
    let column = ui::column(mtm, 7.0, &refs);
    ui::framed(
        mtm,
        &column,
        &paint::accent(),
        None,
        8.0,
        ui::insets(10.0, 12.0, 10.0, 12.0),
    )
    .into_super()
}

fn question_item(ctx: &Ctx<'_>, id: EntryId, index: u8, item: &QuestionItem, waiting: bool) -> Vec<Retained<NSView>> {
    let mtm = ctx.mtm;
    let inner = ctx.width - 2.0 - style::chat(24.0);
    let mut parts: Vec<Retained<NSView>> = Vec::new();
    if let Some(header) = &item.header {
        parts.push(
            ui::label(
                mtm,
                &header.to_uppercase(),
                &style::medium(style::chat(style::SMALL - 1.0)),
                &paint::text_muted(),
            )
            .into_super()
            .into_super(),
        );
    }
    // The first line of a waiting question leaves room for its cross.
    let beside_close = index == 0 && waiting && item.header.is_none();
    parts.push(
        ui::wrapping(
            mtm,
            &item.question,
            &style::bold(style::chat(style::BODY)),
            &paint::text(),
            if beside_close { inner - style::chat(24.0) } else { inner },
        )
        .into_super()
        .into_super(),
    );
    let chosen = ctx.inputs.borrow().chosen.get(&(id.get(), index)).cloned();
    let mut options: Vec<Retained<NSView>> = Vec::new();
    let mut checks = Vec::new();
    let ticked: Vec<isize> = (ctx.inputs.borrow().checks.get(&(id.get(), index)))
        .map(|kept| kept.iter().map(|check| check.state()).collect())
        .unwrap_or_default();
    for (o, option) in item.options.iter().enumerate().take(16) {
        let tag = pack(id, index << 4 | u8::try_from(o).unwrap_or(0));
        let button = if item.multi_select {
            let check = build::checkbox(mtm, &option.label);
            if let Some(state) = ticked.get(o) {
                check.setState(*state);
            }
            checks.push(check.clone());
            check
        } else {
            let button = ui::button(mtm, &option.label, ctx.target, sel!(ideAgentAnswer:), tag);
            if chosen.as_deref() == Some(option.label.as_str()) {
                button.setButtonType(NSButtonType::PushOnPushOff);
                button.setState(objc2_app_kit::NSControlStateValueOn);
            }
            button
        };
        if let Some(description) = &option.description {
            button.setToolTip(Some(&ns(description)));
        }
        button.setEnabled(waiting);
        options.push(button.into_super().into_super());
    }
    if item.multi_select {
        ctx.inputs.borrow_mut().checks.insert((id.get(), index), checks);
    }
    options.push(ui::spacer(mtm));
    let refs: Vec<&NSView> = options.iter().map(|v| &**v).collect();
    let row = if item.multi_select {
        build::column(mtm, style::chat(6.0), &refs)
    } else {
        ui::row(mtm, 6.0, &refs)
    };
    parts.push(row.into_super());
    let described: Vec<String> = item
        .options
        .iter()
        .filter_map(|o| o.description.as_ref().map(|d| format!("{} — {d}", o.label)))
        .collect();
    if !described.is_empty() {
        parts.push(
            ui::wrapping(
                mtm,
                &described.join("\n"),
                &style::chat_small(),
                &paint::text_muted(),
                inner,
            )
            .into_super()
            .into_super(),
        );
    }
    let own = field(ctx, id, index, t("Andere Antwort …"));
    own.setEnabled(waiting);
    let send = ui::button(
        mtm,
        t("Senden"),
        ctx.target,
        sel!(ideAgentAnswerOther:),
        pack(id, index),
    );
    send.setEnabled(waiting);
    parts.push(ui::row(mtm, 6.0, &[&own, &send]).into_super());
    parts
}

pub fn plan(ctx: &Ctx<'_>, id: EntryId, plan: &PlanApproval) -> Retained<NSView> {
    if plan.state == RequestState::Pending {
        pending_plan(ctx, id, plan)
    } else {
        decided_plan(ctx, id, plan)
    }
}

/// What became of an answered plan: its symbol, colour and line, and the comments it went back with.
pub fn plan_outcome(plan: &PlanApproval) -> (&'static str, Retained<NSColor>, &'static str, Option<&str>) {
    let returned = "arrow.uturn.backward.circle";
    match &plan.state {
        RequestState::Decided(Decision::Approved) => ("checkmark.circle", paint::green(), t("Plan angenommen"), None),
        RequestState::Decided(Decision::Rejected { stop: true, .. }) => {
            ("xmark.circle", paint::red(), t("Plan abgelehnt"), None)
        }
        RequestState::Decided(Decision::Rejected {
            feedback: Some(comments),
            ..
        }) => (
            returned,
            paint::orange(),
            t("Plan mit Kommentaren zurückgegeben"),
            Some(comments.as_str()),
        ),
        RequestState::Decided(Decision::Rejected { .. }) => (returned, paint::orange(), t("Plan zurückgegeben"), None),
        _ => (
            "list.bullet.clipboard",
            paint::text_faint(),
            t("Plan ohne Entscheidung"),
            None,
        ),
    }
}

/// A plan that was answered: what became of it, the comments it went back with, and the plan when opened.
fn decided_plan(ctx: &Ctx<'_>, id: EntryId, plan: &PlanApproval) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let (symbol, color, text, comments) = plan_outcome(plan);
    let icon = ui::icon(mtm, symbol, text, style::chat(11.0), &color);
    let label = ui::label(mtm, text, &style::chat_small(), &paint::text_muted());
    let chevron = disclosure(ctx, id, Part::Plan);
    let spacer = ui::spacer(mtm);
    let line = ui::row(mtm, 5.0, &[&icon, &label, &chevron, &spacer]);
    let mut parts: Vec<Retained<NSView>> = vec![line.into_super()];
    if let Some(comments) = comments {
        let shown = markdown_text(&ctx.narrower(2.0 + style::chat(20.0)), comments, Tone::Secondary);
        let yellow = paint::yellow();
        parts.push(
            ui::framed(
                mtm,
                &shown,
                &yellow.colorWithAlphaComponent(0.55),
                Some(&yellow.colorWithAlphaComponent(0.10)),
                6.0,
                ui::insets(6.0, 10.0, 6.0, 10.0),
            )
            .into_super(),
        );
    }
    if ctx.is_open(id, Part::Plan) {
        parts.push(markdown_text(ctx, &plan.plan, Tone::Secondary).as_view());
    }
    let parts: Vec<&NSView> = parts.iter().map(|p| &**p).collect();
    ui::column(mtm, 6.0, &parts).into_super()
}

/// A plan that waits: the plan with the commented passages marked, the comments, and the three answers.
fn pending_plan(ctx: &Ctx<'_>, id: EntryId, plan: &PlanApproval) -> Retained<NSView> {
    let mtm = ctx.mtm;
    let inner = ctx.narrower(2.0 + style::chat(24.0));
    let notes = ctx
        .inputs
        .borrow()
        .plan_notes
        .get(&id.get())
        .cloned()
        .unwrap_or_default();
    let icon = ui::icon(
        mtm,
        "list.bullet.clipboard",
        t("Plan"),
        style::chat(13.0),
        &paint::text_muted(),
    );
    let title = ui::label(
        mtm,
        t("Plan zur Freigabe"),
        &style::bold(style::chat(style::BODY)),
        &paint::text(),
    );
    let spacer = ui::spacer(mtm);
    let comment = ui::link(
        mtm,
        t("Kommentieren"),
        ctx.target,
        sel!(ideAgentPlanComment:),
        pack(id, PLAN_IN_CARD),
    );
    comment.setToolTip(Some(&ns(t(
        "Kommentiert die markierte Stelle, ohne Markierung den ganzen Plan",
    ))));
    let open = ui::link(
        mtm,
        t("Als Dokument öffnen"),
        ctx.target,
        sel!(ideAgentPlanOpen:),
        pack(id, 0),
    );
    open.setToolTip(Some(&ns(t(
        "Öffnet den Plan in einem eigenen Tab, mit den Kommentaren daneben",
    ))));
    let head = ui::row(mtm, 10.0, &[&icon, &title, &spacer, &comment, &open]);
    let rendered = super::super::markdown::render(mtm, &plan.plan, style::chat(style::BODY), Tone::Primary);
    let body = CardText::new(mtm, &plan::marked(&rendered, &notes), inner.width, true);
    ctx.inputs
        .borrow_mut()
        .plan_text
        .insert(id.get(), Retained::into_super(body.clone()));
    let mut parts: Vec<Retained<NSView>> = vec![head.into_super(), body.as_view()];
    if !notes.is_empty() {
        parts.push(plan::note_list(mtm, ctx.target, &notes, inner.width, (false, true)).into_super());
    }
    let waiting = plan.request_id.is_some();
    let general = field(ctx, id, 0, t("Kommentar für Claude (optional)"));
    general.setEnabled(waiting);
    parts.push(general.into_super().into_super());
    parts.push(plan_answers(ctx, id, waiting, !notes.is_empty()).into_super());
    let parts: Vec<&NSView> = parts.iter().map(|p| &**p).collect();
    let column = ui::column(mtm, 8.0, &parts);
    ui::framed(
        mtm,
        &column,
        &paint::accent(),
        None,
        8.0,
        ui::insets(10.0, 12.0, 10.0, 12.0),
    )
    .into_super()
}

/// The answers to a plan; `noted` when the user commented on it.
fn plan_answers(ctx: &Ctx<'_>, id: EntryId, waiting: bool, noted: bool) -> Retained<NSStackView> {
    let mtm = ctx.mtm;
    let approve = ui::button(
        mtm,
        t("Plan annehmen"),
        ctx.target,
        sel!(ideAgentPlan:),
        pack(id, PLAN_APPROVE),
    );
    approve.setBezelColor(Some(&paint::accent_ground()));
    let revise_title = if !noted {
        t("Überarbeiten lassen")
    } else {
        t("Mit Kommentaren überarbeiten lassen")
    };
    let revise = ui::button(
        mtm,
        revise_title,
        ctx.target,
        sel!(ideAgentPlan:),
        pack(id, PLAN_REVISE),
    );
    let reject = ui::button(
        mtm,
        t("Plan ablehnen"),
        ctx.target,
        sel!(ideAgentPlan:),
        pack(id, PLAN_REJECT),
    );
    reject.setToolTip(Some(&ns(t("Der Plan wird nicht umgesetzt, der Agent hält an"))));
    for button in [&approve, &revise, &reject] {
        button.setEnabled(waiting);
    }
    let spacer = ui::spacer(mtm);
    ui::row(mtm, 8.0, &[&approve, &revise, &reject, &spacer])
}

/// Why a command in a request asks every time, in the user's words.
fn always_asks_text(why: AlwaysAsk) -> String {
    match why {
        AlwaysAsk::Destructive(Destructive::ForcePush) => t("git push --force überschreibt den Verlauf auf dem Server"),
        AlwaysAsk::Destructive(Destructive::ResetHard) => t("git reset --hard verwirft nicht gesicherte Änderungen"),
        AlwaysAsk::Destructive(Destructive::Clean) => t("git clean -f löscht Dateien, die git nicht verfolgt"),
        AlwaysAsk::Destructive(Destructive::StashDrop) => t("git stash drop löscht einen Stash endgültig"),
        AlwaysAsk::Destructive(Destructive::StashClear) => t("git stash clear löscht alle Stashes endgültig"),
        AlwaysAsk::NotUnderstood => t("Der Befehl ließ sich nicht vollständig lesen"),
    }
    .to_string()
}

/// The labels checked in a question that takes several.
pub fn checked(buttons: &[Retained<NSButton>]) -> Vec<String> {
    buttons
        .iter()
        .filter(|b| b.state() == objc2_app_kit::NSControlStateValueOn)
        .map(|b| b.title().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_command_is_edited_as_such_and_other_input_as_json() {
        let input = json!({"command": "ls", "description": "list"});
        assert_eq!(editable_input("Bash", &input), "ls");
        let edited = edited_input("Bash", &input, "ls -la").unwrap();
        assert_eq!(edited, json!({"command": "ls -la", "description": "list"}));
        let write = json!({"file_path": "a", "content": "x"});
        assert_eq!(editable_input("Write", &write), "x");
        assert_eq!(
            edited_input("Write", &write, "y"),
            Some(json!({"file_path": "a", "content": "y"}))
        );
        let change = json!({"file_path": "a", "old_string": "world", "new_string": "there"});
        assert_eq!(editable_input("Edit", &change), "there");
        assert_eq!(edited_input("Edit", &change, "you").unwrap()["new_string"], "you");
        let many = json!({"file_path": "a", "edits": []});
        assert_eq!(
            edited_input("MultiEdit", &many, &editable_input("MultiEdit", &many)),
            Some(many.clone())
        );
        assert_eq!(edited_input("MultiEdit", &many, "not json"), None);
    }

    #[test]
    fn destructive_git_commands_never_get_a_stored_rule() {
        let request = |tool: &str, title: Option<&str>, input: Value| PermissionRequest {
            request_id: "r".into(),
            tool_call: None,
            tool_name: tool.into(),
            title: title.map(str::to_string),
            description: None,
            reason: None,
            blocked_path: None,
            input,
            options: Vec::new(),
            default_to_no: false,
            state: RequestState::Pending,
            answered_by: None,
        };
        let bash = |c: &str| request("Bash", None, json!({ "command": c }));
        assert!(always_asks(&bash("git push --force origin main")).is_some());
        assert!(always_asks(&bash("cd x && git reset --hard HEAD~1")).is_some());
        assert!(always_asks(&bash("git clean -fd")).is_some());
        assert!(always_asks(&bash("sh -c 'git push -f'")).is_some());
        assert!(always_asks(&bash("git status")).is_none());
        assert!(always_asks(&bash("git push origin main")).is_none());
        assert_eq!(always_asks(&bash("echo 'x")), Some(AlwaysAsk::NotUnderstood));
        let acp = request("execute", Some("git -C repo reset --hard"), Value::Null);
        assert!(always_asks(&acp).is_some());
        let write = request(
            "Write",
            Some("Write notes.md"),
            json!({"file_path": "notes.md", "content": "git clean -fd"}),
        );
        assert!(always_asks(&write).is_none());
    }
}
