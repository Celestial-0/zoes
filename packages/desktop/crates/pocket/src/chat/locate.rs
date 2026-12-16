use crate::desktop::Desktop;
use chat::{Block, ToolKind, Transcript};
use gpui_kit::*;
use std::collections::HashSet;
use std::path::Path;
use theme::*;
use workspace::Doc;

/// Files a chip may mean, offered under it: the agent's id, where it was clicked, the paths.
pub(crate) type Choice = (String, Point<Pixels>, Vec<String>);

/// Files the agent read, edited or wrote, its sub-agents' too, latest first, each once.
pub(super) fn touched(t: &Transcript) -> Vec<String> {
    fn collect(t: &Transcript, paths: &mut Vec<String>) {
        for block in t.turns.iter().flat_map(|turn| &turn.blocks) {
            let Block::Tool(call) = block else { continue };
            match &call.kind {
                ToolKind::Read { path } | ToolKind::Edit { path, .. } | ToolKind::Write { path, .. } => paths.push(path.clone()),
                ToolKind::Agent(sub) => collect(&sub.transcript, paths),
                ToolKind::Workflow(w) => collect(&w.transcript, paths),
                _ => {}
            }
        }
    }
    let mut paths = Vec::new();
    collect(t, &mut paths);
    paths.reverse();
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(p.clone()));
    paths
}

/// Of `paths`, those `written` names: itself, or one ending in `/written`.
fn naming(written: &str, paths: Vec<String>) -> Vec<String> {
    let tail = format!("/{written}");
    paths.into_iter().filter(|p| p == written || p.ends_with(&tail)).collect()
}

/// The files a chip naming `written` may mean: the latest the agent touched, else each in the repo under `cwd`.
fn candidates(written: &str, cwd: &str, touched: Vec<String>, repo: impl FnOnce() -> Vec<String>) -> Vec<String> {
    if let Some(latest) = naming(written, touched).into_iter().next() {
        return vec![latest];
    }
    naming(written, repo()).into_iter().map(|p| crate::util::join(cwd, &p)).collect()
}

/// A shell command can leave an HTML file without a page card. A link to it opens the same preview.
/// Check the resolved file off the UI thread, keeping missing files and directories in the file viewer.
fn linked_page(path: &str, cwd: &str) -> Option<chat::Preview> {
    if !chat::is_html(path) || hosts::split(cwd).0.is_some() || hosts::split(path).0.is_some() || path.starts_with(r"\\") {
        return None;
    }
    let title = Path::new(path).file_name()?.to_str()?.to_string();
    // A browser collapses ".." before following symlinks. Give it and Source the same resolved path.
    let file = Path::new(&crate::util::join(cwd, path)).canonicalize().ok()?;
    let path = file.to_str()?;
    // Windows canonical paths use the verbatim prefix, which a file URL can't carry.
    #[cfg(windows)]
    let path = path.strip_prefix(r"\\?\").filter(|p| hosts::on_windows(p))?;
    (chat::is_html(path) && file.is_file()).then(|| chat::Preview { title, path: path.to_string() })
}

enum Located {
    File(String),
    Page(chat::Preview),
    Choices(Vec<String>),
}

impl Located {
    /// A menu choice is final, even if the selected file disappeared while the menu was open.
    fn exact(path: String, cwd: &str) -> Self {
        if web::IN_APP
            && let Some(page) = linked_page(&path, cwd)
        {
            return Self::Page(page);
        }
        Self::File(path)
    }
}

impl Desktop {
    /// Opens a chat link, looking up a missing name among the files the agent touched and then in the repo.
    pub(super) fn chat_open_file(&mut self, agent: &str, path: String, cwd: &str, window: &mut Window, cx: &mut Context<Self>) {
        if hosts::split(cwd).0.is_some() || hosts::split(&path).0.is_some() {
            return self.open_doc(Doc::File(path), false, cx);
        }
        let written = path.strip_prefix(cwd).map(|w| w.trim_start_matches('/').to_string());
        if written.is_none() && !(web::IN_APP && chat::is_html(&path)) {
            return self.open_doc(Doc::File(path), false, cx);
        }
        let touched = written.as_ref().and_then(|_| self.chats.views.get(agent)).map(|v| touched(&v.read(cx).transcript())).unwrap_or_default();
        let (cwd, runner) = (cwd.to_string(), hosts::runner_for(cwd));
        let task = cx.background_executor().spawn(async move {
            let mut path = path;
            if let Some(written) = written
                && !Path::new(&path).exists()
            {
                let mut found = candidates(&written, &cwd, touched, || git::ls_files(&runner, &cwd));
                match found.len() {
                    0 => {}
                    1 => path = found.remove(0),
                    _ => return Located::Choices(found),
                }
            }
            Located::exact(path, &cwd)
        });
        self.show_chat_file(agent, task, window, cx);
    }

    fn show_chat_file(&mut self, agent: &str, task: Task<Located>, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position();
        let agent = agent.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |d, window, cx| match result {
                Located::Page(page) => d.preview_page(page, &agent, window, cx),
                Located::File(path) => d.open_doc(Doc::File(path), false, cx),
                Located::Choices(found) => {
                    d.close_menus(cx);
                    d.chats.files = Some((agent, at, found));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The files a chip in `agent`'s chat may mean, while they're offered.
    pub(super) fn chat_files_menu(&self, agent: &str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (_, at, paths) = self.chats.files.as_ref().filter(|(a, ..)| a == agent)?;
        let cwd = self.agents.get(agent).map(|a| format!("{}/", a.cwd)).unwrap_or_default();
        let mut menu = ui::pop(div().id("chat-files")).w(px(360.)).p(px(6.)).flex().flex_col().occlude().on_mouse_down_out(cx.listener(
            |this, _: &MouseDownEvent, _, cx| {
                this.chats.files = None;
                cx.notify();
            },
        ));
        for (i, path) in paths.iter().enumerate() {
            let label = path.strip_prefix(&cwd).unwrap_or(path);
            let path = path.clone();
            let agent = agent.to_string();
            menu = menu.child(ui::menu_pick(("chat-file", i), file_icon(&path, false, false, 14.), label, false).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.chats.files = None;
                    let cwd = this.agents.get(&agent).map(|a| a.cwd.clone()).unwrap_or_default();
                    let path = path.clone();
                    let task = cx.background_executor().spawn(async move { Located::exact(path, &cwd) });
                    this.show_chat_file(&agent, task, window, cx);
                },
            )));
        }
        Some(deferred(anchored().position(*at).snap_to_window_with_margin(px(8.)).child(ui::menu_in("chat-files-in", menu))).with_priority(1))
    }
}

#[cfg(test)]
mod tests {
    use super::{Located, candidates, linked_page, touched};
    use chat::{Block, SubAgent, ToolCall, ToolKind, ToolStatus, Transcript, Turn};

    #[test]
    fn a_link_to_local_html_opens_the_page_even_without_a_write_tool() {
        use crate::chat::markdown::{Target, target};
        let dir = std::env::temp_dir().join(format!("zoes-chat-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cwd = dir.to_str().unwrap();
        for name in ["dashboard.html", "Report.HTM"] {
            let path = dir.join(name).to_str().unwrap().to_string();
            std::fs::write(&path, "<h1>Report</h1>").unwrap();
            let expected = std::fs::canonicalize(&path).unwrap();
            for link in [name, &path] {
                let Target::File(file) = target(link, cwd, "") else { panic!("expected a file link") };
                let page = linked_page(&file, cwd).unwrap();
                assert_eq!(page.title, name);
                assert_eq!(std::fs::canonicalize(&page.path).unwrap(), expected);
            }
            assert_eq!(std::fs::canonicalize(linked_page(name, cwd).unwrap().path).unwrap(), expected, "a match from the transcript may be relative");
            assert_eq!(linked_page(&path, "//box/project"), None);
            assert_eq!(linked_page(&hosts::place("box", &path), cwd), None);
        }
        std::fs::create_dir_all(dir.join("folder.html")).unwrap();
        std::fs::write(dir.join("notes.md"), "Notes").unwrap();
        for name in ["notes.md", "missing.html", "folder.html"] {
            assert_eq!(linked_page(name, cwd), None);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn choosing_a_missing_file_does_not_search_again_or_substitute_another_match() {
        let dir = std::env::temp_dir().join(format!("zoes-chat-choice-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/page.html"), "other").unwrap();
        let cwd = dir.to_str().unwrap();
        let choices = candidates("page.html", cwd, vec![], || vec!["page.html".into(), "src/page.html".into()]);
        assert_eq!(choices.len(), 2);
        assert!(matches!(Located::exact(choices[0].clone(), cwd), Located::File(path) if path == choices[0]));
        assert_eq!(matches!(Located::exact(choices[1].clone(), cwd), Located::Page(_)), web::IN_APP);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn preview_and_source_follow_a_symlink_before_traversing_its_parent() {
        let dir = std::env::temp_dir().join(format!("zoes-chat-parent-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("other/inner")).unwrap();
        std::os::unix::fs::symlink("other/inner", dir.join("alias")).unwrap();
        std::fs::write(dir.join("page.html"), "wrong").unwrap();
        let expected = dir.join("other/page.html");
        std::fs::write(&expected, "right").unwrap();
        let page = linked_page("alias/../page.html", dir.to_str().unwrap()).unwrap();
        assert_eq!(std::path::Path::new(&page.path), expected.canonicalize().unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn call(kind: ToolKind) -> Block {
        Block::Tool(ToolCall { id: String::new(), name: String::new(), kind, status: ToolStatus::Ok, output: None, duration_ms: None, at: 0 })
    }

    fn transcript(blocks: Vec<Block>) -> Transcript {
        Transcript { turns: vec![Turn { blocks, ..Default::default() }] }
    }

    fn read(path: &str) -> Block {
        call(ToolKind::Read { path: path.into() })
    }

    #[test]
    fn touched_files_come_latest_first_once_each_with_a_sub_agents() {
        let sub = transcript(vec![call(ToolKind::Edit { path: "/r/b.rs".into(), diff: None })]);
        let t = transcript(vec![
            read("/r/a.rs"),
            call(ToolKind::Agent(SubAgent { transcript: sub, ..Default::default() })),
            call(ToolKind::Shell { command: "ls".into(), description: String::new() }),
            read("/r/a.rs"),
            call(ToolKind::Write { path: "/r/c.rs".into(), diff: None }),
        ]);
        assert_eq!(touched(&t), ["/r/c.rs", "/r/a.rs", "/r/b.rs"]);
    }

    #[test]
    fn a_bare_name_means_the_latest_touched_file_so_named_before_any_in_the_repo() {
        let touched = vec!["/r/src/x_add_to_chat.rs".to_string(), "/r/src/b/add_to_chat.rs".to_string(), "/r/src/a/add_to_chat.rs".to_string()];
        assert_eq!(candidates("add_to_chat.rs", "/r", touched, || panic!("the repo isn't listed")), ["/r/src/b/add_to_chat.rs"]);
    }

    #[test]
    fn untouched_names_are_matched_whole_against_the_repo() {
        let repo = || ["src/a/add_to_chat.rs", "src/my_add_to_chat.rs", "b/add_to_chat.rs", "add_to_chat.rs.bak"].map(String::from).to_vec();
        assert_eq!(candidates("add_to_chat.rs", "/r", Vec::new(), repo), ["/r/src/a/add_to_chat.rs", "/r/b/add_to_chat.rs"]);
        assert_eq!(candidates("a/add_to_chat.rs", "/r", Vec::new(), repo), ["/r/src/a/add_to_chat.rs"]);
        assert!(candidates("gone.rs", "/r", Vec::new(), repo).is_empty());
    }
}
