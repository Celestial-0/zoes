use crate::actions::{ToggleFocus, ToggleSidebar, TreeMenuArrow};
use crate::add_to_chat::Quote;
use crate::chat::composer::suggest::Prompt;
use crate::chat::tool_row::{self, Tools};
use crate::composer::{Held, Menu};
use crate::creating::Create;
use crate::desktop::Desktop;
use crate::desktop::chrome::{Confirm, Layout, Overlay, RowMenu, Screen};
use crate::explorer::menu::{Arrow, TreeMenu};
use crate::explorer::toast::Notice;
use crate::git_ui::diff::At;
use crate::git_ui::graph::Graph;
use crate::git_ui::pull_request::PrView;
use crate::machines::MachineFilter;
use crate::modals::new_session::picker::Picker;
use crate::settings::Section;
use crate::sidebar::header::HeaderMenu;
use crate::spaces::{Space, space_of};
use crate::status::Status;
use crate::updates::Update;
use agents::providers;
use chat::{Block, Command, Row, ToolKind};
use git::Kind;
use git::github::{Check, Checks, Comment, Label, Mergeable, Note, Outcome, Pr, PrCommit, PrState, Review, Submitted, Thread};
use gpui_kit::component::Root;
use gpui_kit::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use workspace::{Doc, Tab};

mod bots;
mod script;
mod serve;

use script::{Action, Pan, Press, Target};
pub use serve::ctl;
use serve::serve;

type Step = fn(&mut Desktop, &mut Window, &mut Context<Desktop>);

/// What the fixture's design and folder ids start with; a 12-digit number follows.
const FIXTURE_DESIGN: &str = "0194b3a0-0000-7000-8000-";

fn first_design() -> String {
    format!("{FIXTURE_DESIGN}{:012}", 1)
}

const RICH: &str = "Plan for the **parser** fix, see https://docs.rs/nom and [the notes](https://example.com/notes):\n- [x] read `lexer.rs`\n- [ ] rewrite _tokenize_\n  1. keep ~~the old path~~\n  2. add tests\n> ship behind a flag\n```rust\nfn quiet() {}\n```";
/// Short enough for its bubble to show whole.
const RICH_SENT: &str = "Fix the **parser**, see [the notes](https://example.com/notes)\n- [x] read `lexer.rs`\n```rust\nfn quiet() {}\n```";
/// A bot's summary as CodeRabbit writes it: SVG buttons and icons, folds, a table with `<br>`, and checkboxes behind HTML comments.
const BOT_COMMENT: &str = "<!-- This is an auto-generated comment: summarize by coderabbit.ai -->\n<a href=\"https://app.coderabbit.ai/change-stack\"><picture><img src=\"https://storage.googleapis.com/x/explain-change.svg\" alt=\"Explain Change →\" height=\"32\"></picture></a>\n\nNo actionable comments were generated in the recent review.\n\n<details>\n<summary><strong>Walkthrough</strong></summary>\n<dl>\n<dd>\n<br>\n\n**Changes: Host onboarding**\n\n|Layer / File(s)|Summary|\n|:---|:---|\n|**Host connection fallback** <br> `packages/pocketd/internal/hosts/*`|pocketd detects SSH socket-forward refusals and retries using TCP forwarding.|\n|**CLI host add** <br> `packages/pocketd/cmd/pocketd/*`|The CLI adds `host add` with alias lookup and a three-minute timeout.|\n\n</dd>\n</dl>\n</details>\n\n**Change:** Feature · **Severity of issue fixed:** Medium\n<details>\n<summary><strong>Merge Risk:</strong> <strong><picture><img src=\"https://storage.googleapis.com/x/risk-16.svg\" width=\"16\" height=\"16\" alt=\"\"></picture> Minimal</strong> · up to <code>83919</code></summary>\n\n[View Merge Risk details in Change Stack](https://app.coderabbit.ai/change-stack)\n</details>\n<details>\n<summary><strong>Finishing Touches</strong></summary>\n<details open>\n<summary><strong>Generate unit tests</strong></summary>\n\n- [ ] <!-- {\"checkboxId\": \"6ba7b810\"} --> Commit to this branch\n- [ ] <!-- {\"checkboxId\": \"f47ac10b\"} --> Create a new PR\n</details>\n</details>";
const RICH_FILE: &str = "/repo/docs/Parser notes.pdf";

const STEPS: &[(&str, Step)] = &[
    ("session", session),
    ("chat", chat_session),
    ("move-chat", |d, window, cx| {
        let id = d.agents.moves.values().find(|m| m.state == "moved").map(|m| m.new_agent_id.clone()).unwrap_or_else(|| "parser".into());
        if let Some(term) = d.agents.get(&id).map(|a| a.terminal_id.clone()) {
            d.store.chats.insert(term.clone());
            d.focus_agent(&id, window, cx);
            d.focus_chat_or_terminal(term, window, cx);
        }
    }),
    ("move-picker", |d, _, cx| d.chats.composer.update(cx, |c, cx| c.open_menu(crate::composer::Menu::Host, cx))),
    ("move-choice", |d, _, cx| {
        d.chats.composer.update(cx, |c, cx| {
            c.move_target = Some("devbox".into());
            c.open_menu(crate::composer::Menu::Host, cx)
        })
    }),
    ("delegate", |d, window, cx| {
        chat_session(d, window, cx);
        fixture(d, "delegate");
    }),
    ("delegate-panel", |d, window, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.delegated_set_open(&agent, true, window, cx);
        }
    }),
    ("delegate-capsule", |d, window, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.delegated_set_open(&agent, false, window, cx);
        }
    }),
    ("conversation-list", |d, window, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.capture_delegated_list(&agent, "", window, cx);
        }
    }),
    ("conversation-search", |d, window, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.capture_delegated_list(&agent, "failed", window, cx);
        }
    }),
    ("conversation-child", |d, window, cx| {
        let Some(parent) = d.session() else { return };
        let Some(child) = d.agents.delegations.of(parent).iter().find(|task| task.phase() == agents::delegations::Phase::Asking) else { return };
        d.delegated_open(&child.child_id.clone(), window, cx);
    }),
    ("delegate-push-mid", |d, window, cx| {
        let Some(child) = d.agents.list.iter().find(|a| crate::status::is_child(a)).map(|a| a.id.clone()) else { return };
        d.delegated_open(&child, window, cx);
        d.delegated_hold_push(120, cx.reduce_motion());
    }),
    ("delegate-back-mid", |d, window, cx| {
        if d.delegated_back(window, cx) {
            d.delegated_hold_push(120, cx.reduce_motion());
        }
    }),
    ("reduce-motion", |_, _, cx| cx.set_reduce_motion(true)),
    ("top-new-session", |d, window, cx| d.start_session_action(window, cx)),
    ("top-provisional", |d, _, _| {
        let id = d.session().map(str::to_string);
        if let Some(a) = d.agents.list.iter_mut().find(|a| Some(&a.id) == id.as_ref()) {
            a.title = "can you fix the login redirect when the token expires".into();
            a.provisional = true;
        }
    }),
    ("delegate-solid", |d, window, cx| {
        cx.set_global(crate::desktop::ReduceTransparency(true));
        if let Some(agent) = d.session().map(str::to_string) {
            d.delegated_set_open(&agent, true, window, cx);
        }
    }),
    ("compose", |d, window, cx| d.new_session(Some("Fix the flaky parser test".into()), true, window, cx)),
    ("compose-send", |d, window, cx| d.start_session(window, cx)),
    ("compose-local", |d, window, cx| {
        d.store.agents.start_as_chat = true;
        d.new_session(Some("Fix the flaky parser test".into()), false, window, cx);
    }),
    ("share-reports", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let Some(view) = d.chats.views.get(&agent).cloned() else { return };
        view.update(cx, |v, cx| {
            let s = v.session();
            let Some(ix) = s.rows.iter().position(|r| matches!(r, Row::Reports { .. })) else { return };
            let id = s.ids[ix].clone();
            let open = s.open(&id, false);
            v.list().scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
            if !open {
                v.toggle_row(&id, false, cx);
            }
        });
    }),
    ("chat-fold-open", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let Some(view) = d.chats.views.get(&agent).cloned() else { return };
        view.update(cx, |v, cx| {
            let s = v.session();
            let Some(ix) = s.rows.iter().position(|r| matches!(r, Row::Fold { turn } if !chat::at_work_on(&s.transcript, chat::folded(&s.transcript, *turn))))
            else {
                return;
            };
            let id = s.ids[ix].clone();
            v.list().scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
            v.toggle_row(&id, false, cx);
        });
    }),
    ("chat-live-open", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let Some(view) = d.chats.views.get(&agent).cloned() else { return };
        view.update(cx, |v, cx| {
            let Some(fold) = v.session().live_tail().map(|f| format!("{}#fold", v.session().transcript.turns[f].id)) else { return };
            v.toggle_row(&fold, false, cx);
        });
    }),
    ("chat-live-step", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let command =
            "git log --oneline --decorate --graph device-native-copy..origin/main -- packages/desktop/crates/pocket/src/chat packages/desktop/crates/chat/src";
        let items = serde_json::json!([
            {"id": "b4", "seq": 100, "ts": ts, "kind": "tool", "call": {"toolUseId": "tu-b4", "name": "Bash", "detail": {"kind": "shell", "command": command}}},
        ]);
        if let Ok(items) = serde_json::from_value(items) {
            d.agents.apply(agents::Event::Items(agent, items));
            cx.notify();
        }
    }),
    ("chat-tools-open", |d, _, cx| _ = open_phase(d, is_call, cx)),
    ("chat-thinking-open", |d, _, cx| {
        if let Some((tools, Block::Thinking(m))) = open_phase(d, |b| matches!(b, Block::Thinking(_)), cx) {
            tools.update(cx, |t, cx| t.toggle(&m.id, false, None, cx));
        }
    }),
    ("chat-detail-open", |d, _, cx| {
        if let Some((tools, Block::Tool(call))) = open_phase(d, opens, cx) {
            tools.update(cx, |t, cx| t.toggle(&call.id, false, tool_row::colour(&call), cx));
        }
    }),
    ("chat-edit-open", |d, _, cx| {
        if let Some((tools, Block::Tool(call))) = open_phase(d, |b| matches!(b, Block::Tool(c) if tool_row::colour(c).is_some()), cx) {
            tools.update(cx, |t, cx| t.toggle(&call.id, false, tool_row::colour(&call), cx));
        }
    }),
    ("chat-sub-open", |d, _, cx| open_agent(d, |c| c.status != chat::ToolStatus::Running, cx)),
    ("chat-details-open", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let Some(v) = d.chats.views.get(&agent).cloned() else { return };
        let (shut, calls, tools) = {
            let (s, tools) = (v.read(cx).session(), v.read(cx).tools());
            let shut: Vec<String> = s
                .rows
                .iter()
                .zip(&s.ids)
                .filter(|(r, id)| matches!(r, Row::Fold { .. } | Row::Phase { .. }) && !s.open(id, false))
                .map(|(_, id)| id.clone())
                .collect();
            let calls: Vec<_> = s.transcript.turns.iter().flat_map(|t| &t.blocks).filter(|b| opens(b)).cloned().collect();
            (shut, calls, tools)
        };
        for id in shut {
            v.update(cx, |v, cx| v.toggle_row(&id, false, cx));
        }
        tools.update(cx, |t, cx| {
            for b in calls {
                if let Block::Tool(call) = b {
                    t.toggle(&call.id, false, tool_row::colour(&call), cx);
                }
            }
        });
    }),
    ("chat-question-open", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let Some(view) = d.chats.views.get(&agent).cloned() else { return };
        view.update(cx, |v, cx| {
            let Some(ix) = v.session().rows.iter().position(|r| matches!(r, Row::Question { .. })) else { return };
            let id = v.session().ids[ix].clone();
            v.reveal(ix, cx);
            v.toggle_expanded(&id, cx);
        });
    }),
    ("chat-mcp-open", |d, _, cx| _ = open_phase(d, |b| matches!(b, Block::Tool(c) if c.name.starts_with("mcp__")), cx)),
    ("chat-scrolled-down", |d, _, cx| {
        if let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) {
            v.update(cx, |v, cx| {
                v.list().scroll_by(px(560.));
                cx.notify();
            });
        }
    }),
    ("chat-sub-open-running", |d, _, cx| open_agent(d, |c| c.status == chat::ToolStatus::Running, cx)),
    // Streams into the sub-agent fixture's running `tu-t2` as pocketd would: its command finishes, it reports, and
    // spawns a sub-agent of its own that searches. A finished tool keeps the time it started, as in pocketd.
    ("chat-sub-live", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let items = serde_json::json!([
            {"id": "c4", "seq": 100, "ts": ts - 61_000, "kind": "tool", "parentToolUseId": "tu-t2", "call": {"toolUseId": "tu-c4", "name": "Bash", "detail": {"kind": "shell", "command": "npx depcheck"}, "status": "ok", "output": "Unused dependencies\n* left-pad", "durationMs": 4100}},
            {"id": "c5", "seq": 101, "ts": ts, "kind": "tool", "parentToolUseId": "tu-t2", "call": {"toolUseId": "tu-c5", "name": "Task", "detail": {"kind": "task", "description": "Check who imports left-pad"}}},
            {"id": "c6", "seq": 102, "ts": ts, "kind": "tool", "parentToolUseId": "tu-c5", "call": {"toolUseId": "tu-c6", "name": "Grep", "detail": {"kind": "search", "query": "left-pad"}, "status": "ok", "output": "no matches", "durationMs": 30}},
            {"id": "c7", "seq": 103, "ts": ts, "kind": "assistant", "parentToolUseId": "tu-c5", "text": "Nothing imports left-pad."},
        ]);
        if let Ok(items) = serde_json::from_value(items) {
            d.agents.apply(agents::Event::Items(agent, items));
            cx.notify();
        }
    }),
    ("chat-background-folded", |d, _, cx| {
        d.chats.composer.update(cx, |c, _| c.background_folded = true);
        cx.notify();
    }),
    ("chat-background-show", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let task =
            d.chats.views.get(&agent).and_then(|v| chat::in_background(&v.read(cx).session().transcript.turns).last().map(|(turn, block, _)| (turn, block)));
        if let Some((turn, block)) = task {
            d.chat_show_block(&agent, turn, block, cx);
        }
    }),
    ("chat-agent-map", |d, window, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chats.map.update(cx, |m, cx| m.toggle(&agent, window, cx));
        }
    }),
    // After `chat-agent-map`: the details of the first sub-agent still at work, else the first.
    ("chat-agent-map-detail", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let Some(v) = d.chats.views.get(&agent) else { return };
        let t = v.read(cx).transcript();
        let map = chat::spawned(&t);
        let Some(ix) = map.iter().position(|s| s.call.status == chat::ToolStatus::Running).or((!map.is_empty()).then_some(0)) else { return };
        let call = map[ix].call.id.clone();
        d.chats.map.update(cx, |m, cx| m.show(ix + 1, &call, cx));
    }),
    ("chat-scrolled-up", |d, _, cx| scroll_back(d, 30, cx)),
    ("chat-top", |d, _, cx| scroll_back(d, usize::MAX, cx)),
    // Into the first reply, so the first prompt sticks.
    ("chat-sticky", |d, _, cx| scroll_from_prompt(d, 0, 2, cx)),
    // The row over the second prompt at the top, so that prompt shows just under it and pushes the first one's card.
    ("chat-sticky-pushed", |d, _, cx| scroll_from_prompt(d, 1, -1, cx)),
    // After `chat-sticky-pushed` has laid that row out: on until the second prompt's bubble is 30px from the top, partway into the card.
    ("chat-sticky-push-in", |d, _, cx| {
        let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) else { return };
        v.update(cx, |v, cx| {
            let Some(ix) = v.session().rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Prompt { .. })).nth(1).map(|(ix, _)| ix) else { return };
            let Some(above) = ix.checked_sub(1).and_then(|i| v.list().bounds_for_item(i)) else { return };
            let gap = chat::top_gap(v.session().rows.get(ix - 1), &v.session().rows[ix]);
            v.list().scroll_to(ListOffset { item_ix: ix - 1, offset_in_item: px((f32::from(above.size.height) + gap - 30.).max(0.)) });
            cx.notify();
        });
    }),
    ("chat-sticky-open", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        if let Some(v) = d.chats.views.get(&agent) {
            v.update(cx, |v, cx| {
                v.sticky_open = v.session().rows.iter().position(|r| matches!(r, Row::Prompt { .. })).map(|ix| v.session().ids[ix].clone());
                cx.notify();
            });
        }
    }),
    // The first reply's last two blocks over its wide table (chat/wide-table.json), so the narrow table above shows
    // too. By row, not by pixels: the list knows only measured heights, so a pixel scroll lands wherever the rows it
    // skips were never laid out.
    ("chat-table", |d, _, cx| {
        let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) else { return };
        let Some(ix) = first_reply_end(d, cx) else { return };
        v.update(cx, |v, cx| {
            v.list().scroll_to(ListOffset { item_ix: ix.saturating_sub(2), offset_in_item: px(0.) });
            cx.notify();
        });
    }),
    // A sideways swipe over the wide table, so it shows scrolled partway.
    ("chat-table-swipe", |d, window, cx| swipe(d, first_reply_end, -160., window, cx)),
    // A swipe past its far end, so it shows scrolled all the way.
    ("chat-table-end", |d, window, cx| swipe(d, first_reply_end, -4000., window, cx)),
    ("chat-jump", |d, window, cx| {
        if let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) {
            v.update(cx, |v, cx| v.jump_to_bottom(window, cx));
        }
    }),
    ("chat-code-swipe", |d, window, cx| swipe(d, last_code, -160., window, cx)),
    ("chat-typed", |d, window, cx| d.set_chat_text("Refactor the parser", window, cx)),
    ("chat-select-pill", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        d.chats.select.update(cx, |s, _| s.pill(agent, point(px(520.), px(240.)), "Found it.".into()));
    }),
    ("chat-pills", |d, window, cx| {
        let text = "Use /apple-design on `composer.rs`, then:\n```rust\nfn quiet() {}\n```";
        let content = gpui_kit::component::input::InputContent::new(text)
            .with_token(4..17, crate::composer::pills::command_token("apple-design"))
            .expect("the pill's text");
        d.chats.input.update(cx, |s, cx| s.set_value(content, window, cx));
        cx.notify();
    }),
    // A draft with a list, emphasis, links, a fenced block and a dropped file.
    ("chat-rich", |d, window, cx| {
        d.set_chat_text(RICH, window, cx);
        d.chats.composer.update(cx, |c, _| c.draft.drop_files(&[RICH_FILE.into()]));
    }),
    // The same draft sent, as its bubble shows it.
    ("chat-rich-sent", |d, _, cx| {
        let mut draft = crate::composer::Draft::default();
        draft.drop_files(&[RICH_FILE.into()]);
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Send(draft.prompt(RICH_SENT)), cx);
        }
    }),
    ("chat-model-open", |d, _, cx| {
        d.chats.composer.update(cx, |c, _| c.draft.toggle(Menu::Model));
        cx.notify();
    }),
    ("chat-access", |d, _, cx| {
        if let Some(a) = d.session().map(str::to_string).and_then(|id| d.agents.list.iter_mut().find(|a| a.id == id)) {
            (a.chat_only, a.access) = (true, Some("edits".into()));
        }
        cx.notify();
    }),
    ("chat-access-open", |d, _, cx| {
        d.chats.composer.update(cx, |c, _| c.draft.toggle(Menu::Access));
        cx.notify();
    }),
    ("chat-slash", |d, window, cx| d.type_text(Prompt::Chat, "/", window, cx)),
    ("chat-slash-re", |d, window, cx| d.type_text(Prompt::Chat, "/re", window, cx)),
    ("chat-slash-mcp", |d, window, cx| d.type_text(Prompt::Chat, "/mc", window, cx)),
    ("chat-mcp", |d, window, cx| d.type_text(Prompt::Chat, "Look it up with @mcp/", window, cx)),
    ("chat-mcp-li", |d, window, cx| d.type_text(Prompt::Chat, "Look it up with @mcp/li", window, cx)),
    ("chat-mention", |d, window, cx| d.type_text(Prompt::Chat, "Look at @", window, cx)),
    ("chat-mention-rea", |d, window, cx| d.type_text(Prompt::Chat, "Look at @rea", window, cx)),
    ("new-slash", |d, window, cx| d.type_text(Prompt::Launch, "/", window, cx)),
    ("new-mention", |d, window, cx| d.type_text(Prompt::Launch, "Look at @", window, cx)),
    ("chat-marked", |d, window, cx| d.set_chat_text("/review 482 then check @src/fold.rs and @docs/", window, cx)),
    ("chat-marked-sent", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(
                &agent,
                Command::Send("Look at @src/parser.rs and @docs/adr/0003-desktop-code-layout.md, then fold the tool runs. Mail dev@pocket.app".into()),
                cx,
            );
        }
    }),
    ("chat-command-sent", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Send("/review 482".into()), cx);
        }
    }),
    ("chat-goal", |d, _, cx| {
        let goal = agents::Goal {
            objective: "Every parser test passes and the CI lint job is green".into(),
            status: agents::GoalStatus::Active,
            tokens_used: 16510,
            token_budget: 50000,
        };
        if let Some(a) = d.session().map(str::to_string).and_then(|id| d.agents.list.iter_mut().find(|a| a.id == id)) {
            a.goal = Some(goal);
        }
        cx.notify();
    }),
    ("chat-goal-paused", |d, _, cx| {
        if let Some(goal) = d.session().map(str::to_string).and_then(|id| d.agents.list.iter_mut().find(|a| a.id == id)).and_then(|a| a.goal.as_mut()) {
            goal.status = agents::GoalStatus::Paused;
        }
        cx.notify();
    }),
    ("chat-goal-open", |d, _, cx| {
        d.chats.composer.update(cx, |c, _| c.draft.toggle(Menu::Goal));
        cx.notify();
    }),
    ("chat-typed-long", |d, window, cx| {
        let text = "Refactor the parser so each tool call folds into its turn.\nKeep the row ids stable and add a test for every kind.";
        d.set_chat_text(text, window, cx);
    }),
    ("chat-sent", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Send("Now run the parser tests".into()), cx);
        }
    }),
    ("chat-turn", |d, _, _| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.outbox.prompt(&agent, "Walk through the fold once more");
        }
    }),
    ("chat-queue-pocketd", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Send("Also fix the lint warnings".into()), cx);
            d.chat_command(&agent, Command::Send("Then run the parser tests".into()), cx);
        }
    }),
    // Queues a send as the composer does while the agent works, without the fixture echoing it.
    ("chat-queued", |d, _, cx| {
        if let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) {
            v.update(cx, |v, cx| {
                v.session_mut().outgoing.push("Now run the parser tests".into(), true, crate::util::now_ms());
                cx.notify();
            });
        }
    }),
    // A command sent into the running turn, which Claude holds until the turn ends, without the fixture echoing it.
    ("chat-command-steered", |d, _, cx| {
        if let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) {
            v.update(cx, |v, cx| {
                v.session_mut().outgoing.steer_text("/goal Every parser test passes".into(), crate::util::now_ms());
                cx.notify();
            });
        }
    }),
    ("chat-queued-away", |d, window, cx| {
        if let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) {
            v.update(cx, |v, _| _ = v.session_mut().outgoing.push("Now run the parser tests".into(), true, crate::util::now_ms()));
        }
        d.new_session(None, true, window, cx);
    }),
    ("chat-sent-commit", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Send("Then commit the rename".into()), cx);
        }
    }),
    ("chat-stop", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Interrupt, cx);
        }
    }),
    ("chat-send-now", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::SendNow, cx);
        }
    }),
    ("chat-queue-remove", |d, window, cx| {
        if let Some((agent, send)) = first_queued(d, cx) {
            d.chat_queue_remove(&agent, send, window, cx);
        }
    }),
    ("chat-queue-edit", |d, window, cx| {
        if let Some((agent, send)) = first_queued(d, cx) {
            d.chat_queue_edit(&agent, send, window, cx);
        }
    }),
    ("chat-queue-steer", |d, window, cx| {
        if let Some((agent, send)) = first_queued(d, cx) {
            d.chat_queue_steer(&agent, send, window, cx);
        }
    }),
    ("chat-resume", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_queue_resume(&agent, cx);
        }
    }),
    ("chat-compact", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.chat_command(&agent, Command::Send("/compact".into()), cx);
        }
    }),
    // Another agent's chat: one already open, else the first other agent's.
    ("chat-other", |d, window, cx| {
        let here = d.session().map(str::to_string);
        let others: Vec<(String, String)> =
            d.agents.list.iter().filter(|a| Some(&a.id) != here.as_ref()).map(|a| (a.id.clone(), a.terminal_id.clone())).collect();
        let Some((agent, terminal)) = others.iter().find(|(_, t)| d.store.chats.contains(t)).or(others.first()).cloned() else { return };
        d.store.chats.insert(terminal.clone());
        d.focus_agent(&agent, window, cx);
        d.focus_chat_or_terminal(terminal, window, cx);
    }),
    ("chat-exit", |d, _, _| fixture(d, "exit")),
    ("chat-compacted", |d, _, _| fixture(d, "compaction-after-result")),
    ("chat-clear", |d, _, _| fixture(d, "clear")),
    ("chat-restart", |d, _, _| fixture(d, "restart")),
    ("chat-permission", |d, _, _| fixture(d, "permission")),
    ("chat-machine-permission", |d, _, _| fixture(d, "machine-permission")),
    ("chat-machine-always", |d, _, _| {
        if let Some(ask) = d.agents.pending.iter().find(|ask| ask.machine.is_some()) {
            d.outbox.resolve(&ask.request_id, agents::Decision::Always);
        }
    }),
    ("chat-question", |d, _, _| fixture(d, "question")),
    ("chat-sub-agent", |d, _, _| fixture(d, "sub-agent")),
    ("chat-perf", |d, _, _| fixture(d, "perf-1200")),
    ("chat-stream-code", |d, _, _| fixture(d, "stream-code")),
    ("worktree", |d, _, cx| d.worktree = d.cwd(cx).and_then(|cwd| d.worktree_of(&cwd)).map(|w| w.path.clone())),
    ("focus", |d, window, cx| d.toggle_focus(&ToggleFocus, window, cx)),
    ("sidebar", |d, window, cx| d.toggle_sidebar(&ToggleSidebar, window, cx)),
    ("window-min", |_, window, _| window.resize(crate::desktop::geometry::MIN_WINDOW)),
    ("sidebar-wide", |d, _, cx| d.drag_edge(crate::desktop::chrome::Column::Projects, 420., cx)),
    // The collapsed sidebar's drawer out, as resting on the window's left edge brings it; run after `sidebar`.
    ("drawer", |d, _, cx| {
        d.sidebar.update(cx, |s, _| s.drawer.open = true);
        cx.notify();
    }),
    ("add-menu", |d, _, cx| d.sidebar.read(cx).header.clone().update(cx, |h, cx| h.show(HeaderMenu::Add, cx))),
    ("organize-menu", |d, _, cx| d.sidebar.read(cx).header.clone().update(cx, |h, cx| h.show(HeaderMenu::Organize, cx))),
    ("sections", |d, _, cx| {
        let projects = d.projects(cx);
        let sections = &mut d.store.sections;
        let work = sections.add_group("Work");
        sections.add_group("Side");
        for p in projects.iter().skip(1).step_by(2) {
            sections.set_group(p, Some(work));
        }
        if let Some(p) = projects.last() {
            sections.pin(store::sections::Pin::Project(p.clone()));
        }
        let first = projects.first().cloned().unwrap_or_default();
        if let Some(w) = d.listed_trees(&first).and_then(|ts| ts.into_iter().find(|w| !w.main)) {
            d.store.sections.pin(store::sections::Pin::Tree { project: first, tree: w.path });
        }
    }),
    ("filter", |d, window, cx| {
        d.open_filter(window, cx);
        d.sidebar.read(cx).header.read(cx).filter.input.clone().update(cx, |s, cx| s.set_value("fix", window, cx));
    }),
    ("explore", |d, _, cx| {
        d.show_panel(workspace::Panel::Files, cx);
        d.refresh_git(cx);
    }),
    ("explore-search", |d, window, cx| {
        let explorer = d.explorer.clone();
        explorer.update(cx, |e, cx| e.open_search(window, cx));
    }),
    ("tree-menu", |d, window, cx| {
        let Some(root) = d.explore_root(cx).map(PathBuf::from) else { return };
        d.explorer.update(cx, |e, cx| {
            let target = e.tree.get(&root).and_then(|l| l.first()).map(|(dir, p)| (p.clone(), *dir));
            e.menu = Some(TreeMenu::new(target, point(px(1150.), px(112.)), false, true, window.viewport_size().width));
            cx.notify();
        });
    }),
    ("tree-menu-down", |d, window, cx| d.tree_menu_arrow(&TreeMenuArrow(Arrow::Down), window, cx)),
    ("tree-mentioned", |d, _, cx| {
        if let Some(c) = d.chat_choices(cx).into_iter().next() {
            d.show_notice(Notice::Mentioned { provider: c.provider, title: c.title }, cx);
        }
    }),
    ("changes", |d, _, cx| {
        d.open_changes(None, false, cx);
        d.refresh_graph(cx);
    }),
    ("changes-narrow", |d, _, cx| {
        d.open_changes(None, false, cx);
        d.refresh_graph(cx);
    }),
    // The Changes panel previewing its first file, as wide as its pane lets it; after `sidebar` it has room for a column beside the preview.
    ("changes-preview", |d, _, cx| {
        d.show_panel(workspace::Panel::Changes, cx);
        d.refresh_graph(cx);
        if let Some(path) = d.repo(cx).and_then(|r| r.files.first()).map(|f| f.path.clone()) {
            d.changes.update(cx, |c, cx| c.show(path, At::Working, cx));
        }
    }),
    // The Changes panel zoomed over the window, wide enough for a diff's two sides; run before `changes-preview`.
    ("changes-wide", |d, _, cx| {
        d.show_panel(workspace::Panel::Changes, cx);
        if let Some(tree) = d.place(cx) {
            d.workspace(&tree, cx, |w| w.tree.zoomed = w.panel_tab(workspace::Panel::Changes).map(|(p, _)| p));
        }
    }),
    // The narrow Changes feed scrolled so the row at `CAPTURE_FEED` (default 3) is at its top, under the pinned head of the card it is in.
    ("feed-scroll", |d, _, cx| {
        let at = std::env::var("CAPTURE_FEED").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
        d.changes.update(cx, |c, cx| c.scroll_feed_to(at, cx));
    }),
    // The graph as dragged to a quarter of the Changes height, as a saved share would leave it.
    ("graph-share", |d, _, cx| {
        d.graph.update(cx, |g, cx| {
            g.share = Some(0.25);
            cx.notify();
        })
    }),
    ("diff-unified", |d, _, cx| {
        d.store.diff.split = false;
        d.apply_diff_style(cx);
    }),
    ("files-drill", |d, _, cx| {
        d.open_changes(None, false, cx);
        d.show_panel(workspace::Panel::Files, cx);
        if let Some(path) = d.cwd(cx).zip(d.repo(cx).and_then(|r| r.files.first())).map(|(root, f)| format!("{root}/{}", f.path)) {
            d.explorer.update(cx, |e, cx| e.open(path, false, cx));
        }
    }),
    ("changes-clean", |d, _, cx| {
        d.show_panel(workspace::Panel::Changes, cx);
        if let Some(repo) = d.cwd(cx).and_then(|cwd| d.repos.get_mut(&cwd)) {
            Arc::make_mut(repo).files.clear();
        }
        d.refresh_graph(cx);
    }),
    ("branch-tree", |d, _, cx| {
        let Some(p) = d.project.clone() else { return };
        if let Some(w) = d.listed_trees(&p).and_then(|ts| ts.into_iter().find(|w| !w.main)) {
            d.select_tree(p, Some(w.path), cx);
            d.refresh_git(cx);
        }
    }),
    ("compare", |d, _, cx| {
        d.sync_changes(cx);
        d.changes.update(cx, |c, cx| c.change_scope(|s| s.compare = true, cx));
    }),
    ("compare-menu", |d, window, cx| {
        d.sync_changes(cx);
        d.changes.update(cx, |c, cx| c.toggle_compare_menu(window, cx));
    }),
    ("compare-file", |d, _, cx| {
        if let Some(path) = d.changes.read(cx).compared_first() {
            d.changes.update(cx, |c, cx| c.open_compare_file(path, false, cx));
        }
    }),
    ("graph-expand", |d, _, cx| d.graph.update(cx, |g, cx| g.toggle_commit(0, cx))),
    ("graph-file", |d, _, cx| {
        if let Some(doc) = d.graph.read(cx).file_doc(0, 0) {
            d.open_doc(doc, false, cx);
        }
    }),
    ("graph-commit", |d, _, cx| {
        if let Some(sha) = d.graph.read(cx).commits.first().map(|c| c.sha.clone()) {
            d.open_doc(Doc::Commit(sha), false, cx);
        }
    }),
    ("graph-commit-root", |d, _, cx| {
        if let Some(sha) = d.graph.read(cx).commits.last().map(|c| c.sha.clone()) {
            d.open_doc(Doc::Commit(sha), false, cx);
        }
    }),
    ("tab-menu", |d, _, cx| {
        let pane = d.focused_pane(cx);
        d.panels.update(cx, |p, cx| p.set_menu(Some(workspace::Place::Pane(Some(pane))), cx));
    }),
    // The focused pane expanded over the pane card; run after a step that splits, such as `explore`.
    ("pane-zoom", |d, window, cx| d.zoom_pane(&crate::actions::ZoomPane, window, cx)),
    // The split's last pane squeezed to 300px and given a second tab, so its inactive tab shows only its icon; run after `explore`.
    ("pane-narrow", |d, _, cx| {
        let (Some(tree), w) = (d.place(cx), d.panels.read(cx).bounds.w) else { return };
        d.workspace(&tree, cx, |ws| {
            if let workspace::tree::Node::Split { sizes, children, .. } = &mut ws.tree.root {
                let n = sizes.len() as f32;
                let last = 300. / w;
                *sizes = (0..children.len()).map(|i| if i + 1 == children.len() { last } else { (1. - last) / (n - 1.) }).collect();
            }
            if let Some(&(pane, _)) = ws.tree.layout(workspace::tree::UNIT).last() {
                ws.open_panel(workspace::Panel::Changes, Some(pane));
            }
        });
    }),
    // The focused session's right-click menu: its row's.
    ("session-menu", |d, _, cx| {
        let Some(workspace::Tab::Term(t)) = d.pane_tab(d.focused_pane(cx), cx) else { return };
        d.row_menu = d.summary(&t).map(|s| RowMenu::Session(s.id.clone()));
    }),
    ("term-menu", |d, _, _| d.terminal.menu = d.terminal.focused.clone().map(|p| (p, point(px(520.), px(300.))))),
    ("browser", |d, window, cx| d.open_browser(None, window, cx)),
    ("browser-loading", |d, window, cx| {
        d.open_browser(None, window, cx);
        d.browsers.tabs.values_mut().for_each(|b| b.loading = true);
    }),
    ("pr-overview", |d, _, cx| d.show_pr_side(cx)),
    ("file", |d, _, cx| {
        if let Some(path) = d.cwd(cx).zip(d.repo(cx).and_then(|r| r.files.first())).map(|(root, f)| format!("{root}/{}", f.path)) {
            d.open_file(path, false, cx);
        }
    }),
    ("pill", |d, _, cx| {
        let pill = Quote::prose("README.md", "", "Add to chat").map(|q| (point(px(420.), px(260.)), q));
        d.chat.update(cx, |c, cx| c.offer(pill, cx));
    }),
    ("chat-menu", |d, window, cx| {
        let side = d.chat_side(cx);
        d.chat.update(cx, |c, cx| {
            c.hand(side, cx);
            c.open_menu(window, cx);
        });
    }),
    ("ask-file", |d, _, cx| {
        let pane = d.focused_pane(cx);
        let Some((path, text)) = d.preview.read(cx).pane(pane).and_then(|f| Some((f.file.clone()?, f.text()?.to_string()))) else { return };
        let end = text.match_indices('\n').nth(2).map_or(text.len(), |(i, _)| i);
        let file = Quote::code(&crate::util::basename(&path), &text, 0..end).map(|q| (point(px(420.), px(260.)), q));
        d.chat.update(cx, |c, cx| c.set_file(file, cx));
    }),
    ("add-to-chat", |d, window, cx| {
        let pane = d.focused_pane(cx);
        if let Some(i) = d.diff.view(pane, cx).and_then(|v| v.lines.iter().position(|l| l.kind == Kind::Add)) {
            d.open_composer(pane, i, window, cx);
        }
    }),
    ("inbox", |d, _, cx| d.toggle_inbox(cx)),
    ("inbox-cases", |d, _, _| seed_inbox(d)),
    ("inbox-no-questions", |d, _, _| {
        d.agents.pending.retain(|p| p.tool_name != "AskUserQuestion");
        d.agents.list.iter_mut().filter(|a| a.id == "crash" || a.id == "haptics").for_each(|a| a.status = "idle".into());
    }),
    ("inbox-updates", |d, _, cx| d.inbox(cx).update(cx, |i, cx| i.show_tab(crate::inbox::Tab::Updates, cx))),
    ("inbox-observe", |d, _, _| d.agents.scopes = vec!["read".into()]),
    ("activity", |d, window, cx| d.open_activity(window, cx)),
    ("activity-panel", |d, window, cx| {
        if let Some(id) = d.agents.list.iter().find(|a| a.status == "needsYou").map(|a| a.id.clone()) {
            d.preview_session(&id, window, cx);
        }
    }),
    ("activity-filtered", |d, _, cx| {
        if let Some(p) = d.project.clone() {
            d.activity.update(cx, |a, _| a.pick(crate::activity::Menu::Project, &p));
        }
        d.activity.update(cx, |a, cx| a.show(crate::activity::Menu::Project, cx));
        d.activity_changed(cx);
        cx.notify();
    }),
    ("chat-only-done", |d, _, _| {
        for a in d.agents.list.iter_mut() {
            (a.chat_only, a.status) = if a.id == "parser" { (true, "done".into()) } else { (a.chat_only, "idle".into()) };
        }
    }),
    ("design", |d, window, cx| d.open_design(None, window, cx)),
    ("design-sidebar", |d, window, cx| {
        let paths: Vec<String> = d.store.projects.iter().filter(|p| !p.starts_with("//")).cloned().collect();
        for (path, id) in paths.iter().zip(["p-zoes", "p-home", "p-research"]) {
            d.store.ids.insert(path.clone(), id.to_string());
        }
        d.design_pump(window, cx);
        let ids = d.local_project_ids(&paths[0]);
        d.open_design(Some(ids), window, cx);
    }),
    ("design-open", |d, window, cx| {
        d.open_design(None, window, cx);
        d.open_design_tab(&first_design(), window, cx);
    }),
    ("design-split", |d, window, cx| d.open_design_tab(&first_design(), window, cx)),
    ("design-focus", |d, _, cx| d.capture_design_focus(&first_design(), cx)),
    ("design-phone", |d, _, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.set_device(web::design::Device::Phone, cx));
    }),
    ("design-pick", |d, _, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.pick_for_capture("#headline", "h1", "Kyoto travel guide", 64., cx));
    }),
    ("design-edit", |d, window, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| {
            e.type_value("Kyoto, slowly", window, cx);
            e.apply(window, cx);
        });
    }),
    ("design-narrow", |d, _, cx| {
        let (Some(tree), w) = (d.place(cx), d.panels.read(cx).bounds.w) else { return };
        d.workspace(&tree, cx, |ws| {
            if let workspace::tree::Node::Split { sizes, .. } = &mut ws.tree.root {
                *sizes = vec![1. - 410. / w, 410. / w];
            }
        });
    }),
    // Beside two stacked panes, which leave the design any width.
    ("design-sliver", |d, _, cx| {
        let (Some(tree), w) = (d.place(cx), d.panels.read(cx).bounds.w) else { return };
        d.workspace(&tree, cx, |ws| {
            let chat = ws.term_pane();
            ws.tree.split(chat, workspace::tree::Edge::Bottom, workspace::Tab::Panel(workspace::Panel::Changes));
            if let workspace::tree::Node::Split { sizes, .. } = &mut ws.tree.root {
                *sizes = vec![1. - 255. / w, 255. / w];
            }
        });
    }),
    // Another window saves while an edit is being typed; after `design-pick`.
    ("design-moved", |d, window, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| {
            e.type_value("Kyoto, slowly", window, cx);
            e.content_changed(e.rev() + 1, cx);
        });
    }),
    ("design-offline", |d, _, cx| d.capture_editor(&first_design(), cx, |e, cx| e.offline_for_capture(cx))),
    ("design-pause", |d, _, cx| d.capture_editor(&first_design(), cx, |e, cx| e.toggle_follow(cx))),
    ("design-small-window", |_, window, _| window.resize(size(px(740.), px(800.)))),
    ("design-tablet", |d, _, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.set_device(web::design::Device::Tablet, cx));
    }),
    ("design-preview", |d, _, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.set_mode(web::design::Mode::Preview, cx));
    }),
    ("design-source", |d, window, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.toggle_source(window, cx));
    }),
    ("design-zoom-menu", |d, _, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.open_zoom_menu(cx));
    }),
    ("design-pick-color", |d, window, cx| {
        d.capture_editor(&first_design(), cx, |e, cx| e.color_for_capture("#e44a2c", window, cx));
    }),
    ("design-undo", |d, _, cx| d.capture_editor(&first_design(), cx, |e, cx| e.undo(cx))),
    ("design-save-page", |d, _, cx| {
        if let Some(agent) = d.session().map(str::to_string) {
            d.save_design_page(&agent, "tu-t2", cx);
        }
    }),
    ("design-projects", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| {
            p.toggle_project("p-zoes", cx);
            p.toggle_project("p-home", cx);
        });
    }),
    ("design-folder", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| p.pick_scope(crate::design::library::Scope::Folder(format!("{FIXTURE_DESIGN}0000000000f1")), cx));
    }),
    ("design-filter", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| p.open_filter(cx));
    }),
    ("design-new-folder", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| p.open_dialog(crate::design::Dialog::New { designs: Vec::new() }, window, cx));
    }),
    ("design-empty-folder", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| p.pick_scope(crate::design::library::Scope::Folder(format!("{FIXTURE_DESIGN}0000000000f4")), cx));
    }),
    ("design-move", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| {
            let ids = [1, 5].map(|n| format!("{FIXTURE_DESIGN}{n:012}"));
            p.picks.press_select();
            ids.iter().for_each(|id| p.picks.toggle(id));
            p.menu = Some(crate::design::Menu::MovePicked);
            cx.notify();
        });
    }),
    ("design-delete-hidden", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| {
            p.toggle_project("p-zoes", cx);
            p.open_dialog(crate::design::Dialog::Delete { id: format!("{FIXTURE_DESIGN}0000000000f1") }, window, cx);
        });
    }),
    ("design-selected", |d, window, cx| {
        d.open_design(None, window, cx);
        d.browsers.design.update(cx, |p, cx| {
            p.picks.press_select();
            [1, 2, 4].iter().for_each(|n| p.picks.toggle(&format!("{FIXTURE_DESIGN}{n:012}")));
            cx.notify();
        });
    }),
    ("board", |d, window, cx| d.open_board(window, cx)),
    ("board-list", |d, _, cx| {
        d.board.update(cx, |b, _| b.set_layout(crate::board::Layout::List));
        cx.notify();
    }),
    ("board-search", |d, _, cx| {
        d.board.update(cx, |b, _| b.searching = true);
        cx.notify();
    }),
    ("board-list-scrolled", |d, _, cx| {
        let more: Vec<_> = (0..3)
            .flat_map(|n| d.agents.board.tickets.iter().map(move |t| (n, t.clone())))
            .map(|(n, t)| agents::tickets::Ticket { id: format!("{}-{n}", t.id), ..t })
            .collect();
        Arc::make_mut(&mut d.agents.board).tickets.extend(more);
        d.board_changed(cx);
        d.board.update(cx, |b, _| b.rows_list.scroll_to(ListOffset { item_ix: 2, offset_in_item: px(6.) }));
        cx.notify();
    }),
    ("board-closed", |d, _, cx| {
        d.board.update(cx, |b, _| b.show_closed = true);
        d.board_changed(cx);
        cx.notify();
    }),
    ("board-new", |d, window, cx| d.board.update(cx, |b, cx| b.focus_composer(window, cx))),
    ("board-empty", |d, _, cx| {
        Arc::make_mut(&mut d.agents.board).tickets.clear();
        d.board_changed(cx);
        cx.notify();
    }),
    ("board-ticket", |d, window, cx| d.edit_ticket("t1", window, cx)),
    ("board-nomatch", |d, _, cx| {
        d.board.update(cx, |b, _| b.filters.query = "nothing is called this".into());
        d.board_changed(cx);
        cx.notify();
    }),
    ("board-card-menu", |d, _, cx| {
        let tickets = &d.agents.board.tickets;
        let Some(id) = tickets.iter().find(|t| t.id == "t5").or(tickets.last()).map(|t| t.id.clone()) else { return };
        d.board.update(cx, |b, _| b.toggle_menu(crate::board::Menu::Card { id, at: point(px(700.), px(300.)), sub: None }, None));
        cx.notify();
    }),
    ("board-display", |d, _, cx| {
        d.board.update(cx, |b, _| b.toggle_menu(crate::board::Menu::Display, None));
        cx.notify();
    }),
    ("board-filter", |d, _, cx| {
        d.board.update(cx, |b, _| b.toggle_menu(crate::board::Menu::Filter, None));
        cx.notify();
    }),
    ("board-filtered", |d, _, cx| {
        d.board.update(cx, |b, _| b.filters.priority.toggle(1));
        d.board_changed(cx);
        cx.notify();
    }),
    ("automations", |d, window, cx| d.open_automations(window, cx)),
    ("automations-picked", |d, _, cx| d.automations.update(cx, |a, _| a.open = Some("au2".into()))),
    ("automations-editor", |d, window, cx| {
        let first = d.agents.automations.items.first().map(|a| a.id.clone());
        d.edit_automation(first.as_deref(), window, cx);
    }),
    ("automations-new", |d, window, cx| d.edit_automation(None, window, cx)),
    ("automations-starter", |d, window, cx| {
        let side = d.automations_side(cx);
        d.automations.update(cx, |a, cx| {
            a.set(side);
            a.use_starter(0, window, cx);
        });
    }),
    ("automations-webhook-editor", |d, window, cx| d.edit_automation(Some("au5"), window, cx)),
    ("bots", |d, window, cx| d.open_bots(window, cx)),
    // FIXTURE_FIRST_RUN's new bots: Scout's first message is running, Nova's got no reply.
    ("bot-scout", |d, window, cx| d.open_bot("bot_scout", window, cx)),
    ("bot-nova", |d, window, cx| d.open_bot("bot_nova", window, cx)),
    // The sidebar's Sessions panel, where a Bot's session row names the Bot beside its agent's logo.
    ("sessions-panel", |d, _, cx| {
        d.show_panel(workspace::Panel::Sessions, cx);
    }),
    // The side panel beside the panes: every session of the project, grouped by status.
    ("side-panel", |d, window, cx| {
        session(d, window, cx);
        d.side_panel.show(store::SideTab::Sessions, true);
        cx.notify();
    }),
    ("side-panel-search", |d, window, cx| {
        session(d, window, cx);
        d.side_panel.show(store::SideTab::Sessions, true);
        d.side_panel.seek("fix", window, cx);
    }),
    // Three servers listening under the project's worktrees, as pocketd's `ports.list` would say.
    ("side-panel-ports", |d, window, cx| {
        session(d, window, cx);
        let trees = d.project_trees();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
        let ports = [("pnpm start", 8081, 2 * 3600 + 14 * 60), ("pnpm storybook", 6006, 38 * 60), ("node mock/server.js", 4000, 5 * 60)];
        let listed = ports
            .into_iter()
            .enumerate()
            .map(|(i, (cmd, port, up))| agents::ports::Port {
                pid: 4242 + i as i64,
                port,
                cwd: trees.get(i % trees.len().max(1)).map(|t| t.0.clone()).unwrap_or_default(),
                argv: cmd.split(' ').map(String::from).collect(),
                started_at: now - up,
                ..Default::default()
            })
            .collect();
        d.agents.ports.insert(String::new(), listed);
        d.side_panel.show(store::SideTab::Ports, true);
        cx.notify();
    }),
    // devbox's app-ios with a dev server under it, and devbox's preview proxy at CAPTURE_PREVIEW (FIXTURE_HOST_FILES=1).
    ("side-panel-ports-host", |d, _, cx| {
        let project = "//devbox/home/dev/code/app-ios".to_string();
        d.select_project(project, cx);
        let port = std::env::var("CAPTURE_HOST_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(5173);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
        let dev = agents::ports::Port {
            pid: 7001,
            port,
            cwd: "/home/dev/code/app-ios".into(),
            argv: vec!["pnpm".into(), "dev".into()],
            started_at: now - 90,
            ..Default::default()
        };
        d.agents.ports.insert("devbox".into(), vec![dev]);
        if let Some(socks) = std::env::var("CAPTURE_PREVIEW").ok().and_then(|p| p.parse().ok()) {
            d.fleet.hosts.previews.insert("devbox".into(), socks);
            if let Some(key) = std::env::var("CAPTURE_PREVIEW_KEY").ok().and_then(|s| serde_json::from_str(&s).ok()) {
                d.fleet.hosts.preview_keys.insert("devbox".into(), key);
            }
            web::set_reach("devbox", Some(socks));
        }
        d.side_panel.show(store::SideTab::Ports, true);
        cx.notify();
    }),
    ("side-panel-ports-empty", |d, window, cx| {
        session(d, window, cx);
        d.agents.ports.clear();
        d.side_panel.show(store::SideTab::Ports, true);
        cx.notify();
    }),
    ("open-worktree-in", |d, window, cx| d.open_worktree_in(&crate::actions::OpenWorktreeIn, window, cx)),
    // A right-click on the side panel's first row, which holds the session on screen.
    ("side-panel-row-menu", |d, window, cx| {
        session(d, window, cx);
        d.side_panel.show(store::SideTab::Sessions, true);
        let Some(id) = d.session().map(str::to_string) else { return };
        let menu = crate::desktop::chrome::RowMenu::Session(id);
        d.on_menu_event(crate::sidebar::row_menu::MenuEvent::Context(menu, point(px(1200.), px(150.))), window, cx);
    }),
    // FIXTURE_BOTS's second team: app-ios's PM, on the Local worktree it shares with a plain session waiting on the user.
    ("bots-pm-b", |d, window, cx| d.focus_agent("ios-pm", window, cx)),
    // The Dev app-android's PM hired: a delegated session, so it opens inside its PM's chat and has no sidebar row.
    ("bots-dev", |d, window, cx| d.delegated_open("fix-dev", window, cx)),
    // A plain session waiting on the user, alone on app-ios's Local worktree: the Sessions panel's rows without a Bot.
    ("focus-ios", |d, window, cx| d.focus_agent("ios", window, cx)),
    // A plain Claude session (app-hook's), so the sidebar row and tab carry the Claude logo with no Bot anywhere.
    ("focus-hook", |d, window, cx| d.focus_agent("hook", window, cx)),
    ("settings", |d, window, cx| d.open_settings(&crate::actions::OpenSettings, window, cx)),
    ("settings-appearance", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Appearance, cx))),
    ("settings-notifications", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Notifications, cx))),
    ("settings-keyboard", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Keyboard, cx))),
    ("settings-projects", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Projects, cx))),
    ("settings-agents", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Agents, cx))),
    ("settings-automations", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Automations, cx))),
    ("settings-phone", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Phone, cx))),
    ("settings-cloud", |d, _, cx| {
        d.settings.update(cx, |s, cx| s.set_section(Section::Cloud, cx));
        d.refresh_cloud_on_open(cx);
    }),
    ("cloud-sign-in", |d, _, cx| d.cloud_ask(agents::cloud::Verb::Login, cx)),
    ("gate-github", |d, _, cx| d.pick_provider(crate::sign_in::Provider::GitHub, cx)),
    ("gate-skip", |d, _, cx| d.continue_without_account(cx)),
    ("gate-failed", |d, _, cx| {
        d.settings.update(cx, |s, _| s.sign_in.attempt = crate::sign_in::Attempt::Failed { provider: Some(crate::sign_in::Provider::GitHub), reason: None });
        cx.notify();
    }),
    ("cloud-delete-confirm", |d, _, cx| d.ask(crate::desktop::chrome::Confirm::DeleteCloudAccount("lena-okafor".into()), cx)),
    ("cloud-notice-again", |d, _, cx| {
        d.store.cloud_notice_at = None;
        d.refresh_cloud_on_open(cx);
    }),
    ("design-phones", |d, _, cx| {
        let device = daemon::Device {
            id: "p1".into(),
            name: "Work iPhone".into(),
            platform: "iOS 17.6".into(),
            last_seen_at: crate::util::now_ms() - 48 * 3_600_000,
            legacy: false,
        };
        d.settings.update(cx, |s, _| s.host.devices = Some(vec![device]));
    }),
    ("settings-hosts", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Hosts, cx))),
    ("hosts-pick-devbox", |d, _, cx| d.settings.update(cx, |s, cx| s.select_machine("devbox", cx))),
    ("settings-scroll-end", |d, _, cx| d.settings.update(cx, |s, cx| s.capture_scroll_end(cx))),
    // The real host the remote hosts e2e runs against; see `.ui-review/remote-hosts/`.
    ("vm", |d, _, _| {
        let target =
            hosts::Target::Address { addr: "127.0.0.1".into(), port: 2222, user: "mingo".into(), key_file: Some("/tmp/anywhere-e2e/id_ed25519".into()) };
        if !d.fleet.hosts.list.iter().any(|h| h.target == target) {
            d.outbox.local.host_add(&target);
        }
    }),
    ("wait", |_, _, _| {}),
    // With FIXTURE_CHECKPOINTS: the shown chat's checkpointed turns, as pocketd lists them.
    ("turn-scope", |d, _, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        if let Some(seq) = d.agents.checkpoints.of(&agent).last().map(|t| t.item_seq) {
            d.show_turn(&agent, seq, cx);
        }
    }),
    ("turn-menu", |d, window, cx| {
        d.show_panel(workspace::Panel::Changes, cx);
        d.sync_changes(cx);
        d.changes.update(cx, |c, cx| c.toggle_compare_menu(window, cx));
    }),
    ("turn-scroll", |d, _, cx| scroll_from_prompt(d, 1, 0, cx)),
    // Edit from here on the shown chat's second to last turn: pocketd's preview opens the sheet.
    ("edit-from", |d, _, _| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let turns = d.agents.checkpoints.of(&agent);
        if let Some(seq) = turns.iter().rev().nth(1).or(turns.last()).map(|t| t.item_seq) {
            d.outbox.rewind_preview(&agent, seq);
        }
    }),
    ("rewind-files", |d, _, cx| d.confirm.update(cx, |c, cx| c.accept(cx))),
    // The shown chat's second to last prompt open to edit in place, as its pencil opens it.
    ("edit-prompt", |d, window, cx| {
        let Some(agent) = d.session().map(str::to_string) else { return };
        let turns = d.agents.checkpoints.of(&agent);
        let Some(seq) = turns.iter().rev().nth(1).or(turns.last()).map(|t| t.item_seq) else { return };
        if let Some(view) = d.chats.views.get(&agent).cloned() {
            view.update(cx, |v, cx| v.edit_at(seq, window, cx));
        }
    }),
    // The design's account machines as this Mac's links would show them; the fixture's addresses aren't dialled.
    ("cloud-machines", |d, _, cx| {
        let plan = &mut d.fleet.cloud.plan;
        plan.this_mac("fixture".into());
        let up = |n: u8| agents::direct::Reach::Connected { address: format!("100.64.0.{n}:4518") };
        for (host, reach, sessions) in [("studio", up(9), 3), ("imac", up(12), 2), ("devbox2", up(20), 1)] {
            plan.reach(host, reach);
            plan.sessions(host, (0..sessions).map(|i| format!("{host}-{i}")));
        }
        plan.reach("office", agents::direct::Reach::Unreachable("Can't reach 100.64.0.14:4518".into()));
        cx.notify();
    }),
    // The Machines design's a1-free, reached on the network with no sessions open.
    ("machines-cloud", |d, _, cx| {
        let plan = &mut d.fleet.cloud.plan;
        plan.this_mac("fixture".into());
        plan.reach("a1", agents::direct::Reach::Connected { address: "100.64.0.30:4518".into() });
        plan.sessions("a1", std::iter::empty());
        cx.notify();
    }),
    ("machines-pick-m1", |d, _, cx| d.settings.update(cx, |s, cx| s.select_machine("m1", cx))),
    ("machines-pick-linux", |d, _, cx| d.settings.update(cx, |s, cx| s.select_machine("linux", cx))),
    ("machines-pick-pc", |d, _, cx| d.settings.update(cx, |s, cx| s.select_machine("pc", cx))),
    ("machines-menu-m1", |d, _, cx| capture_menu(d, "m1", cx)),
    ("machines-menu-pc", |d, _, cx| capture_menu(d, "pc", cx)),
    ("machines-menu-a1", |d, _, cx| capture_menu(d, "cloud:a1", cx)),
    ("machines-pc-timeout", |d, _, cx| capture_link(d, "pc", agents::hosts::Link::Retrying(agents::hosts::Failure::TimedOut), cx)),
    ("machines-pc-auth", |d, _, cx| capture_link(d, "pc", agents::hosts::Link::Failed(agents::hosts::Failure::Auth), cx)),
    ("machines-pc-password", |d, window, cx| d.open_password("pc".into(), window, cx)),
    ("machines-pc-wrong", |d, _, cx| d.sign_in("pc".into(), "wrong".into(), cx)),
    ("machines-pc-signing", |d, _, _| d.fleet.password.signing_in = true),
    ("machines-add", |d, _, _| d.fleet.form.open = true),
    ("machines-add-error", |d, _, _| d.fleet.form.error = Some("Enter the address you\u{2019}d give ssh.".into())),
    ("add-install", |d, window, cx| {
        use agents::hosts::{Progress, Step};
        capture_add_install(
            d,
            &[Progress::Step(Step::Detect), Progress::Step(Step::Download), Progress::Step(Step::Verify), Progress::Step(Step::Unpack)],
            window,
            cx,
        )
    }),
    ("add-installed", |d, window, cx| capture_add_install(d, &[agents::hosts::Progress::Done], window, cx)),
    ("add-agents", |d, _, _| {
        capture_add_agents(d, &["claude"]);
        d.accounts.lists.insert(Some("devbox".into()), Vec::new());
    }),
    ("add-agents-ready", |d, _, _| {
        capture_add_agents(d, &["claude", "pi"]);
        d.accounts.lists.insert(
            Some("devbox".into()),
            vec![daemon::Account {
                id: "builtin".into(),
                provider: "claude".into(),
                email: "mingo@claude.ai".into(),
                plan: "Max".into(),
                signed_in: true,
                ..Default::default()
            }],
        );
        d.fleet.onboard.start_install("codex");
    }),
    ("add-signin", |d, window, cx| {
        capture_add_sign_in(d, "claude", b"Opening browser to sign in\xe2\x80\xa6\r\nIf the browser didn't open, visit: https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&response_type=code&state=Nwd_oVnDKfPnpygUrKjXPJ00\r\nPaste code here if prompted > ", window, cx)
    }),
    ("add-signin-codex", |d, window, cx| {
        capture_add_sign_in(d, "codex", b"Follow these steps to sign in with ChatGPT using device code authorization:\r\n1. Open this link in your browser and sign in to your account\r\n   https://auth.openai.com/codex/device\r\n2. Enter this one-time code (expires in 15 minutes)\r\n   KX4F-92QD\r\n", window, cx)
    }),
    ("machines-add-key", |d, _, _| d.fleet.form.key_file = Some("~/.ssh/id_ed25519".into())),
    ("machines-edit-m1", |d, window, cx| d.open_edit_host("m1", window, cx)),
    ("machines-remove-m1", |d, _, cx| d.ask(Confirm::RemoveHost { id: "m1".into(), name: "M1".into(), uninstall: false }, cx)),
    ("machines-update-m1", |d, _, cx| d.ask(Confirm::UpdateHost { id: "m1".into(), name: "M1".into(), windows: false }, cx)),
    ("machines-updating-m1", |d, window, cx| capture_progress(d, "m1", true, &[agents::hosts::Progress::Step(agents::hosts::Step::Detect)], window, cx)),
    ("machines-updated-m1", |d, window, cx| capture_progress(d, "m1", true, &[agents::hosts::Progress::Done], window, cx)),
    ("machines-update-failed-m1", |d, window, cx| {
        capture_progress(d, "m1", true, &[agents::hosts::Progress::Error("pocketd didn\u{2019}t answer after starting".into())], window, cx)
    }),
    ("machines-add-host", |d, window, cx| {
        d.fleet.form.address.update(cx, |f, cx| f.set_value("10.0.4.12", window, cx));
        d.add_host(cx);
    }),
    // The capture settles longer than the flash lasts, so this dates it ahead to keep it lit for the shot.
    ("machines-flash-new", |d, _, _| {
        if let Some((_, at)) = &mut d.fleet.added {
            *at = std::time::Instant::now() + Duration::from_secs(10);
        }
    }),
    ("machines-installed-new", |d, window, cx| capture_progress(d, "10-0-4-12", false, &[agents::hosts::Progress::Done], window, cx)),
    ("machines-installed-pc", |d, window, cx| capture_progress(d, "pc", false, &[agents::hosts::Progress::Done], window, cx)),
    ("cloud-machine-menu", |d, _, cx| {
        d.settings.update(cx, |s, cx| {
            s.projects.host_menu = Some("cloud:office".into());
            s.set_menu(Some("host-actions"), cx);
        })
    }),
    ("vm-install", |d, _, cx| {
        if let Some(id) = d.fleet.hosts.list.first().map(|h| h.id.clone()) {
            d.install_host(&id, false, cx);
        }
    }),
    ("vm-update", |d, _, cx| {
        if let Some(h) = d.fleet.hosts.list.first() {
            d.ask(Confirm::UpdateHost { id: h.id.clone(), name: h.name.clone(), windows: h.windows }, cx);
        }
    }),
    ("vm-remove", |d, _, cx| {
        if let Some(h) = d.fleet.hosts.list.first() {
            d.ask(Confirm::RemoveHost { id: h.id.clone(), name: h.name.clone(), uninstall: false }, cx);
        }
    }),
    ("vm-uninstall", |d, _, cx| {
        if let Some(id) = d.fleet.hosts.list.first().map(|h| h.id.clone()) {
            d.remove_host(&id, true, cx);
        }
    }),
    ("vm-add", |d, window, cx| {
        d.open(Overlay::AddRepo, window, cx);
        d.repo_form.update(cx, |f, _| f.set_source(crate::modals::add_project::Source::Host));
        if let Some(id) = d.fleet.hosts.list.first().map(|h| h.id.clone()) {
            d.repo_form.update(cx, |f, cx| f.browse_host(id, window, cx));
        }
    }),
    ("vm-browse", |d, window, cx| d.repo_form.update(cx, |f, cx| f.browse_to("/home/mingo/vm-app".into(), window, cx))),
    // The host finder over Add project, on the fixture's devbox (FIXTURE_HOST_FILES=1).
    ("finder", |d, window, cx| {
        d.open_host_folder(window, cx);
        d.open_host_finder("devbox".into(), Some("/home/dev/code".into()), crate::modals::host_finder::Opener::AddProject, window, cx);
    }),
    ("finder-app", |d, _, cx| d.host_finder.update(cx, |f, cx| f.select("/home/dev/code".into(), "app".into(), cx))),
    ("finder-readme", |d, _, cx| d.host_finder.update(cx, |f, cx| f.select("/home/dev/code/app".into(), "README.md".into(), cx))),
    ("finder-down", |d, _, cx| d.host_finder.update(cx, |f, cx| f.step("down", cx))),
    ("finder-left", |d, _, cx| d.host_finder.update(cx, |f, cx| f.step("left", cx))),
    ("finder-hidden", |d, _, cx| d.host_finder.update(cx, |f, cx| f.toggle_hidden(cx))),
    ("machines-all", |d, _, cx| d.set_machine_filter(MachineFilter::All, cx)),
    ("machines-devbox", |d, _, cx| d.set_machine_filter(MachineFilter::Only(Space::Host("devbox".into())), cx)),
    ("machines-mac", |d, _, cx| d.set_machine_filter(MachineFilter::Only(Space::Local), cx)),
    ("machines-menu", |d, _, cx| d.sidebar.read(cx).machine_menu.clone().update(cx, |m, cx| m.open(cx))),
    ("machines-offline", |d, _, cx| d.set_machine_filter(MachineFilter::Only(Space::Host("10-0-4-12".into())), cx)),
    ("machines-empty", |d, _, cx| {
        d.store.projects.retain(|p| space_of(p) != Space::Host("devbox".into()));
        d.set_machine_filter(MachineFilter::Only(Space::Host("devbox".into())), cx);
    }),
    // The new-session page's machine pill, with devbox's app-ios the twin of this Mac's (FIXTURE_HOST_FILES=1).
    ("cloud-new", |d, window, cx| capture_one_form(d, "app-android", "cloud-runner", window, cx)),
    ("cloud-missing", |d, window, cx| capture_one_form(d, "marketing", "cloud-runner", window, cx)),
    ("one-new", |d, window, cx| capture_one_form(d, "app-android", "", window, cx)),
    ("one-missing", |d, window, cx| capture_one_form(d, "marketing", "devbox", window, cx)),
    ("one-set-up", |d, window, cx| d.setup_project(false, window, cx)),
    ("one-offline", |d, window, cx| capture_one_form(d, "app-android", "10-0-4-12", window, cx)),
    ("one-retry", |d, _, _| d.retry_host("10-0-4-12")),
    ("one-move-menu", |d, window, cx| {
        session(d, window, cx);
        d.chats.composer.update(cx, |c, cx| c.open_menu(Menu::Host, cx));
    }),
    ("one-agent-note", |d, _, _| {
        d.accounts.lists.insert(Some("devbox".into()), Vec::new());
    }),
    ("form-machine", |d, _, cx| d.new_form.update(cx, |f, cx| f.toggle_picker(Picker::Machine, cx))),
    ("form-app-ios", |d, window, cx| {
        if let Some(p) = d.projects(cx).into_iter().find(|p| p.ends_with("/code/app-ios") && !p.starts_with("//")) {
            d.new_place(p, window, cx);
        }
    }),
    ("form-space-devbox", |d, window, cx| d.pick_machine("devbox".into(), window, cx)),
    ("form-mac", |d, window, cx| d.pick_machine(String::new(), window, cx)),
    // 10.0.4.12 is retrying, so the page holds its project and says why nothing starts.
    ("form-offline", |d, window, cx| {
        d.set_machine_filter(MachineFilter::Only(Space::Host("10-0-4-12".into())), cx);
        d.new_session(None, true, window, cx);
    }),
    ("form-host-folder", |d, window, cx| {
        d.open_host_finder("devbox".into(), Some("/home/dev/code".into()), crate::modals::host_finder::Opener::NewSession, window, cx)
    }),
    ("finder-choose", |d, _, cx| d.host_finder.update(cx, |f, cx| f.choose(cx))),
    ("vm-open", |d, window, cx| d.repo_form.update(cx, |f, cx| f.open_browsed(window, cx))),
    ("vm-save", |d, _, cx| d.repo_form.update(cx, |f, cx| f.save(cx))),
    ("vm-shell", |d, _, cx| d.new_shell(workspace::Place::Pane(None), cx)),
    ("vm-uname", |d, _, cx| {
        if let Some(id) = d.terminals.read(cx).sessions.items.iter().rev().map(|s| s.info.id.clone()).find(|id| hosts::session::untag(id).0.is_some()) {
            d.daemon.input(&id, b"uname -a\r");
        }
    }),
    ("vm-new", |d, window, cx| {
        let Some(project) = d.store.projects.iter().find(|p| hosts::split(p).0.is_some()).cloned() else { return };
        d.select_tree(project, None, cx);
        d.new_session(Some("hello from the mac".into()), true, window, cx);
    }),
    ("vm-start", |d, window, cx| d.start_session(window, cx)),
    ("vm-agent", |d, window, cx| {
        if let Some(id) = d.agents.list.iter().map(|a| a.id.clone()).find(|id| hosts::session::untag(id).0.is_some()) {
            d.focus_agent(&id, window, cx);
        }
    }),
    ("vm-image", |d, _, cx| {
        if let Some(project) = d.store.projects.iter().find(|p| hosts::split(p).0.is_some()) {
            d.open_file(format!("{project}/logo.png"), false, cx);
        }
    }),
    ("hosts-add", |d, _, _| {
        (d.fleet.form.open, d.fleet.form.suggestions) = (true, vec!["devbox".into(), "gpu-box".into(), "nas".into()]);
        d.fleet.form.error = Some("Enter the address you'd give ssh.".into());
    }),
    ("hosts-retry", |d, _, _| d.retry_host("10-0-4-12")),
    ("hosts-password", |d, window, cx| d.open_password("10-0-4-12".into(), window, cx)),
    ("hosts-wrong-password", |d, _, cx| d.sign_in("10-0-4-12".into(), "wrong".into(), cx)),
    ("hosts-install", |d, _, cx| d.install_host("10-0-4-12", false, cx)),
    // The Machines page with each host's space colour and Open; and an install that has finished.
    ("hosts-spaces", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Hosts, cx))),
    ("hosts-installed", |d, window, cx| {
        d.settings.update(cx, |s, cx| s.set_section(Section::Hosts, cx));
        for progress in [
            agents::hosts::Progress::Step(agents::hosts::Step::Detect),
            agents::hosts::Progress::Step(agents::hosts::Step::Start),
            agents::hosts::Progress::Done,
        ] {
            d.on_hosts(agents::Event::HostProgress { host: "devbox".into(), update: false, progress }, window, cx);
        }
    }),
    ("host-link-add", |d, window, cx| d.link_host("vps".into(), window, cx)),
    ("hosts-remove", |d, _, cx| {
        let name = "devbox".to_string();
        d.ask(Confirm::RemoveHost { id: name.clone(), name, uninstall: false }, cx);
    }),
    ("settings-sidebar", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Sidebar, cx))),
    ("settings-terminal", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Terminal, cx))),
    ("settings-files", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Files, cx))),
    ("settings-browser", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Browser, cx))),
    ("settings-git", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Git, cx))),
    ("gh-accounts-sample", |d, _, _| {
        let accounts = ["octo-work", "octo-home", "octo-oss"].map(String::from).to_vec();
        d.gh_accounts.checked(&git::github::GhStatus::Ready { version: "2.95.0".into(), login: accounts[0].clone(), accounts });
    }),
    ("settings-diff", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Diff, cx))),
    ("settings-accounts", |d, _, cx| d.settings.update(cx, |s, cx| s.set_section(Section::Accounts, cx))),
    ("accounts-sample", |d, _, _| _ = d.accounts.lists.insert(None, accounts_sample())),
    ("accounts-design", |d, _, _| {
        let (mac, devbox) = accounts_design();
        d.accounts.lists.insert(None, mac);
        d.accounts.lists.insert(Some("devbox".into()), devbox);
        d.accounts.auto_switch.extend([(None, true), (Some("devbox".into()), true)]);
        d.accounts.checked_at = crate::util::now_ms();
    }),
    ("accounts-all", |d, _, cx| {
        d.settings.update(cx, |s, cx| {
            s.accounts_view.scope = crate::settings::accounts::Scope::All;
            cx.notify();
        })
    }),
    ("accounts-add-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some(crate::settings::accounts::ADD_MENU), cx))),
    ("accounts-machine-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some(crate::settings::accounts::MACHINE_MENU), cx))),
    ("accounts-search", |d, window, cx| d.settings.update(cx, |s, cx| s.accounts_view.filter.update(cx, |f, cx| f.set_value("ops", window, cx)))),
    ("account-signin", |d, window, cx| {
        let id = "fx-signin".to_string();
        let mut term = term::Term::new(100, 30);
        term.write(b"Opening browser to sign in\xe2\x80\xa6\r\nIf the browser didn't open, visit: https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&response_type=code&scope=user%3Ainference&state=Nwd_oVnDKfPnpygUrKjXPJ00\r\nPaste code here if prompted > ");
        d.terminals.update(cx, |t, _| {
            t.sessions.items.push(crate::terminals::sessions::Session {
                info: daemon::Info { id: id.clone(), ..Default::default() },
                term: Some(crate::terminals::sessions::Grid::new(term)),
                // The fake pocketd doesn't list this terminal, and a session list drops what it doesn't name unless it exited.
                exit: Some(0),
            })
        });
        let mut signin = d.new_sign_in(crate::accounts::Key { host: None, provider: "claude".into(), id: String::new() }, window, cx);
        (signin.terminal, signin.output_open) = (Some(id), true);
        d.accounts.signins.push(signin);
    }),
    ("account-menu", |d, _, _| {
        d.accounts.menu = Some(crate::accounts::Key { host: None, provider: "claude".into(), id: "work".into() });
    }),
    ("account-code", |d, window, cx| {
        if let Some(s) = d.accounts.signins.first() {
            s.code.update(cx, |c, cx| c.set_value("a8Kq2-Lm9x", window, cx));
        }
    }),
    ("account-flash", |d, _, _| {
        let key = crate::accounts::Key { host: None, provider: "claude".into(), id: "work".into() };
        d.accounts.flash.ring(key, std::time::Instant::now());
    }),
    ("agents-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some("claude-menu"), cx))),
    ("agents-unfold", |d, _, cx| d.settings.update(cx, |s, cx| s.unfold_providers(cx))),
    ("settings-codex-page", |d, window, cx| d.settings.update(cx, |s, cx| s.open_provider(1, window, cx))),
    ("accounts-auto", |d, _, _| _ = d.accounts.auto_switch.insert(None, true)),
    ("account-usage", |d, _, cx| {
        d.chats.composer.update(cx, |c, cx| c.open_menu(Menu::Usage { back: false }, cx));
        cx.notify();
    }),
    ("account-switch", |d, _, cx| {
        d.chats.composer.update(cx, |c, cx| c.open_menu(Menu::Switch, cx));
        cx.notify();
    }),
    ("account-switching", |d, _, cx| {
        if let Some(a) = d.session().map(str::to_string).and_then(|id| d.agents.list.iter_mut().find(|a| a.id == id)) {
            a.switching = "work".into();
        }
        cx.notify();
    }),
    ("project-accounts", |d, _, cx| {
        for p in d.projects(cx) {
            d.store.repos.entry(p).or_default().accounts.insert("claude".into(), "work".into());
        }
    }),
    ("model-menu", |d, _, cx| {
        let overlay = d.overlay.clone();
        d.settings.update(cx, |s, cx| {
            s.set_menu(
                Some(match (overlay, s.section()) {
                    (_, Section::Git) => "ai-model",
                    (_, Section::Provider(i)) => crate::settings::provider::model_menu(i),
                    _ => crate::settings::provider::model_menu(0),
                }),
                cx,
            )
        })
    }),
    ("model-favorites", |d, _, cx| view_models(d, crate::composer::model_menu::FAVORITES, cx)),
    ("models-sample", |d, _, _| models_sample(d)),
    // One starred model, and four picked lately: the starred one among them, and one of Codex's.
    ("models-picked", |d, _, _| {
        let picks = |models: &[(&str, &str)]| models.iter().map(|(provider, model)| (provider.to_string(), model.to_string())).collect();
        d.store.agents.favorites = picks(&[("claude", "opus")]);
        d.store.agents.recent = picks(&[("opencode", "zai/glm-5.2"), ("claude", "opus"), ("codex", "gpt-5.5"), ("claude", "sonnet")]);
    }),
    ("project-hides", |d, _, cx| {
        for p in d.projects(cx) {
            d.store.repos.entry(p).or_default().hidden.insert("codex".into());
        }
    }),
    ("models-settings", |d, _, cx| {
        for p in d.agents.providers.iter_mut() {
            p.available |= p.id == "cursor";
        }
        let reply = r#"{"jsonrpc":"2.0","id":2,"result":{"models":[{"value":"composer-2.5","name":"Composer 2.5","configOptions":[]},{"value":"gpt-5.4","name":"GPT-5.4","configOptions":[{"id":"reasoning","name":"Reasoning","category":"thought_level","type":"select","currentValue":"medium","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]},{"id":"fast","name":"Fast","category":"model_config","type":"select","currentValue":"false","options":[{"value":"false","name":"Off"},{"value":"true","name":"On"}]}]}]}}"#;
        d.models.set("cursor", providers::known("cursor").models.read(reply).ok());
        let pick = store::LaunchPick {
            provider: "cursor".into(),
            model: "gpt-5.4".into(),
            access: "ask".into(),
            options: [("fast".to_string(), "true".to_string())].into(),
            ..Default::default()
        };
        let repo = d.project.clone();
        let composer = d.new_form.read(cx).composer.clone();
        composer.update(cx, |c, _| c.draft.choose(repo, pick));
        cx.notify();
    }),
    // Hermes still listing its models, and this Mac's agents: the others say how to install them.
    ("models-loading", |d, _, _| d.models.set("hermes", None)),
    ("models-failed", |d, _, _| {
        d.models.forget("hermes");
        if let Some(asked) = d.models.ask("hermes") {
            d.models.answer("hermes", asked, Err("Authentication required".into()));
        }
    }),
    // The sidebar's agent cards: none installed, installs running and failed, then updates behind and running.
    ("agents-none", |d, _, cx| {
        d.agents.providers = providers::IDS.map(|id| providers::ProviderInfo { id: id.into(), ..Default::default() }).to_vec();
        d.agents.list.clear();
        d.sync_agent_cli(true, cx);
    }),
    ("agents-installing", |d, _, cx| {
        d.sidebar.read(cx).agent_cli.clone().update(cx, |a, _| {
            crate::agent_cli::set(&mut a.installs, "claude", crate::agent_cli::Job::Running);
            crate::agent_cli::set(
                &mut a.installs,
                "codex",
                crate::agent_cli::Job::Failed("$ curl -fsSL https://chatgpt.com/codex/install.sh | sh\ncurl: (6) Could not resolve host: chatgpt.com".into()),
            );
        });
    }),
    ("agents-set", |d, _, cx| {
        d.sidebar.read(cx).agent_cli.clone().update(cx, |a, _| crate::agent_cli::set(&mut a.installs, "claude", crate::agent_cli::Job::Finding(String::new())));
        for p in d.agents.providers.iter_mut() {
            p.available = p.id == "claude";
        }
        d.sync_agent_cli(true, cx);
    }),
    ("agents-behind", |d, _, cx| {
        let behind = |id, have, latest, command: &str| crate::agent_cli::Behind { id, have, latest, command: command.into() };
        d.sidebar.read(cx).agent_cli.clone().update(cx, |a, _| {
            a.behind = vec![
                behind("claude", (2, 0, 14), (2, 0, 22), "claude update"),
                behind("codex", (0, 46, 0), (0, 47, 1), "npm install -g @openai/codex@latest"),
                behind("opencode", (1, 2, 0), (1, 3, 4), "opencode upgrade"),
            ];
        });
    }),
    ("agents-updates-open", |d, _, cx| d.sidebar.read(cx).agent_cli.clone().update(cx, |a, _| a.open = true)),
    ("agents-updating", |d, _, cx| {
        d.sidebar.read(cx).agent_cli.clone().update(cx, |a, _| {
            crate::agent_cli::set(&mut a.updates, "claude", crate::agent_cli::Job::Done);
            crate::agent_cli::set(&mut a.updates, "codex", crate::agent_cli::Job::Running);
            crate::agent_cli::set(&mut a.updates, "opencode", crate::agent_cli::Job::Failed("$ opencode upgrade\nerror: permission denied".into()));
        });
    }),
    ("agents-here", |d, _, _| {
        for p in d.agents.providers.iter_mut() {
            p.available = ["claude", "codex", "opencode", "pi", "hermes"].contains(&p.id.as_str());
        }
    }),
    ("service-down", |d, _, cx| d.terminals.update(cx, |t, _| t.link.down(Instant::now()))),
    ("service-starting", |d, _, cx| d.settings.update(cx, |s, _| s.starting = Some(Instant::now()))),
    ("settings-search", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("sound", window, cx))
    }),
    ("settings-search-chat", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("chat", window, cx))
    }),
    ("settings-search-shell", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("shell", window, cx))
    }),
    ("settings-search-volume-off", |d, window, cx| {
        d.store.sounds.all = false;
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("volume", window, cx))
    }),
    ("settings-search-codex-model", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("codex model", window, cx))
    }),
    ("settings-search-palette", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("palette", window, cx))
    }),
    ("settings-search-theme", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("dracula", window, cx))
    }),
    ("settings-search-scrollback", |d, window, cx| {
        let search = d.settings.read(cx).search.clone();
        search.update(cx, |s, cx| s.set_value("scrollback", window, cx))
    }),
    ("settings-search-enter", |d, window, cx| d.settings.update(cx, |s, cx| s.open_first_result(window, cx))),
    ("settings-advanced", |d, _, cx| {
        let id = d.settings.read(cx).section().id();
        d.store.advanced.insert(id.into());
    }),
    ("settings-reset", |d, _, cx| {
        (d.store.sounds.all, d.store.notifications.banners) = (false, false);
        let section = d.settings.read(cx).section();
        d.ask(crate::desktop::chrome::Confirm::ResetSection(section), cx);
    }),
    ("palette", |d, window, cx| d.open(Overlay::Palette, window, cx)),
    ("new-session", |d, window, cx| d.new_session(None, false, window, cx)),
    ("new-scratch", |d, window, cx| d.new_session_without_project(window, cx)),
    ("form-model", |d, window, cx| {
        let (pick, repo) = (d.new_form_pick(cx), d.new_form.read(cx).project().map(str::to_string));
        let composer = d.new_form.read(cx).composer.clone();
        composer.update(cx, |c, cx| c.toggle_model(&pick.provider, repo.as_deref(), window, cx));
    }),
    ("form-access", |d, _, cx| {
        let composer = d.new_form.read(cx).composer.clone();
        composer.update(cx, |c, cx| _ = c.toggle(Menu::Access, cx))
    }),
    ("new-worktree", |d, window, cx| d.new_worktree(&crate::actions::NewWorktree, window, cx)),
    ("prompt", |d, window, cx| {
        d.reset_new_form(Some("The RestoreView snapshot fails on CI about 1 in 5 runs. Find out why and fix it, then run the tests.".into()), false, window, cx)
    }),
    ("add-repo", |d, window, cx| d.edit_project(d.projects(cx).into_iter().next(), window, cx)),
    ("clone", |d, window, cx| {
        d.clone_project(window, cx);
        d.clone_form.read(cx).url.clone().update(cx, |s, cx| s.set_value("https://github.com/zed-industries/zed", window, cx));
        d.clone_form.update(cx, |f, cx| f.url_changed(window, cx));
    }),
    // Clone from URL on the space on screen, then cloning (FIXTURE_HOST_FILES=1; devbox's git holds the clone until it is let go).
    ("clone-host", |d, window, cx| {
        d.clone_project(window, cx);
        d.clone_form.read(cx).url.clone().update(cx, |s, cx| s.set_value("https://github.com/zed-industries/zed", window, cx));
        d.clone_form.update(cx, |f, cx| f.url_changed(window, cx));
    }),
    ("clone-host-progress", |d, window, cx| d.start_clone(window, cx)),
    ("finder-open-host", |d, window, cx| d.open_folder(crate::modals::host_finder::Opener::Sidebar, window, cx)),
    ("project-settings", |d, window, cx| d.project_settings(window, cx)),
    ("project-icons", |d, _, cx| {
        let app_icon = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/AppIcon.png"));
        let icons = [store::ProjectIcon::Emoji("🚀".into()), store::ProjectIcon::Image(app_icon)];
        for (p, icon) in d.projects(cx).into_iter().zip(icons) {
            d.store.repos.entry(p).or_default().icon = Some(icon);
        }
    }),
    ("emoji-menu", |d, _, cx| d.repo_form.update(cx, |f, _| f.show_mark_menu())),
    ("pair-phone", |d, window, cx| d.open(Overlay::PairPhone, window, cx)),
    ("owner", |d, _, _| {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        d.agents.apply(agents::Event::Connected {
            scopes: strings(&["observe", "drive", "approve", "spawn", "owner"]),
            caps: strings(&["pair.v1", "scopes.v1"]),
            version: String::new(),
        });
    }),
    ("phones", |d, _, cx| {
        let hour = 3_600_000;
        let phone = |id: &str, name: &str, platform: &str, ago: i64| daemon::Device {
            id: id.into(),
            name: name.into(),
            platform: platform.into(),
            last_seen_at: crate::util::now_ms() - ago,
            legacy: false,
        };
        let devices = vec![phone("p1", "Minh's iPhone 16 Pro", "iOS 26.1", 0), phone("p2", "iPad Air", "iPadOS 26.0", 72 * hour)];
        d.settings.update(cx, |s, _| s.host.devices = Some(devices));
    }),
    ("no-phones", |d, _, cx| d.settings.update(cx, |s, _| s.host.devices = Some(Vec::new()))),
    ("custom-shell", |d, window, cx| {
        (d.store.terminal.shell, d.store.terminal.shell_path) = (store::prefs::terminal::Shell::Custom, "/opt/homebrew/bin/fish".into());
        if let Some(field) = d.settings.read(cx).fields.get("shell-args").map(|f| f.input.clone()) {
            field.update(cx, |f, cx| f.set_value("--login --private", window, cx));
        }
        d.settings.update(cx, |s, cx| s.edit_terminal_color(9, window, cx));
    }),
    ("custom-search", |d, window, cx| {
        d.store.browser.engine = store::prefs::browser::Engine::Custom;
        if let Some(field) = d.settings.read(cx).fields.get("custom-search").map(|f| f.input.clone()) {
            field.update(cx, |f, cx| f.set_value("search.brave.com/search?q=", window, cx));
        }
    }),
    ("rename-phone", |d, window, cx| d.settings.update(cx, |s, cx| s.start_phone_rename("p1".into(), "Minh's iPhone 16 Pro", window, cx))),
    ("tailnet", |d, _, cx| {
        d.agents.host = Some(agents::Host { tailnet: true, ..Default::default() });
        let status = daemon::Status { listen: vec!["127.0.0.1:4517".into(), "100.88.12.4:4517".into()], ..Default::default() };
        d.settings.update(cx, |s, _| s.host.status = Some(status));
    }),
    ("advanced", |d, _, cx| {
        let id = d.settings.read(cx).section().id().to_string();
        d.store.advanced.insert(id);
    }),
    ("custom-keys", |d, _, _| {
        d.store.keys.insert("desktop::NextNeedsYou".into(), "cmd-shift-u".into());
    }),
    ("key-clash", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("New worktree", false, Some("cmd-k"), window, cx))),
    ("key-recording", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("New worktree", false, None, window, cx))),
    ("key-browser-takes", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("Toggle sidebar", true, Some("cmd-r"), window, cx))),
    ("key-browser-keeps", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("Focus mode", false, Some("cmd-r"), window, cx))),
    ("key-text-fields", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("Toggle sidebar", true, Some("cmd-z"), window, cx))),
    ("key-prompt", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("Toggle rail", false, Some("cmd-i"), window, cx))),
    ("key-terminal", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("Next session", false, Some("ctrl-r"), window, cx))),
    ("key-macos", |d, window, cx| d.settings.update(cx, |s, cx| s.try_shortcut("Toggle sidebar", true, Some("cmd-h"), window, cx))),
    ("key-find", |d, _, cx| d.settings.update(cx, |s, cx| s.find_keys("cmd-c", cx))),
    ("key-unassigned", |d, _, cx| d.settings.update(cx, |s, cx| s.show_unassigned(cx))),
    ("key-mixed", |d, _, _| {
        d.store.keys.insert("desktop::JumpTo(1)".into(), "alt-cmd-1".into());
    }),
    ("custom-keys-added", |d, _, _| {
        d.store.keys.insert("desktop::NextNeedsYou".into(), "cmd-shift-u".into());
        for n in 1..=9 {
            d.store.keys.insert(format!("desktop::JumpTo({n})"), format!("alt-cmd-{n}"));
        }
        d.store.added.push(("desktop::OpenActivity".into(), "cmd-shift-y".into()));
        d.store.added.push(("desktop::OpenPalette".into(), "cmd-shift-p".into()));
    }),
    ("dark", |d, window, cx| d.set_appearance(WindowAppearance::Dark, window, cx)),
    ("glass", |_, _, _| theme::set_glass(60)),
    ("opaque", |_, _, _| theme::set_glass(100)),
    ("syntax-github", |d, _, cx| syntax(d, store::SyntaxTheme::Github, cx)),
    ("syntax-one", |d, _, cx| syntax(d, store::SyntaxTheme::One, cx)),
    ("syntax-solarized", |d, _, cx| syntax(d, store::SyntaxTheme::Solarized, cx)),
    ("custom-diff", |d, _, _| {
        (d.store.appearance.added, d.store.appearance.removed) = (Some(theme::DIFF_SWATCHES[3]), Some(theme::DIFF_SWATCHES[5]));
        theme::set_diff_colors(d.store.appearance.added, d.store.appearance.removed);
    }),
    ("accent-blue", |d, _, cx| {
        d.store.appearance.accent = Some(theme::ACCENT_SWATCHES[0]);
        theme::set_accent(d.store.appearance.accent, cx);
    }),
    ("ui-font-geist", |d, _, cx| {
        d.store.appearance.ui_font = Some("Geist".into());
        theme::set_fonts(Some("Geist"), d.store.appearance.code_font.as_deref(), cx);
    }),
    ("code-font-menlo", |d, _, cx| {
        d.store.appearance.code_font = Some("Menlo".into());
        theme::set_fonts(d.store.appearance.ui_font.as_deref(), Some("Menlo"), cx);
        d.diff.relayout(true, cx);
    }),
    ("code-size-14", |d, _, cx| {
        d.store.appearance.code_size = Some(14);
        d.diff.relayout(true, cx);
    }),
    ("code-font-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some("code-font"), cx))),
    ("settings-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some("close-window"), cx))),
    ("settings-projects-all", |d, _, cx| d.settings.update(cx, |s, cx| s.set_scope(crate::settings::projects::Scope::All, cx))),
    ("settings-projects-offline", |d, _, cx| d.settings.update(cx, |s, cx| s.set_scope(crate::settings::projects::Scope::On(Some("10-0-4-12".into())), cx))),
    ("settings-projects-scope-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some("projects-scope"), cx))),
    ("settings-projects-filter", |d, window, cx| {
        d.settings.update(cx, |s, cx| s.projects.filter.update(cx, |f, cx| f.set_value("ios", window, cx)));
    }),
    ("settings-projects-filter-none", |d, window, cx| {
        d.settings.update(cx, |s, cx| s.projects.filter.update(cx, |f, cx| f.set_value("zzz", window, cx)));
    }),
    ("settings-projects-add-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some("add-project"), cx))),
    ("settings-hosts-menu", |d, _, cx| {
        d.settings.update(cx, |s, cx| {
            s.projects.host_menu = Some("devbox".into());
            s.set_menu(Some("host-actions"), cx);
        });
    }),
    ("settings-changed", |d, _, _| {
        (d.store.general.auto_install, d.store.general.launch_layout) = (false, Some(store::Layout::Focus));
    }),
    ("settings-save-failed", |d, _, cx| {
        let setting = crate::settings::catalog::find("open-at-login").expect("the login row");
        let retry: crate::settings::Setter = std::rc::Rc::new(|s, _| s.general.open_at_login = true);
        let message = "Couldn\u{2019}t save: macOS needs you to allow the login item in System Settings".to_string();
        d.settings.update(cx, |s, cx| s.row_failed(setting, message, retry, cx));
    }),
    ("settings-sounds-done-off", |d, _, _| d.store.sounds.done = false),
    ("settings-banners-off", |d, _, _| d.store.notifications.banners = false),
    ("settings-sound-menu", |d, _, cx| d.settings.update(cx, |s, cx| s.set_menu(Some("notification-sound"), cx))),
    ("settings-custom-sound", |d, _, _| d.store.sounds.add("/tmp/zoes-capture/Doorbell.mp3".into())),
    ("settings-every-two-days", |d, _, _| d.store.automations.every = 2880),
    ("settings-undo-toast", |d, _, cx| {
        let undo = crate::settings::toasts::Undo::new(|_, _, _| {});
        d.settings_toast(crate::settings::toasts::Toast::undo("Moved Midnight Ink to the Trash", undo), cx);
    }),
    ("creating", |d, _, cx| {
        let Some(p) = d.project.clone() else { return };
        let now = Instant::now();
        let spec = serde_json::json!({"project": p, "checkout": {"new": {"name": "fix-flaky-snapshot", "base": "main", "copy": true, "setup": true}}, "prompt": "Fix the flaky snapshot"});
        let mut c = Create::new("capture".into(), format!("{p}.worktrees/fix-flaky-snapshot"), spec, now - Duration::from_secs(9));
        for (step, note, ago) in [
            ("verify", "", 8.6),
            ("fetch", "", 8.3),
            ("fetch", "Couldn't fetch, using local main", 0.),
            ("worktree", "", 6.1),
            ("copy", "", 5.6),
            ("setup", "", 5.5),
        ] {
            c.reach(step, note, now - Duration::from_secs_f32(ago));
        }
        d.worktree = Some(c.path.clone());
        d.creates.update(cx, |cs, _| cs.list.push(c));
    }),
    ("fail", |d, _, cx| {
        d.creates.update(cx, |cs, _| {
            if let Some(c) = cs.list.first_mut() {
                c.fail("Setup exited 1".into(), "npm ERR! missing script: setup".into(), Instant::now());
            }
        });
    }),
    ("deleting", |d, _, _| {
        let Some(tree) = d.project.as_ref().and_then(|p| d.listed_trees(p)).and_then(|w| w.into_iter().find(|w| !w.main)).map(|w| w.path) else { return };
        d.removals.start(&tree);
    }),
    ("delete-worktree", |d, _, cx| {
        let Some((project, w)) = d.project.clone().and_then(|p| d.listed_trees(&p)?.into_iter().find(|w| !w.main).map(|w| (p, w))) else { return };
        let removal = crate::removal::Removal { project, tree: w.path, branch: Some(w.branch), delete_branch: true, teardown: true };
        d.ask(Confirm::DeleteWorktree { removal, takes: crate::removal::Inspection { dirty: 2, lost: 3, ..Default::default() } }, cx);
        cx.notify();
    }),
    // FIXTURE_HOST_GH's worktree on devbox, whose pocketd (FIXTURE_HOST_AGENTS) can't delete worktrees.
    ("delete-host-worktree", |d, _, cx| {
        d.ask_delete_worktree("//devbox/home/dev/code/app-ios".into(), "//devbox/home/dev/code/app-ios-login".into(), cx);
    }),
    ("error", |d, _, cx| d.fail("Couldn't save placeholder.tsx: Permission denied (os error 13)", cx)),
    ("update-ready", |d, _, _| d.updates.update = Update::Ready { version: "0.2.0".into() }),
    ("whats-new", |d, _, _| d.updates.update = Update::WhatsNew { version: "0.2.0".into() }),
    ("star", |d, _, cx| d.star.update(cx, |s, _| s.shown = true)),
    ("star-thanked", |d, _, cx| d.star.update(cx, |s, _| (s.shown, s.thanked) = (true, true))),
    ("welcome", |d, window, cx| {
        let (welcome, sub) = Desktop::greet(window, cx);
        d._subs.push(sub);
        d.first_run.welcome = Some(welcome);
    }),
    ("consent", |d, window, cx| {
        d.store.privacy.asked = false;
        if let Some((consent, sub)) = Desktop::ask_privacy(&d.store, window, cx) {
            d._subs.push(sub);
            d.first_run.consent = Some(consent);
        }
    }),
    ("prs", |d, _, cx| {
        let Some(trees) = d.project.as_ref().and_then(|p| d.listed_trees(p)) else { return };
        let trees: Vec<String> = trees.into_iter().filter(|w| !w.main).map(|w| w.path).collect();
        let now = Instant::now();
        let checks = [
            Checks { passed: 4, ..Checks::default() },
            Checks { passed: 2, failed: 1, ..Checks::default() },
            Checks { passed: 1, pending: 2, ..Checks::default() },
            Checks { passed: 5, ..Checks::default() },
        ];
        for (i, tree) in trees.into_iter().enumerate() {
            let number = 120 + i as u32;
            let state = if i == 3 { PrState::Merged } else { PrState::Open };
            let pr = Pr {
                number,
                title: format!("Capture PR {number}"),
                url: format!("https://github.com/acme/app/pull/{number}"),
                state,
                checks: checks[i % 4],
                ..Pr::default()
            };
            d.prs.start(&tree, now);
            d.prs.apply(tree, now, Ok(Some(pr)), now);
        }
        d.activity_changed(cx);
    }),
    ("pr-loop", |d, _, cx| {
        let Some(tree) = d.cwd(cx) else { return };
        let at = crate::util::now_ms() as u64;
        let ago = |mins: u64| at - mins * 60_000;
        let said = |author: &str, body: &str, mins: u64| Comment { author: author.into(), body: body.into(), at: ago(mins), ..Comment::default() };
        let thread = |id: &str, review: &str, line: u32, resolved: bool, mut comments: Vec<Comment>| {
            comments[0].review = Some(review.into());
            Thread { id: id.into(), path: "hooks/use-restore-preview.ts".into(), line: Some(line), resolved, comments, ..Thread::default() }
        };
        let review = |id: &str, author: &str, verdict: Review, body: &str, mins: u64| Submitted {
            id: id.into(),
            author: author.into(),
            verdict,
            body: body.into(),
            at: ago(mins),
        };
        let commit = |oid: &str, subject: &str, mins: u64| PrCommit { oid: oid.into(), subject: subject.into(), author: "minhngo".into(), at: ago(mins) };
        let run = |name: &str, outcome: Outcome| Check { name: name.into(), outcome, url: "https://github.com/acme/app/actions/runs/1".into() };
        let pr = Pr {
            number: 128,
            title: "Fix stale terminal reveal".into(),
            url: "https://github.com/acme/app/pull/128".into(),
            checks: Checks { passed: 3, failed: 1, pending: 0 },
            runs: vec![run("lint", Outcome::Passed), run("typecheck", Outcome::Passed), run("test", Outcome::Failed), run("build", Outcome::Passed)],
            review: Review::ChangesRequested,
            reviews: vec![("hoang".into(), Review::ChangesRequested)],
            requested: vec!["linh".into()],
            mergeable: Mergeable::Clean,
            base: "main".into(),
            head: "fix/restore-handoff".into(),
            threads: vec![
                thread("t1", "r2", 4, false, vec![said("hoang", "This reads the preview before the session restores, so the first frame is stale.", 40)]),
                thread("t2", "r2", 12, false, vec![said("hoang", "Can we drop the timeout here?", 35), said("Minh Ngo", "Dropped it in the next push.", 10)]),
                thread("t3", "r1", 18, true, vec![said("linh", "Nit: name it restorePreview.", 90)]),
            ],
            body: "## Summary\nThe terminal pane reveals once the session has restored, so the first frame is never stale.\n\n## Testing\n- [x] Restoring a session shows its last frame\n- [ ] Tested on a host with 1200 sessions".into(),
            author: "minhngo".into(),
            opened: ago(180),
            labels: vec![Label { name: "bug".into(), color: 0xd73a4a }, Label { name: "desktop".into(), color: 0x0e8a16 }],
            additions: 42,
            deletions: 17,
            commits: vec![commit("a1b2c3d4e5", "Reveal the terminal once the session restores", 170), commit("b2c3d4e5f6", "Drop the fixed reveal timeout", 12)],
            notes: vec![Note { id: "c1".into(), author: "linh".into(), body: "Does this also cover a session restored from another machine?".into(), at: ago(60), url: "https://github.com/acme/app/pull/128#issuecomment-1".into() }],
            submitted: vec![review("r1", "linh", Review::None, "", 90), review("r2", "hoang", Review::ChangesRequested, "Close, but the first frame is still stale on a cold start.", 40)],
            ..Pr::default()
        };
        let now = Instant::now();
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Ok(Some(pr)), now);
    }),
    ("pr-long", |d, _, cx| {
        let Some((tree, pr)) = d.shown_pr(cx) else { return };
        let mut pr = pr.clone();
        let at = crate::util::now_ms() as u64;
        let replies = [
            ("Minh Ngo", "It guards against tmux never redrawing.", 32),
            ("hoang", "Then can we key it off the settled event instead of a fixed 800ms?", 28),
            ("linh", "+1, the fixed delay is why the reveal feels slow.", 24),
            ("Minh Ngo", "useTerminalSettled() fires on the first full redraw, switching to that.", 20),
            ("hoang", "And keep a fallback for sessions that never settle?", 16),
            ("Minh Ngo", "Yes, a 3s fallback, logged.", 13),
        ];
        if let Some(t) = pr.threads.iter_mut().find(|t| t.id == "t2") {
            let said = replies.iter().map(|(author, body, mins)| Comment {
                author: author.to_string(),
                body: body.to_string(),
                at: at - mins * 60_000,
                ..Comment::default()
            });
            t.comments.splice(1..1, said);
        }
        let now = Instant::now();
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Ok(Some(pr)), now);
    }),
    ("pr-images", |d, _, cx| {
        let Some((tree, pr)) = d.shown_pr(cx) else { return };
        let mut pr = pr.clone();
        let dir = d.store.home().join("pr-images");
        let shots = [("restored-session", 1600, 1000, [64u8, 110, 190]), ("cold-start", 900, 1400, [190, 96, 70])];
        let mut saved = Vec::new();
        for (name, w, h, [r, g, b]) in shots {
            let path = dir.join(format!("{name}.png"));
            let picture = image::RgbImage::from_fn(w, h, |x, y| {
                let line = x % 100 < 3 || y % 100 < 3;
                let shade = |c: u8| if line { 245 } else { (c as u32 * (w + h - x - y) / (w + h)) as u8 + 30 };
                image::Rgb([shade(r), shade(g), shade(b)])
            });
            if std::fs::create_dir_all(&dir).is_err() || picture.save(&path).is_err() {
                return;
            }
            let url = format!("https://github.com/user-attachments/assets/{name}.png");
            saved.push((url, crate::git_ui::pull_request::Saved { path: path.clone(), still: path, size: (w as f32, h as f32), gif: false }));
        }
        let links: Vec<String> = saved.iter().map(|(url, _)| format!("![{}]({url})", url.rsplit('/').next().unwrap_or_default())).collect();
        pr.body = format!("## Screenshots\n{}\n<img alt=\"CI badge\" src=\"https://img.shields.io/badge/ci-green.svg\">\n\n{}", links.join("\n"), pr.body);
        d.pr.update(cx, |p, cx| {
            for (url, s) in saved {
                p.images.insert(url, s);
            }
            p.fetch_images(&pr, dir, cx);
        });
        let now = Instant::now();
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Ok(Some(pr)), now);
    }),
    ("pr-long-body", |d, _, cx| {
        let Some((tree, pr)) = d.shown_pr(cx) else { return };
        let mut pr = pr.clone();
        let steps: String = (1..=14).map(|i| format!("- Step {i}: restore the session, wait for the settled redraw, then reveal the pane.\n")).collect();
        pr.body = format!("{}\n\n## Steps\n{steps}\n## Last line\nThe end of the description.", pr.body);
        let mut long = pr.notes[0].clone();
        (long.id, long.author, long.at) = ("c2".into(), "hoang".into(), long.at + 60_000);
        long.body = (1..=16).map(|i| format!("Paragraph {i} of a long comment about the reveal timing.")).collect::<Vec<_>>().join("\n\n");
        pr.notes.push(long);
        let now = Instant::now();
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Ok(Some(pr)), now);
    }),
    ("pr-bot", |d, _, cx| {
        let Some((tree, pr)) = d.shown_pr(cx) else { return };
        let mut pr = pr.clone();
        let mut bot = pr.notes[0].clone();
        (bot.id, bot.author, bot.at) = ("cr".into(), "coderabbitai".into(), bot.at + 60_000);
        bot.body = BOT_COMMENT.into();
        pr.notes.push(bot);
        let now = Instant::now();
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Ok(Some(pr)), now);
    }),
    ("pr-sent", |d, _, cx| {
        let Some((tree, pr)) = d.shown_pr(cx) else { return };
        let pr = pr.clone();
        let failed: Vec<&Check> = pr.runs.iter().filter(|c| c.outcome == Outcome::Failed).collect();
        d.pr.update(cx, |p, cx| {
            p.track.send(&tree, "capture", &pr, &[], &failed, false);
            cx.notify();
        });
    }),
    ("pr-ready", |d, _, cx| {
        reshape_shown_pr(d, cx, |pr| {
            pr.runs.retain(|c| c.outcome == Outcome::Passed);
            pr.checks = Checks { passed: pr.runs.len() as u16, ..Checks::default() };
            (pr.review, pr.requested, pr.threads) = (Review::Approved, Vec::new(), Vec::new());
            pr.reviews = vec![("hoang".into(), Review::Approved)];
            pr.mergeable = Mergeable::Clean;
        })
    }),
    ("pr-merged", |d, _, cx| reshape_shown_pr(d, cx, |pr| pr.state = PrState::Merged)),
    ("pr-draft", |d, _, cx| reshape_shown_pr(d, cx, |pr| pr.draft = true)),
    ("pr-long-names", |d, _, cx| {
        reshape_shown_pr(d, cx, |pr| {
            pr.author = "maplewood-dev-01".into();
            pr.url = "https://github.com/acme/payments-service/pull/34".into();
        })
    }),
    ("pr-conflict", |d, _, cx| reshape_shown_pr(d, cx, |pr| pr.mergeable = Mergeable::Conflicting)),
    ("pr-none", |d, _, cx| {
        let Some(tree) = d.cwd(cx) else { return };
        let now = Instant::now();
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Ok(None), now);
    }),
    ("pr-unavailable", |d, _, cx| {
        let tree = d.cwd(cx).expect("PR fallback requires a worktree");
        let now = Instant::now();
        d.prs.forget(&tree);
        d.prs.start(&tree, now);
        d.prs.apply(tree, now, Err(git::github::GhProblem::Failed), now);
        d.store.git.ai = false;
    }),
    ("pr-assert-composer", |d, _, cx| {
        let pr = d.pr.read(cx);
        assert_eq!(pr.composing, d.cwd(cx));
        assert!(pr.frame.branch.as_ref().is_some_and(|branch| branch.base.is_some()));
    }),
    ("pr-side", |d, _, cx| d.show_pr_side(cx)),
    ("pr-assert-main", |d, _, cx| assert_eq!(d.pr.read(cx).track.view, PrView::Main)),
    ("selection-chat-only", |_, window, cx| {
        let selected = gpui_kit::base::TextSelection::selected_text(window, cx);
        assert!(!selected.is_empty(), "the drag must select chat text");
        assert!(!selected.contains("first frame") && !selected.contains("Testing"), "chat selection includes PR text: {selected}");
    }),
    ("pr-menu-overlap", |d, _, cx| {
        reshape_shown_pr(d, cx, |pr| pr.body = "A longer description to place the conversation behind the merge menu.\n\n".repeat(12));
        d.pr.update(cx, |p, cx| {
            p.main_scroll.scroll_to_bottom();
            cx.notify();
        });
    }),
    ("pr-scroll-end", |d, _, cx| {
        d.pr.update(cx, |p, cx| {
            p.main_scroll.scroll_to_bottom();
            cx.notify();
        })
    }),
    ("pr-checks", |d, _, cx| {
        d.pr.update(cx, |p, cx| {
            p.track.toggle_checks();
            cx.notify();
        })
    }),
    ("pr-conversation", |d, _, cx| d.pr.update(cx, |p, cx| p.show_view(PrView::Conversation, cx))),
    ("pane-tools", |d, _, cx| d.panels.update(cx, |p, cx| p.open_tools(cx))),
    ("pr-suggestion", |d, _, cx| {
        let head = d.shown_pr(cx).and_then(|(tree, _)| std::process::Command::new("git").args(["-C", &tree, "rev-parse", "HEAD"]).output().ok());
        reshape_shown_pr(d, cx, |pr| {
            if let Some(out) = head {
                pr.head = String::from_utf8_lossy(&out.stdout).trim().to_string();
            }
            // README.md is committed and clean in the fixture's worktree, so the suggestion can land there.
            if let Some(t) = pr.threads.iter_mut().find(|t| t.id == "t1") {
                (t.path, t.line) = ("README.md".into(), Some(1));
                t.comments[0].body = "Say what it is.\n```suggestion\n# app-android: the Android app\n```".into();
            }
        })
    }),
    ("pr-sent-all", |d, _, cx| {
        let Some((tree, pr)) = d.shown_pr(cx) else { return };
        let pr = pr.clone();
        let failed: Vec<&Check> = pr.runs.iter().filter(|c| c.outcome == Outcome::Failed).collect();
        let open: Vec<&Thread> = pr.threads.iter().filter(|t| !t.resolved).collect();
        d.pr.update(cx, |p, cx| {
            p.track.send(&tree, "capture", &pr, &open, &failed, true);
            cx.notify();
        });
    }),
    ("pr-reviewers", |d, _, cx| {
        d.pr.update(cx, |p, cx| {
            p.reviewers_menu = true;
            cx.notify();
        })
    }),
    ("pr-methods", |d, _, cx| {
        d.pr.update(cx, |p, cx| {
            p.merge_menu = true;
            cx.notify();
        })
    }),
    ("pr-status-menu", |d, _, cx| {
        d.pr.update(cx, |p, cx| {
            p.status_menu = true;
            cx.notify();
        })
    }),
    ("pr-comment", |d, window, cx| {
        d.sync_pr_side(cx);
        d.pr.update(cx, |p, cx| p.open_comment(window, cx));
    }),
    ("pr-comment-draft", |d, window, cx| {
        d.pr.update(cx, |p, cx| p.comment.update(cx, |s, cx| s.set_value("**Preview** with `code` and a [link](https://example.com)", window, cx)));
    }),
    ("pr-assert-preview", |d, _, cx| {
        let p = d.pr.read(cx);
        assert!(p.comment_preview);
        assert_eq!(p.comment.read(cx).value().as_str(), "**Preview** with `code` and a [link](https://example.com)");
    }),
    ("pr-assert-write", |d, _, cx| {
        let p = d.pr.read(cx);
        assert!(!p.comment_preview);
        assert_eq!(p.comment.read(cx).value().as_str(), "**Preview** with `code` and a [link](https://example.com)");
    }),
    ("pr-loading", |d, _, cx| {
        let tree = d.cwd(cx).expect("PR loading requires a worktree");
        d.prs.forget(&tree);
        d.prs.start(&tree, Instant::now());
    }),
    // Downloads from GitHub, so only the captures that show the pictures ask for it.
    ("pr-avatars", |d, _, cx| {
        if let Some(tree) = d.cwd(cx) {
            d.fetch_avatars(&tree, cx);
        }
    }),
    ("pr-diff", |d, _, cx| {
        let first = d.shown_pr(cx).and_then(|(_, pr)| pr.threads.first().map(|t| t.id.clone()));
        if let Some(id) = first {
            d.view_thread(&id, cx);
        }
    }),
    ("names", |d, _, _| {
        let tree = d.project.as_ref().and_then(|p| d.listed_trees(p)).into_iter().flatten().find(|w| !w.main).map(|w| w.path);
        if let Some(tree) = tree {
            d.agents.names.insert(tree, "Fix the login form".into());
        }
    }),
    ("project-menu", |d, _, _| d.row_menu = d.project.clone().map(RowMenu::Project)),
    ("import", |d, _, cx| {
        if let Some(p) = d.project.clone() {
            d.import_worktrees(&p, cx);
        }
    }),
    ("locals", |d, _, cx| {
        let Some(project) = d.project.clone() else { return };
        for (id, name) in [("local-review", "Review"), ("local-3", "Local 3")] {
            d.agents.add_local(agents::locals::Local { id: id.into(), project: project.clone(), name: name.into() });
        }
        d.select_tree(project, Some("local-review".into()), cx);
    }),
    ("local-menu", |d, _, _| d.row_menu = d.project.clone().map(|project| RowMenu::Local { project, local: "local-review".into() })),
    ("rename-local", |d, window, cx| d.start_rename("local-review".into(), window, cx)),
    ("delete-local", |d, _, cx| d.ask_delete_local("local-review".into(), cx)),
    ("form-checkout", |d, _, cx| d.new_form.update(cx, |f, cx| f.toggle_picker(Picker::Checkout, cx))),
    ("form-project", |d, _, cx| d.new_form.update(cx, |f, cx| f.toggle_picker(Picker::Project, cx))),
    ("new-place", |d, window, cx| {
        if let Some(p) = d.project.clone() {
            d.new_place(p, window, cx);
        }
    }),
    ("rename", |d, window, cx| {
        if let Some(tree) = d.agents.names.keys().next().cloned() {
            d.start_rename(tree, window, cx);
        }
    }),
    ("daemon-down", |d, _, cx| d.terminals.update(cx, |t, _| t.disconnected(Instant::now() - crate::terminals::link::HINT_AFTER))),
    ("service-off", |d, _, cx| d.terminals.update(cx, |t, _| t.link.service = Some(daemon::service::Service::RequiresApproval))),
    ("service-updating", |d, _, cx| d.terminals.update(cx, |t, _| t.link.connected("0.2.0", "0.1.0", true, Instant::now()))),
    ("service-stale", |d, _, cx| d.terminals.update(cx, |t, _| t.link.connected("0.2.0", "0.1.0", true, Instant::now() - crate::terminals::link::STALE_AFTER))),
    ("service-back", |d, _, cx| {
        d.terminals.update(cx, |t, _| {
            t.link.connected("0.2.0", "0.1.0", true, Instant::now());
            t.link.connected("0.2.0", "0.2.0", true, Instant::now());
        });
    }),
];

/// Steps that drive the window and take no argument; input that needs one is a script command (`script::Action`).
const INPUT_STEPS: &[(&str, Step)] = &[
    // Prints the store as one `[store]` line, which `save_soon` doesn't write in capture mode.
    ("dump-store", |d, _, _| eprintln!("[store] {}", serde_json::to_string(&d.store).unwrap_or_default())),
    // Times 60 whole-window frames, each after a notify as the daemon poll and git refresh send, and prints their spread.
    ("bench", |_, window, cx| {
        let desktop = cx.entity();
        window.defer(cx, move |window, cx| {
            let frames = std::env::var("CAPTURE_BENCH_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(60usize).max(1);
            let mut took: Vec<Duration> = (0..frames)
                .map(|_| {
                    desktop.update(cx, |_, cx| cx.notify());
                    let t = Instant::now();
                    draw(window, cx);
                    t.elapsed()
                })
                .collect();
            took.sort();
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            eprintln!("[bench] frames={frames} p50={:.2}ms p90={:.2}ms max={:.2}ms", ms(took[frames / 2]), ms(took[frames * 9 / 10]), ms(took[frames - 1]));
        });
    }),
    ("clipboard", |_, _, cx| eprintln!("[clipboard] {:?}", cx.read_from_clipboard().and_then(|c| c.text()))),
    // Lets go of a `hand-hold` where the pointer is.
    ("hand-release", |_, window, cx| {
        window.defer(cx, |window, cx| {
            let position = window.mouse_position();
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers: Modifiers::default(), click_count: 1 }),
                cx,
            );
        });
    }),
    // What the window coming to the front does, which a capture window never does.
    ("reload-themes", |d, _, cx| d.reload_themes(cx)),
    ("pause", |_, _, _| {}),
    ("touch-tree", |d, _, cx| {
        if let Some(cwd) = d.cwd(cx) {
            std::fs::write(Path::new(&cwd).join("touched-outside.txt"), "from outside\n").ok();
        }
    }),
    // The fixture's clock override: the shown chat's sends age past their two minutes.
    ("chat-age-sends", |d, _, cx| {
        let Some((id, working)) =
            d.session().and_then(|a| d.agents.get(a)).map(|a| (a.id.clone(), crate::status::Status::of(a) == Some(crate::status::Status::Working)))
        else {
            return;
        };
        if let Some(v) = d.chats.views.get(&id) {
            v.update(cx, |v, cx| {
                let transcript = v.transcript();
                v.session_mut().outgoing.settle(&transcript, working, crate::util::now_ms() + 121_000);
                cx.notify();
            });
        }
    }),
];

/// Does `command`, other than the runner's own `wait`, `shot` and `quit`.
fn perform(command: &Action, d: &mut Desktop, window: &mut Window, cx: &mut Context<Desktop>) -> Result<(), String> {
    let modifiers = Modifiers::default();
    match command {
        Action::Step(name) => step(name).ok_or_else(|| format!("no step `{name}`"))?(d, window, cx),
        Action::Reset => reset(d, window, cx),
        Action::Key(combo) => {
            let k = Keystroke::parse_with_os(combo, keys::OS).map_err(|e| format!("key {combo}: {e}"))?;
            window.defer(cx, move |window, cx| {
                window.dispatch_keystroke(k.clone(), cx);
                window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: k }), cx);
            });
        }
        Action::Type(text) => {
            let text = text.clone();
            window.defer(cx, move |window, cx| {
                for c in text.chars() {
                    let key = if c == ' ' { "space".to_string() } else { c.to_string() };
                    if let Ok(k) = Keystroke::parse_with_os(&key, keys::OS) {
                        window.dispatch_keystroke(k, cx);
                    }
                }
            });
        }
        Action::Press(press, target) => {
            let (at, press) = (locate(window, target)?, *press);
            let button = if press == Press::Right { MouseButton::Right } else { MouseButton::Left };
            let to = if press == Press::Jiggle { at + point(px(2.), px(1.)) } else { at };
            window.defer(cx, move |window, cx| {
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }), cx);
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position: at, modifiers, click_count: 1, first_mouse: false }), cx);
                match press {
                    Press::Right | Press::Hand => draw(window, cx),
                    Press::Jiggle => {
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: to, pressed_button: Some(button), modifiers }), cx);
                    }
                    Press::Click => {}
                }
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position: to, modifiers, click_count: 1 }), cx);
            });
        }
        // A pointer over the window for hover. AppKit drops mouse moves posted to an inactive window, since GPUI's window
        // takes them only through its tracking area, which follows the real cursor.
        Action::Move(target) => {
            let at = locate(window, target)?;
            window.defer(cx, move |window, cx| {
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }), cx);
            });
        }
        // A Finder drag held over a point; a drop ends in a plain mouse up, since the platform's Submit would activate the app.
        Action::File { at, file, drop } => {
            let (at, file, drop) = (locate(window, at)?, file.clone(), *drop);
            window.defer(cx, move |window, cx| {
                window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position: at, paths: ExternalPaths(vec![file].into()) }), cx);
                if drop {
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers, click_count: 1 }), cx);
                }
            });
        }
        // Pastes the PNG with cmd-v, then puts back what the clipboard held.
        Action::PasteImage(png) => {
            let bytes = std::fs::read(png).map_err(|e| format!("paste-image {}: {e}", png.display()))?;
            let held = cx.read_from_clipboard();
            cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes)));
            window.defer(cx, move |window, cx| {
                if let Ok(k) = Keystroke::parse("cmd-v") {
                    window.dispatch_keystroke(k, cx);
                }
                if let Some(held) = held {
                    cx.write_to_clipboard(held);
                }
            });
        }
        // What Import does once its file picker, which no step can drive, hands back a file.
        Action::ImportTheme(file) => d.import_theme(file.clone(), cx),
        Action::Background(picture) => {
            d.store.appearance.background = Some(picture.to_string_lossy().into_owned());
            crate::settings::show_background(d.store.appearance.background.as_deref(), cx);
        }
        Action::Pan(pan, target, (dx, dy)) => {
            let (from, by) = (locate(window, target)?, point(px(*dx), px(*dy)));
            match pan {
                Pan::Hand | Pan::Hold => hand_drag(window, cx, (from, by), *pan == Pan::Hand),
                Pan::Drag => window.defer(cx, move |window, cx| {
                    let left = Some(MouseButton::Left);
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: from, pressed_button: None, modifiers }), cx);
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: from, modifiers, click_count: 1, first_mouse: false }),
                        cx,
                    );
                    for step in 1..=4 {
                        let position = from + by * (step as f32 / 4.);
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: left, modifiers }), cx);
                    }
                    window
                        .dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: from + by, modifiers, click_count: 1 }), cx);
                }),
            }
        }
        Action::Scroll { at, by: (dx, dy), bench } => {
            let (at, by) = (locate(window, at)?, point(px(*dx), px(*dy)));
            if *bench {
                window.defer(cx, move |window, cx| bench_scroll(window, cx, at, by));
            } else {
                // A two-finger trackpad scroll: touch down, four moves of a quarter `dx`, `dy` each, then lift.
                window.defer(cx, move |window, cx| {
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }), cx);
                    let phases = [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Moved, TouchPhase::Moved, TouchPhase::Ended];
                    for (i, touch_phase) in phases.into_iter().enumerate() {
                        let delta = if i == 4 { point(px(0.), px(0.)) } else { by * 0.25 };
                        window.dispatch_event(
                            PlatformInput::Scroll(ScrollEvent {
                                position: at,
                                delta: ScrollDelta::Pixels(delta),
                                modifiers,
                                touch_phase,
                                source: ScrollSource::Pointer,
                            }),
                            cx,
                        );
                    }
                });
            }
        }
        Action::Pinch(target, delta) => {
            let (at, delta) = (locate(window, target)?, *delta);
            window.defer(cx, move |window, cx| {
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }), cx);
                window.dispatch_event(PlatformInput::Pinch(PinchEvent { position: at, delta, modifiers, phase: TouchPhase::Moved }), cx);
            });
        }
        Action::Wait(_) | Action::Shot(_) | Action::Quit => {}
    }
    Ok(())
}

/// Scrolls by `by` 300 times, a frame each, and prints the frames' spread.
fn bench_scroll(window: &mut Window, cx: &mut App, at: Point<Pixels>, by: Point<Pixels>) {
    let frames = 300usize;
    let modifiers = Modifiers::default();
    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers }), cx);
    let mut took: Vec<Duration> = (0..frames)
        .map(|_| {
            let t = Instant::now();
            let phases = [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended];
            for (i, touch_phase) in phases.into_iter().enumerate() {
                let delta = if i == 2 { point(px(0.), px(0.)) } else { by };
                window.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: at,
                        delta: ScrollDelta::Pixels(delta),
                        modifiers,
                        touch_phase,
                        source: ScrollSource::Pointer,
                    }),
                    cx,
                );
            }
            draw(window, cx);
            t.elapsed()
        })
        .collect();
    took.sort();
    let over = took.iter().filter(|d| d.as_secs_f64() * 1e3 > 8.3).count();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    eprintln!(
        "[bench-scroll] frames={frames} p50={:.2}ms p90={:.2}ms max={:.2}ms over8.3={over}",
        ms(took[frames / 2]),
        ms(took[frames * 9 / 10]),
        ms(took[frames - 1])
    );
}

fn locate(window: &Window, target: &Target) -> Result<Point<Pixels>, String> {
    match target {
        Target::At(x, y) => Ok(point(px(*x), px(*y))),
        Target::Id(ids) => find(&element_ids(window), ids).map(|b| b.center()).ok_or_else(|| {
            let hint = if cfg!(feature = "capture") { "" } else { " (ids need --features capture)" };
            format!("no element #{} on screen{hint}", ids.join(" #"))
        }),
    }
}

/// The bounds of the topmost element whose own id matches the last of `ids`, inside elements matching the others in
/// order: `[body, input-state]` is an `input-state` anywhere inside a `body`.
fn find(elements: &[(Vec<String>, Bounds<Pixels>)], ids: &[String]) -> Option<Bounds<Pixels>> {
    let (leaf, outer) = ids.split_last()?;
    let holds = |path: &[String]| {
        let Some((own, ancestors)) = path.split_last() else { return false };
        let mut ancestors = ancestors.iter();
        glob(leaf, own) && outer.iter().all(|w| ancestors.any(|a| glob(w, a)))
    };
    elements.iter().rev().find(|(path, _)| holds(path)).map(|(_, b)| *b)
}

/// Whether `text` matches `pattern`, where each `*` stands for any text.
fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for part in middle {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// Every named step: the screens', the input ones and the bots.v2 screens'.
fn steps() -> impl Iterator<Item = &'static (&'static str, Step)> {
    STEPS.iter().chain(INPUT_STEPS).chain(bots::STEPS)
}

fn step_names() -> impl Iterator<Item = &'static str> {
    steps().map(|(n, _)| *n)
}

/// The named step, including the per-agent `settings-<agent>`, `model-<agent>` and `default-<agent>`.
fn step(name: &str) -> Option<Step> {
    steps().find(|(n, _)| *n == name).map(|(_, f)| *f).or_else(|| provider_step(name))
}

/// Lists `entry`'s models in whichever model panel is open, its tab in the rail's view.
fn view_models(d: &mut Desktop, entry: &'static str, cx: &mut Context<Desktop>) {
    let tab = d.offered().iter().position(|p| *p == entry).map_or(0, |at| at + 1);
    let homes = [Held::Composer(d.new_form.read(cx).composer.clone()), Held::Chat, Held::Composer(d.automations.read(cx).form.composer.clone())];
    for held in homes {
        if held.edit(d, cx, |draft| draft.menu == Some(Menu::Model)) {
            held.edit(d, cx, |draft| {
                draft.view(entry);
                crate::composer::model_menu::show_rail_tab(&draft.rail, tab);
            });
        }
    }
    cx.notify();
}

fn provider_page<const P: usize>(d: &mut Desktop, _: &mut Window, cx: &mut Context<Desktop>) {
    d.settings.update(cx, |s, cx| s.set_section(Section::Provider(P), cx));
}

fn model_tab<const P: usize>(d: &mut Desktop, _: &mut Window, cx: &mut Context<Desktop>) {
    view_models(d, providers::IDS[P], cx);
}

fn default_agent<const P: usize>(d: &mut Desktop, _: &mut Window, _: &mut Context<Desktop>) {
    d.store.agents.default = providers::IDS[P].into();
}

macro_rules! per_provider {
    ($step:ident) => {
        [
            $step::<0>,
            $step::<1>,
            $step::<2>,
            $step::<3>,
            $step::<4>,
            $step::<5>,
            $step::<6>,
            $step::<7>,
            $step::<8>,
            $step::<9>,
            $step::<10>,
            $step::<11>,
            $step::<12>,
            $step::<13>,
        ]
    };
}
const PROVIDER_PAGES: [Step; providers::COUNT] = per_provider!(provider_page);
const MODEL_TABS: [Step; providers::COUNT] = per_provider!(model_tab);
const DEFAULT_AGENTS: [Step; providers::COUNT] = per_provider!(default_agent);

/// A step every agent has, named for it: `settings-pi` opens its page, `model-pi` lists its models in the open model
/// panel, `default-pi` makes it what a new session starts on.
fn provider_step(name: &str) -> Option<Step> {
    let (kind, id) = name.split_once('-')?;
    let i = providers::index(id)?;
    match kind {
        "settings" => Some(PROVIDER_PAGES[i]),
        "model" => Some(MODEL_TABS[i]),
        "default" => Some(DEFAULT_AGENTS[i]),
        _ => None,
    }
}

/// What OpenCode, Pi and Hermes list on a Mac with a few makers signed in. Each list is what its CLI prints, read by the
/// parser the app runs: one written out by hand would hide what the parser makes of it.
fn models_sample(d: &mut Desktop) {
    const OPENCODE: [&str; 22] = [
        "opencode/big-pickle",
        "opencode/glm-5",
        "opencode/kimi-k2.5",
        "opencode/minimax-m2.5",
        "opencode/qwen-3.5",
        "anthropic/claude-haiku-4-5",
        "anthropic/claude-opus-4-7",
        "anthropic/claude-sonnet-4-6",
        "openai/gpt-5.2-codex",
        "openai/gpt-5.4",
        "openai/gpt-5.4-mini",
        "github-copilot/claude-sonnet-4-5",
        "github-copilot/gemini-3-pro",
        "github-copilot/gpt-5.4",
        "openrouter/deepseek-v4-flash",
        "openrouter/grok-4.5",
        "openrouter/llama-4-maverick",
        "openrouter/mistral-large-3",
        "zai/glm-4.7",
        "zai/glm-4.7-flash",
        "zai/glm-5.2",
        "zai/glm-5.2-fast",
    ];
    const PI: [&str; 15] = [
        "anthropic/claude-haiku-4-5",
        "anthropic/claude-opus-4-7",
        "anthropic/claude-sonnet-4-6",
        "amazon-bedrock/claude-opus-4-7",
        "openai-codex/gpt-5.2-codex",
        "openai-codex/gpt-5.4",
        "openai-codex/gpt-5.4-mini",
        "google/gemini-3-flash",
        "google/gemini-3-pro",
        "xai/grok-4.5",
        "xai/grok-4.6",
        "zai/glm-5.2",
        "groq/kimi-k2.5",
        "openrouter/deepseek-v4-flash",
        "openrouter/qwen-3.5",
    ];
    // Hermes 0.22's own answer on a Mac signed in to ChatGPT and DeepSeek: each id, and who it names before it.
    const HERMES: [(&str, &str); 18] = [
        ("moa:default", "Mixture of Agents"),
        ("openai-codex:gpt-6.1-sol", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6.1-sol-900k", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6-astra", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6-astra-900k", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6.1-terra", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6-sol", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6-sol-900k", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6-luna", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-6-luna-900k", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-5.6-sol", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-5.6-sol-900k", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-5.6-terra", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-5.6-terra-900k", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-5.6-luna", "ChatGPT or Codex Subscription"),
        ("openai-codex:gpt-5.6-luna-900k", "ChatGPT or Codex Subscription"),
        ("deepseek:deepseek-flash", "DeepSeek"),
        ("deepseek:deepseek-v4-pro", "DeepSeek"),
    ];
    let opencode: Vec<_> = OPENCODE
        .iter()
        .map(|slug| json!({"value": slug, "name": slug.split_once('/').map_or(slug.to_string(), |(who, id)| format!("{who}/{}", agents::model_name(id)))}))
        .collect();
    let efforts: Vec<_> = ["low", "medium", "high", "default"].iter().map(|e| json!({"value": e, "name": e})).collect();
    let opencode = json!({"jsonrpc": "2.0", "id": 2, "result": {"configOptions": [
        {"id": "model", "category": "model", "type": "select", "currentValue": OPENCODE[0], "options": opencode},
        {"id": "effort", "category": "thought_level", "type": "select", "currentValue": "default", "options": efforts},
    ]}});
    let pi: Vec<_> = PI
        .iter()
        .filter_map(|slug| slug.split_once('/'))
        .map(|(provider, id)| json!({"id": id, "provider": provider, "name": agents::model_name(id), "reasoning": true}))
        .collect();
    let pi = json!({"type": "response", "command": "get_available_models", "success": true, "data": {"models": pi}});
    let hermes: Vec<_> =
        HERMES.iter().map(|(id, who)| json!({"modelId": id, "name": format!("{who} \u{b7} {}", id.split_once(':').map_or(*id, |(_, model)| model))})).collect();
    let hermes = json!({"jsonrpc": "2.0", "id": 2, "result": {"models": {"availableModels": hermes, "currentModelId": "openai-codex:gpt-6-sol"}}});
    for (provider, printed) in [("opencode", opencode.to_string()), ("pi", pi.to_string()), ("hermes", hermes.to_string())] {
        d.models.set(provider, providers::known(provider).models.read(&printed).ok());
    }
}

fn reshape_shown_pr(d: &mut Desktop, cx: &mut Context<Desktop>, f: impl FnOnce(&mut Pr)) {
    let Some((tree, pr)) = d.shown_pr(cx) else { return };
    let mut pr = pr.clone();
    f(&mut pr);
    let now = Instant::now();
    d.prs.start(&tree, now);
    d.prs.apply(tree, now, Ok(Some(pr)), now);
}

fn session(d: &mut Desktop, window: &mut Window, cx: &mut Context<Desktop>) {
    if let Some(card) = d.project.clone().and_then(|p| d.cards(&p, cx).into_iter().min_by_key(|c| c.status != Status::NeedsYou)) {
        d.focus_agent(&card.id, window, cx);
    }
}

fn chat_session(d: &mut Desktop, window: &mut Window, cx: &mut Context<Desktop>) {
    session(d, window, cx);
    if let Some(Tab::Term(t)) = d.pane_tab(d.focused_pane(cx), cx) {
        d.store.chats.insert(t.clone());
        d.focus_chat_or_terminal(t, window, cx);
        // The hidden window only paints at the end of the step. Request the timeline before that settle.
        d.sync_view(window, cx);
    }
}

fn is_call(b: &Block) -> bool {
    matches!(b, Block::Tool(c) if !matches!(c.kind, ToolKind::Agent(_)))
}

/// A call that opens: a failed one to its error, an edit to its diff, a command to itself and its output.
fn opens(b: &Block) -> bool {
    matches!(b, Block::Tool(c) if is_call(b) && (c.status == chat::ToolStatus::Failed || tool_row::colour(c).is_some() || matches!(c.kind, ToolKind::Shell { .. })))
}

/// Opens the shown chat's first phase holding a block `pick` takes, and the fold over it, and returns that block.
fn open_phase(d: &mut Desktop, pick: impl Fn(&Block) -> bool, cx: &mut Context<Desktop>) -> Option<(Entity<Tools>, Block)> {
    let agent = d.session()?.to_string();
    let view = d.chats.views.get(&agent)?.clone();
    let (ix, block, phase, open, tools) = {
        let (v, tools) = (view.read(cx), view.read(cx).tools());
        let s = v.session();
        let (ix, block) = s.rows.iter().enumerate().find_map(|(ix, row)| match row {
            Row::Phase { turn, blocks } => s.transcript.turns[*turn].blocks[blocks.clone()].iter().find(|b| pick(b)).map(|b| (ix, b.clone())),
            _ => None,
        })?;
        (ix, block, s.ids[ix].clone(), s.open(&s.ids[ix], false), tools)
    };
    view.update(cx, |v, cx| {
        v.reveal(ix, cx);
        if !open {
            v.toggle_row(&phase, false, cx);
        }
    });
    Some((tools, block))
}

/// Opens the shown chat's first sub-agent whose call `pick` takes.
fn open_agent(d: &mut Desktop, pick: fn(&chat::ToolCall) -> bool, cx: &mut Context<Desktop>) {
    let agent_call = |b: &Block| matches!(b, Block::Tool(c) if matches!(c.kind, ToolKind::Agent(_)) && pick(c));
    let Some((tools, Block::Tool(c))) = open_phase(d, agent_call, cx) else { return };
    let failed = c.status == chat::ToolStatus::Failed;
    tools.update(cx, |t, cx| {
        if !t.details.open(&c.id, failed) {
            t.toggle(&c.id, failed, None, cx);
        }
    });
}

fn scroll_back(d: &Desktop, rows: usize, cx: &mut Context<Desktop>) {
    if let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) {
        v.update(cx, |v, cx| v.scroll_back(rows, cx));
    }
}

/// The shown chat's last code block row.
fn last_code(d: &Desktop, cx: &App) -> Option<usize> {
    let s = d.chats.views.get(d.session()?)?.read(cx).session();
    s.rows.iter().rposition(|row| {
        let Row::Text { turn, block, range } = row else { return false };
        let text = match s.transcript.turns.get(*turn).and_then(|t| t.blocks.get(*block)) {
            Some(Block::Text(m)) => m.text.get(range.clone()),
            _ => None,
        };
        text.and_then(crate::chat::markdown::fence).is_some()
    })
}

/// The shown chat's agent and its first send held in the queue.
fn first_queued(d: &Desktop, cx: &App) -> Option<(String, u64)> {
    let agent = d.session()?.to_string();
    let send = d.chats.views.get(&agent)?.read(cx).session().outgoing.list().iter().find(|p| p.delivery == chat::Delivery::Queued)?.id;
    Some((agent, send))
}

/// Asks the fixture's pocketd to play `scenario` into the shown agent's timeline: a `.ui-review/fixture/chat/<scenario>.json`, or an ask.
fn fixture(d: &mut Desktop, scenario: &str) {
    if let Some(agent) = d.session().map(str::to_string) {
        d.outbox.prompt(&agent, &format!("/fixture {scenario}"));
    }
}

/// `pocket-desktop --capture <dir> [--serve <socket>] <spec> …` runs each spec (see `script`) in an off-screen,
/// unfocused window, then quits, or with `--serve` runs what `<socket>` is sent until `quit`.
pub struct Capture {
    dir: PathBuf,
    specs: Vec<Vec<Action>>,
    serve: Option<PathBuf>,
}

/// Two Claude Code accounts on this Mac, one at its limit, and a Codex login nobody signed in to.
fn accounts_sample() -> Vec<daemon::Account> {
    use daemon::{Account, Usage, Window};
    let now = crate::util::now_ms();
    let usage = |session: f64, week: f64| {
        Some(Usage {
            session: Some(Window { percent: session, resets_at: now + 2 * 3_600_000 }),
            week: Some(Window { percent: week, resets_at: now + 4 * 86_400_000 }),
            at: now,
            stale: false,
        })
    };
    let claude = |id: &str| Account { id: id.into(), provider: "claude".into(), signed_in: true, ..Default::default() };
    vec![
        Account { email: "me@example.com".into(), plan: "Max".into(), default: true, usage: usage(42., 81.), ..claude("builtin") },
        Account { label: "Work".into(), email: "work@example.com".into(), plan: "Team".into(), running: 2, usage: usage(100., 64.), ..claude("work") },
        Account { id: "builtin".into(), provider: "codex".into(), default: true, ..Default::default() },
    ]
}

/// The Accounts redesign's sample: seven logins on this Mac and three on devbox.
fn accounts_design() -> (Vec<daemon::Account>, Vec<daemon::Account>) {
    use daemon::{Account, Usage, Window};
    let now = crate::util::now_ms();
    let hour = 3_600_000;
    let usage = |session: Option<(f64, i64)>, week: (f64, i64)| {
        let window = |(percent, hours): (f64, i64)| Window { percent, resets_at: now + hours * hour };
        Some(Usage { session: session.map(window), week: Some(window(week)), at: now, stale: false })
    };
    let login = |provider: &str, id: &str, email: &str, plan: &str| Account {
        id: id.into(),
        provider: provider.into(),
        email: email.into(),
        plan: plan.into(),
        signed_in: true,
        ..Default::default()
    };
    let mac = vec![
        Account { running: 6, usage: usage(Some((89., 3)), (51., 60)), ..login("claude", "builtin", "dev.team@example.com", "Team") },
        Account { running: 48, same: "builtin".into(), usage: usage(Some((89., 3)), (51., 60)), ..login("claude", "team", "dev.team@example.com", "Team") },
        Account { default: true, usage: usage(None, (15., 48)), ..login("claude", "max", "dev.max@example.com", "Max") },
        Account { running: 11, usage: usage(None, (100., 70)), ..login("claude", "ops", "ops.pro@example.org", "Max") },
        Account { usage: usage(Some((4., 5)), (13., 50)), ..login("codex", "builtin", "dev.plus@example.org", "Plus") },
        Account { running: 5, default: true, usage: usage(Some((14., 48)), (14., 48)), ..login("codex", "ops", "ops.pro@example.org", "Pro") },
        Account { id: "builtin".into(), provider: "antigravity".into(), signed_in: true, default: true, usage: usage(None, (0., 20)), ..Default::default() },
    ];
    let devbox = vec![
        Account { running: 45, usage: usage(None, (15., 48)), ..login("claude", "builtin", "dev.max@example.com", "Max") },
        Account { running: 7, default: true, usage: usage(Some((89., 3)), (51., 60)), ..login("claude", "team", "dev.team@example.com", "Team") },
        Account { running: 4, default: true, usage: usage(Some((14., 48)), (14., 48)), ..login("codex", "builtin", "ops.pro@example.org", "Pro") },
    ];
    (mac, devbox)
}

fn fail(msg: &str) -> ! {
    eprintln!("pocket-desktop: {msg}");
    std::process::exit(2)
}

impl Capture {
    pub fn from_args() -> Option<Self> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (flag, rest) = args.split_first()?;
        if flag != "--capture" {
            return None;
        }
        let Some((dir, mut specs)) = rest.split_first() else { fail("usage: --capture <dir> [--serve <socket>] <spec> …") };
        let mut serve = None;
        if specs.first().is_some_and(|flag| flag == "--serve") {
            let Some(socket) = specs.get(1) else { fail("--serve takes a socket path") };
            (serve, specs) = (Some(PathBuf::from(socket)), &specs[2..]);
        }
        let known = |name: &str| step(name).is_some();
        let specs = specs
            .iter()
            .map(|spec| {
                let parsed = if spec.ends_with(".txt") && !spec.contains('=') {
                    std::fs::read_to_string(spec).map_err(|e| e.to_string()).and_then(|text| script::parse_script(&text, known))
                } else {
                    script::parse_spec(spec, known)
                };
                parsed.unwrap_or_else(|e| {
                    let names: Vec<&str> = step_names().collect();
                    fail(&format!("{spec}: {e}; known steps: {}, settings-<agent>, model-<agent>", names.join(", ")))
                })
            })
            .collect();
        Some(Self { dir: dir.into(), specs, serve })
    }

    /// Never ordered on screen; parked far away too, so the real cursor can't trigger hover styles.
    /// With `CAPTURE_HOLD` set it is shown instead, still unfocused, so it can be measured and driven from outside.
    pub fn hide(opts: &mut WindowOptions) {
        if holding() {
            opts.focus = false;
            return;
        }
        if let Some(WindowBounds::Windowed(bounds)) = &mut opts.window_bounds {
            bounds.origin = point(px(-10000.), px(-10000.));
        }
        opts.show = false;
        opts.focus = false;
    }

    pub fn run(self, window: WindowHandle<Root>, cx: &mut App) {
        let desktop = window.read(cx).ok().and_then(|r| r.view().clone().downcast::<Desktop>().ok()).expect("desktop root");
        let window = AnyWindowHandle::from(window);
        desktop.update(cx, |d, _| {
            d.capturing = true;
            d.agents.bots_enabled = true;
        });
        window.update(cx, |_, window, _| record_element_ids(window)).ok();
        cx.spawn(async move |cx| {
            settle(cx, window, &desktop, 1500).await;
            // CAPTURE_KEEP=1 resets only before the first spec, so later ones photograph one journey as it goes on.
            let keep = std::env::var_os("CAPTURE_KEEP").is_some();
            for (i, commands) in self.specs.iter().enumerate() {
                let first = (!keep || i == 0).then_some(&Action::Reset);
                for command in first.into_iter().chain(commands) {
                    match exec(cx, window, &desktop, &self.dir, command).await {
                        Ok(Done::Quit) => return cx.update(|cx| cx.quit()),
                        #[expect(clippy::print_stdout, reason = "drive.sh reads each screenshot path from stdout")]
                        Ok(Done::Shot(Shot { png: Ok(png), .. })) => println!("{}", png.display()),
                        // A shot the platform can't save leaves its layout; drive.sh sees the missing picture.
                        Ok(Done::Shot(Shot { name, png: Err(e), .. })) => eprintln!("{name}: {e}"),
                        Ok(Done::Ran) => {}
                        Err(e) => {
                            eprintln!("pocket-desktop: {e}");
                            std::process::exit(1)
                        }
                    }
                }
            }
            if let Some(socket) = &self.serve {
                // Served lines start from the reset every spec starts from, past the first run's welcome.
                if self.specs.is_empty() {
                    exec(cx, window, &desktop, &self.dir, &Action::Reset).await.ok();
                }
                serve(cx, window, &desktop, &self.dir, socket).await;
            } else if !holding() {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }
}

enum Done {
    Ran,
    Shot(Shot),
    Quit,
}

struct Shot {
    name: String,
    png: Result<PathBuf, String>,
    layout: PathBuf,
}

/// Runs one command, then lets the window settle.
async fn exec(cx: &mut AsyncApp, window: AnyWindowHandle, desktop: &Entity<Desktop>, dir: &Path, command: &Action) -> Result<Done, String> {
    match command {
        Action::Quit => Ok(Done::Quit),
        Action::Wait(ms) => {
            settle(cx, window, desktop, *ms).await;
            Ok(Done::Ran)
        }
        Action::Shot(name) => {
            settle(cx, window, desktop, 300).await;
            // CAPTURE_PAUSE_MS holds each screen that long, for someone watching the held window.
            if let Some(ms) = std::env::var("CAPTURE_PAUSE_MS").ok().and_then(|ms| ms.parse().ok()) {
                settle(cx, window, desktop, ms).await;
            }
            let (png, layout) = (dir.join(format!("impl-{name}.png")), dir.join(format!("impl-{name}.layout.json")));
            let png = cx
                .update_window(window, |_, window, cx| {
                    draw(window, cx);
                    std::fs::write(&layout, layout_json(&element_ids(window))).map_err(|e| format!("{}: {e}", layout.display()))?;
                    Ok::<_, String>(save(window, &png).map(|()| png.clone()))
                })
                .map_err(|e| e.to_string())??;
            Ok(Done::Shot(Shot { name: name.clone(), png, layout }))
        }
        command => {
            cx.update_window(window, |_, window, cx| desktop.update(cx, |d, cx| perform(command, d, window, cx))).map_err(|e| e.to_string())??;
            settle(cx, window, desktop, 300).await;
            Ok(Done::Ran)
        }
    }
}

/// Elements as `impl-<name>.layout.json` lists them, in paint order: own id, the path of ids from the outermost, and
/// shown bounds in window points.
fn layout_json(elements: &[(Vec<String>, Bounds<Pixels>)]) -> String {
    let rows: Vec<serde_json::Value> = elements
        .iter()
        .map(|(path, b)| {
            let (x, y, w, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height));
            json!({ "id": path.last(), "path": path, "x": x, "y": y, "w": w, "h": h })
        })
        .collect();
    serde_json::to_string_pretty(&rows).unwrap_or_default()
}

/// Scrolls the shown chat to `rows` rows after its `n`th prompt (before, if negative). By row, not by pixels: the list
/// knows only measured heights, so a pixel scroll lands wherever the rows it skips were never laid out.
fn scroll_from_prompt(d: &mut Desktop, n: usize, rows: isize, cx: &mut Context<Desktop>) {
    let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) else { return };
    v.update(cx, |v, cx| {
        let Some(ix) = v.session().rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Prompt { .. })).nth(n).map(|(ix, _)| ix) else { return };
        v.list().scroll_to(ListOffset { item_ix: ix.saturating_add_signed(rows), offset_in_item: px(0.) });
        cx.notify();
    });
}

/// Swipes the shown chat's `row` sideways by `dx` px.
fn swipe(d: &mut Desktop, row: fn(&Desktop, &App) -> Option<usize>, dx: f32, window: &mut Window, cx: &mut Context<Desktop>) {
    let Some(v) = d.session().and_then(|a| d.chats.views.get(a)) else { return };
    let Some(at) = row(d, cx).and_then(|ix| v.read(cx).list().bounds_for_item(ix)).map(|b| b.center()) else { return };
    window.defer(cx, move |window, cx| {
        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
        let delta = ScrollDelta::Pixels(point(px(dx), px(0.)));
        window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta, ..Default::default() }), cx);
    });
}

/// The last markdown block of the first reply.
fn first_reply_end(d: &Desktop, cx: &App) -> Option<usize> {
    let rows = &d.chats.views.get(d.session()?)?.read(cx).session().rows;
    rows.iter().rposition(|r| matches!(r, Row::Text { turn: 0, .. }))
}

/// `CAPTURE_HOLD=1` keeps the window shown and the app running after the last screen.
fn holding() -> bool {
    std::env::var_os("CAPTURE_HOLD").is_some()
}

fn reset(d: &mut Desktop, window: &mut Window, cx: &mut Context<Desktop>) {
    cx.set_reduce_motion(false);
    d.delegated.clock = None;
    d.first_run = crate::welcome::FirstRun::default();
    d.cancel_chat(window, cx);
    d.store.chats.clear();
    d.store.account_skipped = false;
    d.set_chat_text("", window, cx);
    d.close_overlay(window, cx);
    d.automations.update(cx, |a, _| a.reset());
    (d.bot_screens.selected, d.bot_screens.tab, d.bot_screens.panel, d.bot_screens.menu) = (None, Default::default(), None, None);
    d.screen = Screen::Sessions;
    d.settings.update(cx, |s, cx| {
        s.reset(window, cx);
        s.set_menu(None, cx);
    });
    (d.layout, d.widths) = (Layout::Sidebars, [None; 2]);
    d.inbox(cx).update(cx, |i, cx| i.shut(cx));
    d.panels.update(cx, |p, cx| p.set_menu(None, cx));
    (d.worktree, d.terminal.focused) = (None, None);
    d.preview.update(cx, |p, _| p.state.panes.values_mut().for_each(|f| f.file = None));
    for s in d.diff.panes.values() {
        s.view.update(cx, |p, _| (p.view.file, p.view.at) = (None, At::Working));
    }
    for s in d.commit.panes.values() {
        s.view.update(cx, |v, _| v.state.sha = None);
    }
    d.workspaces.update(cx, |w, _| w.clear());
    d.creates.update(cx, |c, _| c.list.clear());
    d.graph.update(cx, |g, _| *g = Graph::default());
    d.pr.update(cx, |p, cx| {
        (p.track.view, p.track.checks_open) = (PrView::Main, false);
        p.lightbox = None;
        cx.notify();
    });
    d.agents.names.clear();
    d.agents.locals.clear();
    d.sidebar.update(cx, |s, cx| {
        s.rename = None;
        cx.notify();
    });
    d.set_machine_filter(MachineFilter::All, cx);
    d.sidebar.read(cx).machine_menu.clone().update(cx, |m, cx| m.shut(cx));
    d.updates.update = Update::Idle;
    d.terminals.update(cx, |t, _| {
        t.link.up();
        t.link.service = None;
    });
    let a = &mut d.store.appearance;
    (a.mode, a.theme, a.day, a.night) = (store::Mode::System, None, None, None);
    d.themes = Default::default();
    d.set_appearance(WindowAppearance::Light, window, cx);
    syntax(d, store::SyntaxTheme::Graphite, cx);
    (d.store.appearance.added, d.store.appearance.removed) = (None, None);
    theme::set_diff_colors(None, None);
    (d.store.appearance.accent, d.store.appearance.ui_font, d.store.appearance.code_font, d.store.appearance.code_size) = (None, None, None, None);
    theme::set_fonts(None, None, cx);
    theme::set_accent(None, cx);
}

/// Waits for the latest git refresh to land, then lays out a frame: nothing else draws a hidden window.
async fn settle(cx: &mut AsyncApp, window: AnyWindowHandle, desktop: &Entity<Desktop>, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
    for _ in 0..50 {
        if desktop.read_with(cx, |d, cx| d.git_refresh.done == d.git_refresh.run && !d.graph.read(cx).busy() && d.design_idle(cx)) {
            break;
        }
        cx.background_executor().timer(Duration::from_millis(100)).await;
    }
    cx.update_window(window, |_, window, cx| draw(window, cx)).ok();
    if std::env::var_os("CAPTURE_CACHED").is_some() {
        cx.update_window(window, |_, window, cx| draw(window, cx)).ok();
    }
}

/// Each step is its own deferred call, so what the one before emitted is handled first, as between a hand's events.
fn hand_drag(window: &mut Window, cx: &mut App, (from, by): (Point<Pixels>, Point<Pixels>), release: bool) {
    window.defer(cx, move |window, cx| {
        let modifiers = Modifiers::default();
        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: from, pressed_button: None, modifiers }), cx);
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: from, modifiers, click_count: 1, first_mouse: false }),
            cx,
        );
        // Drawn one deferral on, so the events the press emitted are handled first, as they are before a real frame.
        window.defer(cx, move |window, cx| {
            draw(window, cx);
            hand_step(window, cx, (from, by), 1, release);
        });
    });
}

fn hand_step(window: &mut Window, cx: &mut App, (from, by): (Point<Pixels>, Point<Pixels>), step: u8, release: bool) {
    window.defer(cx, move |window, cx| {
        let modifiers = Modifiers::default();
        if step > 4 {
            if release {
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: from + by, modifiers, click_count: 1 }), cx);
            }
            return;
        }
        let position = from + by * (f32::from(step) / 4.);
        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers }), cx);
        window.defer(cx, move |window, cx| {
            draw(window, cx);
            hand_step(window, cx, (from, by), step + 1, release);
        });
    });
}

/// A frame as the app draws one. `refresh` makes every cached view draw again, which hides a view that missed a notify; `CAPTURE_CACHED=1` leaves it out.
fn draw(window: &mut Window, cx: &mut App) {
    if std::env::var_os("CAPTURE_CACHED").is_none() {
        window.refresh();
    }
    window.draw(cx).clear(cx);
}

#[cfg(feature = "capture")]
fn save(window: &Window, path: &Path) -> Result<(), String> {
    let image = window.render_to_image().map_err(|e| e.to_string())?;
    image.save(path).map_err(|e| e.to_string())
}

#[cfg(not(feature = "capture"))]
fn save(_: &Window, _: &Path) -> Result<(), String> {
    Err("rebuild with --features capture".into())
}

#[cfg(feature = "capture")]
fn record_element_ids(window: &mut Window) {
    window.record_element_ids(true);
}

#[cfg(not(feature = "capture"))]
fn record_element_ids(_: &mut Window) {}

#[cfg(feature = "capture")]
fn element_ids(window: &Window) -> Vec<(Vec<String>, Bounds<Pixels>)> {
    window.element_ids()
}

#[cfg(not(feature = "capture"))]
fn element_ids(_: &Window) -> Vec<(Vec<String>, Bounds<Pixels>)> {
    Vec::new()
}

fn syntax(d: &mut Desktop, palette: store::SyntaxTheme, cx: &mut Context<Desktop>) {
    d.store.appearance.syntax = palette;
    theme::set_syntax(palette as usize, cx);
}

/// Every card the inbox draws: several asks, an edit with its diff, an MCP tool, a long question, a multi-select wizard
/// in a delegated session, a chat and a terminal waiting without an ask, a failed turn, and finished sessions.
fn seed_inbox(d: &mut Desktop) {
    use agents::{Detail, DiffLine, FileDiff, Permission};
    let ask = |agent: &str, n: usize, tool: &str, detail: Detail, feedback: bool| Permission {
        machine: None,
        request_id: format!("inbox-{agent}-{n}"),
        agent_id: agent.into(),
        tool_name: tool.into(),
        detail,
        feedback,
        options: Vec::new(),
    };
    let line = |kind: &str, text: &str| DiffLine { number: None, kind: kind.into(), text: text.into() };
    let diff = FileDiff {
        lines: vec![
            line("del", "const reveal = () => show(term);"),
            line("add", "const reveal = () => requestAnimationFrame(() => show(term));"),
            line("add", "onSettled(reveal);"),
        ],
        additions: 2,
        deletions: 1,
        content_only: false,
    };
    let questions = |qs: serde_json::Value| Detail { kind: "other".into(), input: json!({ "questions": qs }), ..Default::default() };
    let heavy = questions(json!([{
        "header": "Restore strategy",
        "question": "Which restore strategy should the terminal use?\n\nThe reveal races the **settled** event on slow devices:\n\n- `requestAnimationFrame` waits one frame\n- a fixed 800ms delay hides the race but feels slow\n- keying off `onSettled` needs a fallback for sessions that never settle",
        "options": [
            { "label": "Key off onSettled", "description": "Reveal when the session reports it settled, with a 2s fallback for sessions that never do. Most correct, touches the restore hook and its tests." },
            { "label": "Wait one frame", "description": "Smallest change; fixes the flash on fast devices but not on the emulator." },
            { "label": "Keep the 800ms delay", "description": "No code change." },
            { "label": "Ask me again after profiling", "description": "" }
        ]
    }]));
    let wizard = questions(json!([
        { "header": "Platforms", "question": "Which platforms get haptics?", "multiSelect": true,
          "options": [{ "label": "iOS", "description": "UIImpactFeedbackGenerator" }, { "label": "Android", "description": "HapticFeedbackConstants" }, { "label": "iPad", "description": "" }] },
        { "header": "Strength", "question": "How strong?", "options": [{ "label": "Light", "description": "" }, { "label": "Medium", "description": "" }] },
        { "header": "Settings", "question": "Add a setting to turn it off?", "options": [{ "label": "Yes", "description": "" }, { "label": "No", "description": "" }] }
    ]));
    let edit = Detail { kind: "edit".into(), path: "src/restore/useReveal.ts".into(), diff: Some(diff), ..Default::default() };
    let mcp = Detail {
        kind: "other".into(),
        name: "mcp__linear__create_issue".into(),
        input: json!({ "title": "Stale terminal flash", "team": "MOB", "priority": 2 }),
        ..Default::default()
    };
    d.agents.pending.extend([
        ask("fix", 2, "Edit", edit, false),
        ask("fix", 3, "mcp__linear__create_issue", mcp, false),
        ask("crash", 1, "AskUserQuestion", heavy, true),
        ask("haptics", 1, "AskUserQuestion", wizard, true),
    ]);
    for a in d.agents.list.iter_mut() {
        match a.id.as_str() {
            "crash" | "haptics" => a.status = "needsYou".into(),
            "migrate" => {
                (a.status, a.chat_only) = ("needsYou".into(), true);
                a.recap.said = "The legacy hooks import from `restore/v1`. Should I delete v1 or keep a shim for the iOS app?".into();
            }
            "hook" => {
                a.status = "needsYou".into();
                a.recap.said = "? Overwrite deliveries.lock? (y/N)".into();
            }
            "split" | "mkt" => a.status = "done".into(),
            _ => {}
        }
        if a.id == "haptics" {
            a.parent = "split".into();
        }
    }
}

fn capture_menu(d: &mut Desktop, owner: &str, cx: &mut Context<Desktop>) {
    d.settings.update(cx, |s, cx| {
        s.projects.host_menu = Some(owner.into());
        s.set_menu(Some("host-actions"), cx);
    });
}

fn capture_link(d: &mut Desktop, id: &str, link: agents::hosts::Link, cx: &mut Context<Desktop>) {
    d.fleet.hosts.links.0.insert(id.into(), link);
    cx.notify();
}

fn capture_add_install(d: &mut Desktop, steps: &[agents::hosts::Progress], window: &mut Window, cx: &mut Context<Desktop>) {
    d.fleet.form.open = true;
    d.fleet.onboard.step = crate::fleet::onboard::Step::Installing("devbox".into());
    capture_progress(d, "devbox", false, steps, window, cx);
}

fn capture_add_agents(d: &mut Desktop, found: &[&str]) {
    d.fleet.form.open = true;
    d.fleet.onboard.step = crate::fleet::onboard::Step::Agents("devbox".into());
    let providers =
        ["claude", "codex", "pi"].map(|id| providers::ProviderInfo { id: id.into(), available: found.contains(&id), ..Default::default() }).to_vec();
    d.agents.host_providers.insert("devbox".into(), providers);
}

fn capture_add_sign_in(d: &mut Desktop, provider: &str, output: &[u8], window: &mut Window, cx: &mut Context<Desktop>) {
    capture_add_agents(d, &["claude", "codex", "pi"]);
    let id = "fx-signin".to_string();
    let mut term = term::Term::new(100, 30);
    term.write(output);
    d.terminals.update(cx, |t, _| {
        t.sessions.items.push(crate::terminals::sessions::Session {
            info: daemon::Info { id: id.clone(), ..Default::default() },
            term: Some(crate::terminals::sessions::Grid::new(term)),
            exit: Some(0),
        })
    });
    let mut signin = d.new_sign_in(crate::accounts::Key { host: Some("devbox".into()), provider: provider.into(), id: String::new() }, window, cx);
    (signin.terminal, signin.output_open) = (Some(id), true);
    d.accounts.signins.push(signin);
}

fn capture_progress(d: &mut Desktop, host: &str, update: bool, steps: &[agents::hosts::Progress], window: &mut Window, cx: &mut Context<Desktop>) {
    for progress in steps {
        d.on_hosts(agents::Event::HostProgress { host: host.into(), update, progress: progress.clone() }, window, cx);
    }
}

fn capture_one_form(d: &mut Desktop, name: &str, machine: &str, window: &mut Window, cx: &mut Context<Desktop>) {
    let Some(project) = d.store.projects.iter().find(|p| !p.starts_with("//") && p.ends_with(&format!("/{name}"))).cloned() else { return };
    d.new_place(project, window, cx);
    d.pick_machine(machine.into(), window, cx);
    d.new_form.read(cx).prompt.clone().update(cx, |p, cx| p.set_value("Search sessions on every machine", window, cx));
}

#[cfg(test)]
mod tests {
    use super::{find, layout_json, step_names, steps};
    use gpui_kit::{Bounds, Pixels, point, px, size};
    use std::collections::HashSet;

    #[test]
    fn every_capture_step_has_a_name_of_its_own() {
        let mut seen = HashSet::new();
        let taken: Vec<&str> = step_names().filter(|n| !seen.insert(*n)).collect();
        assert!(taken.is_empty(), "step names used twice: {taken:?}");
    }

    #[test]
    fn the_bots_table_is_searched_with_the_others() {
        assert!(steps().any(|(n, _)| *n == "session"));
        assert!(steps().any(|(n, _)| *n == "dump-store"));
        assert!(steps().count() >= 418);
    }

    #[test]
    fn no_step_hides_a_script_command() {
        let commands = [
            "key",
            "type",
            "click",
            "right-click",
            "hand-click",
            "jiggle-click",
            "move",
            "drag",
            "drop",
            "paste-image",
            "import-theme",
            "background",
            "pan",
            "hand-pan",
            "hand-hold",
            "scroll",
            "bench-scroll",
            "pinch",
            "shot",
            "reset",
            "quit",
            "fixture",
            "env",
        ];
        let hidden: Vec<&str> = commands.into_iter().filter(|c| steps().any(|(n, _)| n == c)).collect();
        assert!(hidden.is_empty(), "steps named like commands: {hidden:?}");
    }

    fn at(x: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(0.)), size: size(px(10.), px(10.)) }
    }

    fn ids(path: &str) -> Vec<String> {
        path.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn an_id_finds_the_topmost_element_it_names_inside_the_ones_named_before_it() {
        let elements =
            [(ids("root sidebar list row"), at(0.)), (ids("root rows"), at(20.)), (ids("root menu row"), at(40.)), (ids("root menu row icon"), at(60.))];
        assert_eq!(find(&elements, &ids("row")), Some(at(40.)));
        assert_eq!(find(&elements, &ids("sidebar row")), Some(at(0.)));
        assert_eq!(find(&elements, &ids("root sidebar list row")), Some(at(0.)));
        assert_eq!(find(&elements, &ids("ows")), None);
        assert_eq!(find(&elements, &ids("menu sidebar row")), None);
        assert_eq!(find(&elements, &ids("list sidebar row")), None);
    }

    #[test]
    fn an_id_holding_a_path_is_one_id_and_a_star_stands_for_any_text() {
        let row = "aside-tree:/tmp/verify-zoes.x/home/code/app-android.worktrees/fix-ota-resume".to_string();
        let delete = "aside-delete:/tmp/verify-zoes.x/home/code/app-android.worktrees/fix-ota-resume".to_string();
        let elements = [(vec!["rows".into(), row.clone()], at(0.)), (vec!["rows".into(), row.clone(), delete], at(40.))];
        assert_eq!(find(&elements, std::slice::from_ref(&row)), Some(at(0.)));
        assert_eq!(find(&elements, &ids("aside-tree:*/fix-ota-resume")), Some(at(0.)));
        assert_eq!(find(&elements, &ids("aside-delete:*")), Some(at(40.)));
        assert_eq!(find(&elements, &ids("fix-ota-resume")), None);
        assert_eq!(find(&elements, &ids("*fix-ota")), None);
    }

    #[test]
    fn every_checked_in_scenario_parses() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../.ui-review/scenarios");
        let scripts: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
        assert!(!scripts.is_empty());
        for path in scripts {
            let text = std::fs::read_to_string(&path).unwrap();
            if let Err(e) = super::script::parse_script(&text, |name| super::step(name).is_some()) {
                panic!("{}: {e}", path.display());
            }
        }
    }

    #[test]
    fn a_layout_lists_each_element_in_window_points() {
        let b = Bounds { origin: point(px(1.5), px(2.)), size: size(px(30.), px(4.)) };
        let rows: serde_json::Value = serde_json::from_str(&layout_json(&[(ids("a b:/c"), b)])).unwrap();
        assert_eq!(rows, serde_json::json!([{ "id": "b:/c", "path": ["a", "b:/c"], "x": 1.5, "y": 2.0, "w": 30.0, "h": 4.0 }]));
    }

    #[test]
    fn every_step_ui_review_names_is_still_that_step() {
        let config = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../.ui-review/config.json");
        let config: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(config).unwrap()).unwrap();
        let named = config["screens"].as_object().unwrap().values().filter_map(|s| s["capture"].as_array()).flatten().filter_map(|s| s.as_str());
        let gone: std::collections::BTreeSet<&str> = named.filter(|n| super::step(n).is_none()).collect();
        // config.json named these before scripts existed; no step has had them since.
        assert_eq!(gone, ["comment", "rail"].into());
    }
}
