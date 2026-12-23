//! The plan step of the `agent` scenario: a plan in an AI tab of its own, commented on in its card and in its
//! document (comments added, edited, removed, their passages marked), sent back with each comment under the passage
//! it quotes, and the revised plan rejected. Pictures in light and dark.

use std::path::PathBuf;

use ide_claude::replay::SENT;
use ide_thread::{Decision, EntryKind, RequestState};
use objc2_app_kit::{NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
use objc2_foundation::NSRange;
use serde_json::json;
use splat_i18n::t;

use super::agent::{appearance, controller_of, picture, tab_of, view_picture, when_drawn};
use super::{check, give_up, helpers};
use crate::util::constant;
use ide_ui_agent::plan::{PLAN_IN_CARD, PLAN_IN_DOC, PLAN_REJECT, PLAN_REVISE};
use ide_ui_agent::probe::plan;
use ide_ui_agent::{AgentKey, AgentTab};

const NAME: &str = "agent";
const SESSION: &str = "22222222-2222-4222-8222-222222222222";

const PLAN: &str = "## Fix the dropped last line\n\nThe parser loses the last line of a file that does not end in \
                    a newline.\n\n1. Add a failing test for a file without a trailing newline\n2. Make \
                    `Lexer::next_line` return the rest of the input at the end\n3. Run the parser tests and the fuzz \
                    corpus\n\n**Risk:** the fuzz corpus takes about ten minutes.";

const REVISED: &str = "## Fix the dropped last line, revised\n\n1. Add `tests/no_newline.rs`, which reads \
                       `fixtures/no_newline.txt`\n2. Make the tokenizer end the input with its last line\n3. Run the \
                       parser tests";

/// What the step sends back: each comment under its passage, the comment on the whole plan last.
const FEEDBACK: &str = "> Add a failing test for a file without a trailing newline\n\nName the file the test reads\n\n\
                        > Lexer::next_line\n\nFix it in the tokenizer instead\n\nKeep the change small";

/// The requests tab and the first tab, which the scenario goes on with, and where.
type Next = (AgentKey, AgentKey, fn(PathBuf, AgentKey, AgentKey));

/// Plan `n` as Claude presents it, written from the SDK's typings: the tool call, then the request that waits.
fn plan_frames(n: u32, plan: &str) -> String {
    let call = format!("toolu_plan_{n}");
    let message = json!({"model": "claude-opus-5-5", "id": format!("msg_plan_{n}"), "type": "message",
        "role": "assistant", "stop_reason": null,
        "content": [{"type": "tool_use", "id": call, "name": "ExitPlanMode", "input": {"plan": plan}}]});
    let call_frame = json!({"type": "assistant", "message": message, "parent_tool_use_id": null,
        "session_id": SESSION, "uuid": format!("e7000000-0000-4000-8000-00000000000{n}")});
    let ask = json!({"type": "control_request", "request_id": format!("perm-plan-{n}"),
        "request": {"subtype": "can_use_tool", "tool_name": "ExitPlanMode", "input": {"plan": plan},
            "tool_use_id": call, "requires_user_interaction": true}});
    format!("{call_frame}\n{ask}")
}

/// The session's start and the prompt, then the first plan.
pub(super) fn start_frames() -> String {
    let init = json!({"type": "system", "subtype": "init", "cwd": "/tmp/vibeedit-fixture/plan", "session_id": SESSION,
        "tools": ["Bash", "ExitPlanMode"], "mcp_servers": [], "model": "claude-opus-5-5", "permissionMode": "plan",
        "slash_commands": [], "apiKeySource": "none", "claude_code_version": "2.1.319", "output_style": "default",
        "uuid": "e7000000-0000-4000-8000-000000000000"});
    let prompt = json!({"type": "user", "uuid": "e7000000-0000-4000-8000-0000000000a0",
        "message": {"role": "user", "content": [{"type": "text", "text": "Plan how to fix the dropped last line"}]}});
    format!("{init}\n{SENT}{prompt}\n{}", plan_frames(1, PLAN))
}

/// The CLI's result for plan `n` sent back with `feedback`, which comes back as the tool's error.
fn sent_back(n: u32, feedback: &str) -> String {
    json!({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": format!("toolu_plan_{n}"),
        "type": "tool_result", "content": feedback, "is_error": true}]}, "parent_tool_use_id": null,
        "session_id": SESSION, "uuid": format!("e7000000-0000-4000-8000-0000000000b{n}")})
    .to_string()
}

fn entry_id(tab: &AgentTab, key: &str) -> Option<u64> {
    tab.snapshot().entry_by_key(key).map(|e| e.id.get())
}

fn plan_state(tab: &AgentTab, key: &str) -> Option<RequestState> {
    match &tab.snapshot().entry_by_key(key)?.kind {
        EntryKind::PlanApproval(plan) => Some(plan.state.clone()),
        _ => None,
    }
}

fn comments(tab: &AgentTab, id: u64) -> Vec<String> {
    plan::notes(tab, id).into_iter().map(|note| note.comment).collect()
}

/// The ids of plan `id`'s comments, in the order they are listed.
fn note_ids(tab: &AgentTab, id: u64) -> Vec<u64> {
    plan::notes(tab, id).into_iter().map(|note| note.id).collect()
}

/// Comments `comment` on what is marked in plan `id`'s card or document (`place`), through its popover.
fn comment_on(tab: &AgentTab, id: u64, place: u8, comment: &str) -> bool {
    ide_ui_agent::probe::tab(tab).plan_comment(id, place);
    let typed = plan::type_comment(comment);
    ide_ui_agent::probe::tab(tab).plan_commit(id);
    typed
}

pub(crate) fn run(root: PathBuf, requests: AgentKey, first: AgentKey, then: fn(PathBuf, AgentKey, AgentKey)) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let Some(tab) = ide_ui_agent::probe::open_replay(&controller) else {
        return give_up(NAME, "the AI tab opens");
    };
    ide_ui_agent::probe::tab(&tab).feed(&start_frames());
    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
    let waits = plan_state(&tab, "toolu_plan_1") == Some(RequestState::Pending);
    let Some(id) = entry_id(&tab, "toolu_plan_1").filter(|_| waits) else {
        return give_up(NAME, "the plan waits for approval");
    };
    let key = tab.key;
    let shown = move || tab_of(key).is_some_and(|tab| plan::card_shown(&tab, id));
    helpers::wait_until(shown, move |_| in_card(root, key, id, (requests, first, then)));
}

/// A comment on a passage marked in the plan's card.
fn in_card(root: PathBuf, key: AgentKey, id: u64, next: Next) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let selected = plan::select(
        &tab,
        id,
        PLAN_IN_CARD,
        "Add a failing test for a file without a trailing newline",
    );
    let typed = comment_on(&tab, id, PLAN_IN_CARD, "Name the file the test reads");
    check(
        "a passage marked in the plan's card takes a comment",
        selected && typed && comments(&tab, id) == ["Name the file the test reads"],
        format!("{:?}", comments(&tab, id)),
    );
    ide_ui_agent::probe::tab(&tab).open_plan(id);
    let opened = move || {
        tab_of(key).is_some_and(|tab| plan::card_marks(&tab, id) == Some(1)) && plan::text_of(key, id).is_some()
    };
    helpers::wait_until(opened, move |_| in_doc(root, key, id, next));
}

/// Comments in the plan's document: on two passages and on the whole plan.
fn in_doc(root: PathBuf, key: AgentKey, id: u64, next: Next) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    check(
        "the card marks the commented passage",
        plan::card_marks(&tab, id) == Some(1),
        format!("{:?}", plan::card_marks(&tab, id)),
    );
    let selected = plan::select(&tab, id, PLAN_IN_DOC, "Lexer::next_line");
    ide_ui_agent::probe::tab(&tab).plan_comment(id, PLAN_IN_DOC);
    helpers::wait_until(
        || plan::comment_view().is_some(),
        move |_| {
            if let Some((view, _)) = plan::comment_view() {
                view_picture(&view, "agent-plan-comment");
            }
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            plan::type_comment("Is the lexer the right place?");
            ide_ui_agent::probe::tab(&tab).plan_commit(id);
            if let Some(text) = plan::text_of(key, id) {
                text.setSelectedRange(NSRange::new(0, 0));
            }
            let general = comment_on(&tab, id, PLAN_IN_DOC, "Keep the change small");
            let third = plan::select(&tab, id, PLAN_IN_DOC, "about ten minutes")
                && comment_on(&tab, id, PLAN_IN_DOC, "Run only the parser's fuzz target");
            let seen = plan::inspect(key, id);
            check(
                "the document lists the comments beside the plan and marks their passages",
                selected
                    && general
                    && third
                    && seen.as_ref().is_some_and(|s| {
                        s.notes == 4
                            && s.marked == 3
                            && s.waiting
                            && s.revise == t("Mit Kommentaren überarbeiten lassen")
                    }),
                format!("{seen:?}; {:?}", comments(&tab, id)),
            );
            edit(root, key, id, next);
        },
    );
}

/// Editing a comment starts from its text; removing one unmarks its passage.
fn edit(root: PathBuf, key: AgentKey, id: u64, next: Next) {
    let (Some(tab), Some(anchor)) = (tab_of(key), plan::text_of(key, id)) else {
        return give_up(NAME, "the AI tab is open and the plan has its text");
    };
    let ids = note_ids(&tab, id);
    if let Some(note) = ids.get(1) {
        ide_ui_agent::probe::tab(&tab).plan_edit_note(*note, &anchor);
    }
    let current = plan::comment_view().map(|(_, text)| text);
    plan::type_comment("Fix it in the tokenizer instead");
    ide_ui_agent::probe::tab(&tab).plan_commit(id);
    let after = comments(&tab, id);
    check(
        "editing a comment starts from its text and changes it",
        current.as_deref() == Some("Is the lexer the right place?")
            && after.get(1).map(String::as_str) == Some("Fix it in the tokenizer instead"),
        format!("{current:?} → {after:?}"),
    );
    if let Some(note) = ids.get(2) {
        ide_ui_agent::probe::tab(&tab).plan_remove_note(*note);
    }
    let seen = plan::inspect(key, id);
    check(
        "removing a comment drops it and unmarks its passage",
        seen.as_ref().is_some_and(|s| s.notes == 3 && s.marked == 2) && comments(&tab, id).len() == 3,
        format!("{seen:?}; {:?}", comments(&tab, id)),
    );
    pictures(root, key, id, next);
}

/// The document and the card, in dark and in light.
fn pictures(root: PathBuf, key: AgentKey, id: u64, next: Next) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    picture(&controller, "agent-plan-doc");
    appearance(&controller, constant!(NSAppearanceNameDarkAqua));
    when_drawn(root, move |root| {
        let Some(controller) = controller_of(&root) else {
            return give_up(NAME, "the folder's window is open");
        };
        picture(&controller, "agent-plan-doc-dark");
        if let Some(tab) = tab_of(key) {
            tab.select();
            ide_ui_agent::probe::timeline(&tab).scroll_to_end();
        }
        let marked = move || tab_of(key).and_then(|tab| plan::card_marks(&tab, id)) == Some(2);
        helpers::wait_until(marked, move |_| {
            let Some(controller) = controller_of(&root) else {
                return give_up(NAME, "the folder's window is open");
            };
            check(
                "the card marks the passages commented on in the document",
                tab_of(key).and_then(|tab| plan::card_marks(&tab, id)) == Some(2),
                format!("{:?}", tab_of(key).and_then(|tab| plan::card_marks(&tab, id))),
            );
            picture(&controller, "agent-plan-card-dark");
            appearance(&controller, constant!(NSAppearanceNameAqua));
            when_drawn(root, move |root| {
                if let Some(controller) = controller_of(&root) {
                    picture(&controller, "agent-plan-card");
                }
                revise(root, key, id, next);
            });
        });
    });
}

/// "Mit Kommentaren überarbeiten lassen", then the CLI's answer and the revised plan.
fn revise(root: PathBuf, key: AgentKey, id: u64, next: Next) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let sent = ide_ui_agent::probe::tab(&tab).plan_feedback(id);
    ide_ui_agent::probe::tab(&tab).plan(id, PLAN_REVISE);
    let state = plan_state(&tab, "toolu_plan_1");
    let back = RequestState::Decided(Decision::Rejected {
        feedback: Some(FEEDBACK.into()),
        stop: false,
    });
    check(
        "revising sends each comment under the passage it quotes",
        sent.as_deref() == Some(FEEDBACK) && state.as_ref() == Some(&back),
        format!("{sent:?} → {state:?}"),
    );
    let seen = plan::inspect(key, id);
    check(
        "the document takes no answer once the plan went back",
        seen.as_ref()
            .is_some_and(|s| !s.waiting && s.state == t("Plan zurückgegeben")),
        format!("{seen:?}"),
    );
    ide_ui_agent::probe::tab(&tab).feed(&format!("{}\n{}", sent_back(1, FEEDBACK), plan_frames(2, REVISED)));
    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
    check(
        "the thread keeps the comments the plan went back with",
        plan_state(&tab, "toolu_plan_1").as_ref() == Some(&back),
        format!("{:?}", plan_state(&tab, "toolu_plan_1")),
    );
    helpers::wait_until(
        move || shows(key, t("Plan mit Kommentaren zurückgegeben")),
        move |_| reject(root, key, id, next),
    );
}

/// "Ablehnen" on the revised plan.
fn reject(root: PathBuf, key: AgentKey, id: u64, (requests, first, then): Next) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let visible = ide_ui_agent::probe::tab(&tab).inspect().visible;
    check(
        "the answered plan's card says it went back with comments",
        visible.iter().any(|v| v == t("Plan mit Kommentaren zurückgegeben")),
        visible.join(" | "),
    );
    if let Some(revised) = entry_id(&tab, "toolu_plan_2") {
        ide_ui_agent::probe::tab(&tab).plan(revised, PLAN_REJECT);
    }
    let state = plan_state(&tab, "toolu_plan_2");
    check(
        "rejecting a plan tells the agent not to carry it out",
        state
            == Some(RequestState::Decided(Decision::Rejected {
                feedback: None,
                stop: true,
            })),
        format!("{state:?}"),
    );
    helpers::wait_until(
        move || shows(key, t("Plan abgelehnt")),
        move |_| {
            let Some(controller) = controller_of(&root) else {
                return give_up(NAME, "the folder's window is open");
            };
            picture(&controller, "agent-plan-answered");
            let visible = tab_of(key)
                .map(|tab| ide_ui_agent::probe::tab(&tab).inspect().visible)
                .unwrap_or_default();
            check(
                "a rejected plan's card says so",
                visible.iter().any(|v| v == t("Plan abgelehnt")),
                visible.join(" | "),
            );
            let ai_tab = tab_of(key).and_then(|tab| controller.tabs().with_key(&tab.tab_key()));
            if let Some(ai_tab) = ai_tab {
                controller.tabs().close(ai_tab);
            }
            let gone = move || tab_of(key).is_none() && plan::inspect(key, id).is_none();
            helpers::wait_until(gone, move |_| closed(root, key, id, (requests, first, then)));
        },
    );
}

/// Whether the tab `key` shows a row that reads `text`.
fn shows(key: AgentKey, text: &str) -> bool {
    tab_of(key).is_some_and(|tab| {
        ide_ui_agent::probe::tab(&tab)
            .inspect()
            .visible
            .iter()
            .any(|v| v == text)
    })
}

/// Closing the plan's AI tab takes its document with it, whose answers would go nowhere.
fn closed(root: PathBuf, key: AgentKey, id: u64, (requests, first, then): Next) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let doc = controller.tabs().with_key(&format!("plan:{}:{id}", key.get()));
    check(
        "the plan's document closes with its AI tab",
        tab_of(key).is_none() && doc.is_none() && plan::inspect(key, id).is_none(),
        format!("{:?} / {doc:?}", tab_of(key).map(|t| t.key)),
    );
    if let Some(doc) = doc {
        controller.tabs().close(doc);
    }
    let window = controller.window();
    super::agent_spec::run(move || {
        if let Some(window) = window {
            window.makeKeyAndOrderFront(None);
        }
        if let Some(tab) = tab_of(requests) {
            tab.select();
        }
        then(root, requests, first);
    });
}
