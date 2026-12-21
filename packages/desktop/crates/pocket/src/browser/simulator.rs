pub(crate) mod canvas;
pub(crate) mod canvas_view;
pub(crate) mod device_view;
pub(crate) mod inspector;
mod picture;

use crate::add_to_chat::default_target;
use crate::browser::Browser;
use crate::chat::Route;
use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use gpui_kit::*;
use std::path::PathBuf;
use workspace::{Place, Tab};

const XCODE: &str = "macappstore://apps.apple.com/app/xcode/id497799835";

/// What the Simulator's page asks of the app.
#[derive(Debug, PartialEq)]
enum Post {
    Shot(PathBuf),
    Ask(String),
    AppStore,
}

fn post(body: &str) -> Option<Post> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let field = |k: &str| v.get(k).and_then(|f| f.as_str()).filter(|f| !f.is_empty()).map(str::to_string);
    match v.get("kind")?.as_str()? {
        "sim.shot" => field("path").map(|p| Post::Shot(p.into())),
        "sim.ask" => field("text").map(Post::Ask),
        "sim.appstore" => Some(Post::AppStore),
        _ => None,
    }
}

fn page_url(url: &str, dark: bool) -> String {
    format!("{url}?theme={}", if dark { "dark" } else { "light" })
}

/// Whether a post from a page now at `at` speaks for the Simulator: any page may post, so only pocketd's own counts.
fn trusted(at: Option<&str>, home: Option<&str>) -> bool {
    matches!((at, home), (Some(at), Some(home)) if at.starts_with(home))
}

/// Whether pocketd, connected again, must give the Simulator's page again: a restart changes its token, which leaves a
/// tab still showing the Simulator on a dead page. `offered` is whether the pocketd that came back has a Simulator,
/// which the one before it says nothing of.
fn asks_again<'a>(offered: bool, tabs: impl IntoIterator<Item = &'a Browser>) -> bool {
    offered && tabs.into_iter().any(|b| b.sim)
}

impl Desktop {
    /// Asks pocketd for the Simulator's page again once it is back, so an open Simulator tab loads the new one.
    pub(crate) fn sim_reconnected(&mut self) {
        if asks_again(self.agents.sim_offered(), self.browsers.tabs.values()) {
            self.outbox.local.sim_open();
        }
    }

    /// The Simulator's tab: shown where it is, else opened at `place`.
    pub(crate) fn open_simulator(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.sim_offered() {
            self.fail("Zoes can't show the Simulator yet. Update it and try again.", cx);
            return cx.notify();
        }
        let Some(tree) = self.place(cx) else { return };
        let sims: Vec<u64> = self.browsers.tabs.iter().filter(|(_, b)| b.sim).map(|(id, _)| *id).collect();
        // Asked again each time: pocketd's token changes when it restarts, which leaves an open tab on a dead page.
        self.outbox.local.sim_open();
        let found =
            self.workspace(&tree, cx, |w| sims.iter().find_map(|id| w.tree.find(|t| matches!(t, Tab::Web(x) if x == id)).map(|(pane, i)| (pane, i, *id))));
        if let Some((pane, i, id)) = found {
            // Asked for again from the inspector, the tab goes back to the screen.
            if let Some(b) = self.browsers.tabs.get_mut(&id).filter(|b| b.inspect) {
                (b.inspect, b.page) = (false, None);
            }
            self.select_tab(pane, i, window, cx);
            return;
        }
        let id = self.browsers.open();
        if let Some(b) = self.browsers.tabs.get_mut(&id) {
            (b.sim, b.loading) = (true, true);
        }
        self.workspace(&tree, cx, |w| w.open_web(id, place));
        self.screen = Screen::Sessions;
        self.new_form.update(cx, |f, cx| f.set_shown(false, cx));
        self.save_soon(cx);
        cx.notify();
    }

    /// pocketd's answer to `sim.open`: the Simulator's tabs not on that page yet load it.
    pub(crate) fn sim_opened(&mut self, url: Result<String, String>, window: &mut Window, cx: &mut Context<Self>) {
        match url {
            Ok(url) => {
                self.browsers.sim_url = Some(url.clone());
                let waiting: Vec<(u64, bool)> = self
                    .browsers
                    .tabs
                    .iter()
                    .filter(|(_, b)| b.sim && !trusted(b.page.as_ref().and_then(|p| p.url()).as_deref(), Some(&url)))
                    .map(|(id, b)| (*id, b.inspect))
                    .collect();
                for (id, inspect) in waiting {
                    if inspect {
                        self.browse(id, page_url(&url, theme::is_dark()), window, cx);
                    } else {
                        self.sim_screen(id, url.clone(), window, cx);
                    }
                }
            }
            Err(reason) => self.fail(format!("Couldn't open the Simulator: {reason}"), cx),
        }
        cx.notify();
    }

    /// The Simulator's tab drawn natively, once pocketd has given its page.
    pub(crate) fn sim_screen_view(&self, id: u64) -> Option<AnyElement> {
        self.browsers.screens.get(&id).map(|(s, _, _)| div().flex_1().min_h_0().flex().flex_col().child(s.clone()).into_any_element())
    }

    /// Kept beside the screen rather than read from it: reading it would redraw the window at each of its frames.
    pub(crate) fn sim_screen_focus(&self, id: u64) -> Option<FocusHandle> {
        self.browsers.screens.get(&id).map(|(_, focus, _)| focus.clone())
    }

    /// Whether Esc is for the Simulator's own: notes being pinned or a test being recorded there, with the keys on them.
    pub(crate) fn sim_takes_escape(&self, window: &Window, cx: &App) -> bool {
        self.browsers.screens.values().any(|(s, _, _)| s.read(cx).takes_escape(window, cx))
    }

    /// Gives the keys to web tab `id`: its native screen when it has one, else the browser's.
    pub(crate) fn focus_web_tab(&self, id: u64, window: &mut Window, cx: &mut App) {
        match self.sim_screen_focus(id) {
            Some(focus) => window.focus(&focus, cx),
            None => window.focus(&self.browsers.focus, cx),
        }
    }

    fn sim_screen(&mut self, id: u64, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((screen, _, _)) = self.browsers.screens.get(&id) {
            screen.update(cx, |s, cx| s.set_page(url, cx));
            return;
        }
        if let Some(b) = self.browsers.tabs.get_mut(&id) {
            b.loading = false;
        }
        let screen = cx.new(|cx| canvas_view::SimCanvas::new(url, window, cx));
        let sub = cx.subscribe_in(&screen, window, move |this, _, ev: &canvas_view::ScreenEvent, window, cx| match ev {
            canvas_view::ScreenEvent::Shot(path) => this.sim_to_chat(Ask::Attach(path.clone()), cx),
            canvas_view::ScreenEvent::Quote(text) => drop(this.sim_quote(text, window, cx)),
            canvas_view::ScreenEvent::Noted { text, notes, page } => {
                let Some(chat) = this.sim_quote(text, window, cx) else { return };
                let (page, notes) = (page.clone(), notes.clone());
                // Left untold, the notes stay any agent's to read and close.
                let told = async move {
                    if let Err(e) = device::notes::told(&page, &notes, &chat) {
                        eprintln!("simulator: the notes' chat wasn't kept: {e}");
                    }
                };
                cx.background_executor().spawn(told).detach();
            }
            canvas_view::ScreenEvent::Page => {
                if let Some(b) = this.browsers.tabs.get_mut(&id) {
                    b.inspect = true;
                }
                this.browsers.screens.remove(&id);
                if let Some(url) = this.browsers.sim_url.clone() {
                    this.browse(id, page_url(&url, theme::is_dark()), window, cx);
                }
                cx.notify();
            }
            canvas_view::ScreenEvent::Failed(reason) => {
                this.fail(reason.clone(), cx);
                cx.notify();
            }
        });
        let focus = screen.read(cx).focus_handle();
        let takes_keys = self.web_tab(self.focused_pane(cx), cx) == Some(id) && self.browsers.focus.is_focused(window);
        self.browsers.screens.insert(id, (screen, focus.clone(), sub));
        if takes_keys {
            window.focus(&focus, cx);
        }
    }

    pub(super) fn on_sim_post(&mut self, id: u64, body: &str, cx: &mut Context<Self>) {
        let Some(b) = self.browsers.tabs.get(&id).filter(|b| b.sim) else { return };
        let at = b.page.as_ref().and_then(|p| p.url());
        if !trusted(at.as_deref(), self.browsers.sim_url.as_deref()) {
            return;
        }
        match post(body) {
            Some(Post::Shot(path)) => self.sim_to_chat(Ask::Attach(path), cx),
            Some(Post::Ask(text)) => self.sim_to_chat(Ask::Prompt(text), cx),
            Some(Post::AppStore) => cx.open_url(XCODE),
            None => {}
        }
    }

    /// The agent a quote would go to, with its terminal and provider.
    fn sim_chat(&mut self, cx: &mut Context<Self>) -> Option<(String, String, String)> {
        if self.agents.observe_only() {
            return None;
        }
        let choices = self.chat_choices(cx);
        let target = self.chat_target(&choices, cx).or_else(|| default_target(None, self.session(), &choices));
        let chat = target.and_then(|t| self.agents.get(&t).map(|a| (t.clone(), a.terminal_id.clone(), a.provider.clone())));
        if chat.is_none() {
            self.fail("No agent here to send it to. Start a session first.", cx);
            cx.notify();
        }
        chat
    }

    /// Hands the page's ask to that agent; a TUI one has it pasted.
    fn sim_to_chat(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let Some((agent, terminal, provider)) = self.sim_chat(cx) else { return };
        match (self.route(&terminal, cx), ask) {
            (Route::Chat, Ask::Attach(path)) => self.chat_draft_edit(&agent, cx, |d| d.drop_files(&[path])),
            (Route::Chat, Ask::Prompt(text)) => self.chat_command(&agent, chat::Command::Send(text), cx),
            (Route::Paste, Ask::Attach(path)) => self.send_input(&terminal, &term::paste_bytes(&path.to_string_lossy(), true), cx),
            (Route::Paste, Ask::Prompt(text)) => self.sim_paste_and_send(terminal, &text, cx),
            (Route::Blocked, _) => return self.sim_blocked(cx),
        }
        self.flash_added(provider, cx);
        cx.notify();
    }

    /// Puts what a device logged in that agent's input, for the user to say what to do with it, or sends it where the
    /// user has quotes sent at once. Returns the agent that got it.
    fn sim_quote(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let (agent, terminal, provider) = self.sim_chat(cx)?;
        match (self.route(&terminal, cx), self.store.agents.send_now) {
            (Route::Chat, true) => self.chat_command(&agent, chat::Command::Send(text.into()), cx),
            (Route::Chat, false) => self.chats.composer.update(cx, |c, cx| c.add_text(&agent, text, window, cx)),
            (Route::Paste, true) => self.sim_paste_and_send(terminal, text, cx),
            (Route::Paste, false) => self.send_input(&terminal, &term::paste_bytes(text, true), cx),
            (Route::Blocked, _) => {
                self.sim_blocked(cx);
                return None;
            }
        }
        self.flash_added(provider, cx);
        cx.notify();
        Some(agent)
    }

    fn sim_paste_and_send(&mut self, terminal: String, text: &str, cx: &mut Context<Self>) {
        self.send_input(&terminal, &term::paste_bytes(text, true), cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::add_to_chat::SEND_AFTER).await;
            this.update(cx, |d, cx| d.send_input(&terminal, b"\r", cx))
        })
        .detach();
    }

    fn sim_blocked(&mut self, cx: &mut Context<Self>) {
        self.fail("This agent can't take pasted text right now.", cx);
        cx.notify();
    }
}

enum Ask {
    Attach(PathBuf),
    Prompt(String),
}

#[cfg(test)]
mod tests {
    use super::{Post, asks_again, page_url, post, trusted};
    use crate::browser::Browser;
    use agents::{Agents, Event};

    #[test]
    fn a_pocketd_back_gives_the_page_again_only_while_a_simulator_tab_is_open() {
        let page = Browser::default();
        let sim = Browser { sim: true, ..Browser::default() };
        assert!(asks_again(true, [&page, &sim]));
        assert!(!asks_again(true, [&page]));
        assert!(!asks_again(true, []));
    }

    #[test]
    fn a_pocketd_that_came_back_without_a_simulator_is_not_asked_for_its_page() {
        let sim = Browser { sim: true, ..Browser::default() };
        let connected = |caps: &[&str]| Event::Connected { scopes: Vec::new(), caps: caps.iter().map(|c| c.to_string()).collect(), version: String::new() };
        let mut agents = Agents::default();
        agents.apply_from(None, connected(&["sim.v1"]));
        assert!(asks_again(agents.sim_offered(), [&sim]));
        agents.apply_from(None, connected(&[]));
        assert!(!asks_again(agents.sim_offered(), [&sim]), "what the pocketd before offered says nothing of this one");
    }

    #[test]
    fn the_page_follows_the_apps_appearance() {
        assert_eq!(page_url("http://127.0.0.1:7777/sim/t/", true), "http://127.0.0.1:7777/sim/t/?theme=dark");
        assert_eq!(page_url("http://127.0.0.1:7777/sim/t/", false), "http://127.0.0.1:7777/sim/t/?theme=light");
    }

    #[test]
    fn only_pocketds_own_page_speaks_for_the_simulator() {
        let home = Some("http://127.0.0.1:7777/sim/t/");
        assert!(trusted(Some("http://127.0.0.1:7777/sim/t/?theme=dark"), home));
        assert!(!trusted(Some("https://example.com/"), home));
        assert!(!trusted(None, home));
        assert!(!trusted(Some("http://127.0.0.1:7777/sim/t/"), None));
    }

    #[test]
    fn a_post_reads_as_what_it_asks() {
        assert_eq!(post(r#"{"kind":"sim.shot","path":"/tmp/a.png"}"#), Some(Post::Shot("/tmp/a.png".into())));
        assert_eq!(post(r#"{"kind":"sim.ask","text":""}"#), None);
        assert_eq!(post(r#"{"kind":"other"}"#), None);
    }
}
