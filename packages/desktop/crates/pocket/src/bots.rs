//! The Bots page (bots.v2): the bots in the sidebar column by folder, the selected bot's chat or one of its pages in the
//! middle under a floating title pill, and its Activity panel on the right.

pub(crate) mod colors;
mod connectors;
pub(crate) mod history;
mod list;
pub(crate) mod memory;
pub(crate) mod origin;
mod page;
pub(crate) mod panel;
mod setup;
pub(crate) mod soul;
pub(crate) mod status;
pub(crate) mod tab;
pub(crate) mod tasks;
pub(crate) mod wakes;

use crate::desktop::Desktop;
use crate::desktop::chrome::{Overlay, Screen};
use agents::bots::{BotError, BotInfo, BotPatch};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
pub(crate) use list::logic::stopped;
use list::{BotList, BotListEvent};
use memory::{MemoryEvent, MemoryView};
use soul::{SoulEvent, SoulView};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tab::Tab;

actions!(desktop, [NewBot, ToggleBotPanel]);

pub(crate) enum RunMenu {
    Agents,
    Models { slider: Rc<RefCell<crate::composer::effort_slider::EffortSlider>>, scroll: UniformListScrollHandle },
}

impl RunMenu {
    fn models() -> Self {
        Self::Models { slider: Default::default(), scroll: Default::default() }
    }
}

pub(crate) struct BotScreens {
    pub(crate) list: Entity<BotList>,
    pub(crate) search: Entity<InputState>,
    pub(crate) connectors: Entity<connectors::ConnectorsView>,
    pub(crate) soul: Entity<SoulView>,
    pub(crate) memory: Entity<MemoryView>,
    pub(crate) new_bot: Entity<crate::modals::new_bot::NewBotForm>,
    pub(crate) settings: Entity<crate::modals::bot_settings::BotSettingsForm>,
    pub(crate) selected: Option<String>,
    pub(crate) tab: Tab,
    /// The Activity panel as the owner left it; `None` shows it wherever it fits.
    pub(crate) panel: Option<bool>,
    /// How open the panel is, 0 to 1, springing to where `panel` puts it; `None` until first drawn, so it doesn't open
    /// on arrival.
    pub(crate) panel_glide: Option<crate::glide::Glide>,
    pub(crate) pane: panel::Panel,
    pub(crate) menu: Option<RunMenu>,
    efforts: HashMap<(String, String, String), String>,
    pub(crate) wake_editor: Entity<crate::modals::wake_editor::WakeEditor>,
    pub(crate) wake_menu: Option<wakes::Wake>,
    opened: HashSet<String>,
    /// Bots with a live home chat asked for their marks on this connection; pocketd sends them only on `bot.open`.
    marked: HashSet<String>,
    /// The home chat that last took the keys, so a bot newly shown hands them to its own chat once.
    focused: Option<String>,
    /// A create pocketd acked, held until `bot.list` holds the bot it made.
    awaited: Option<crate::modals::new_bot::draft::Submitted>,
    /// A New folder asked for: the bot to put in it, and the folder ids there were before.
    pub(crate) folder_for: Option<(String, Vec<String>)>,
    /// The New bot sheet's creates not yet answered, by request id.
    pub(crate) creating: HashMap<String, crate::modals::new_bot::draft::Submitted>,
    /// The bot whose memory was last asked for while the Memory page showed it.
    memory_for: Option<String>,
    /// The bot whose activity was last asked for.
    activity_for: Option<String>,
    pub(crate) history: history::ChatHistory,
    pub(crate) chat: crate::bot_chat::BotChat,
    pub(crate) threads: crate::bot_chat::threads::Threads,
    /// Since when the page has waited for pocketd's first `bot.list`.
    waiting_since: Option<Instant>,
    /// The settings changes not yet answered, by request id, with the bot's name for the toast saying they were saved.
    saving: HashMap<String, String>,
    /// The problem banners the owner shut this session, by bot and what they said.
    dismissed: HashSet<(String, String)>,
    pub(crate) tasks: tasks::Tasks,
}

/// How long the list waits for pocketd's bots before it says it couldn't load them.
const LIST_WAIT: Duration = Duration::from_secs(10);

/// Whether to welcome the owner to bots: once per desktop, when pocketd has listed only the main bot.
fn should_welcome(listed: bool, bots: usize, welcomed: bool) -> bool {
    listed && bots == 1 && !welcomed
}

/// Whether the list has waited for its bots longer than it should.
fn waited_too_long(since: Option<Instant>, now: Instant) -> bool {
    since.is_some_and(|t| now.saturating_duration_since(t) >= LIST_WAIT)
}

impl BotScreens {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Desktop>) -> (Self, Vec<Subscription>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find a bot or thread"));
        let list = cx.new(|cx| BotList::new(window, cx));
        let soul = cx.new(|cx| SoulView::new(window, cx));
        let memory = cx.new(|cx| MemoryView::new(window, cx));
        let new_bot = cx.new(|cx| crate::modals::new_bot::NewBotForm::new(window, cx));
        let settings = cx.new(|cx| crate::modals::bot_settings::BotSettingsForm::new(window, cx));
        let wake_editor = cx.new(|cx| crate::modals::wake_editor::WakeEditor::new(window, cx));
        let connectors = cx.new(|cx| connectors::ConnectorsView::new(window, cx));
        let (chat, chat_subs) = crate::bot_chat::BotChat::new(window, cx);
        let (pane, pane_subs) = panel::Panel::new(window, cx);
        let mut subs = vec![
            cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&connectors, window, Desktop::on_connector_event),
            cx.observe(&connectors, |_, _, cx| cx.notify()),
            cx.subscribe_in(&list, window, Desktop::on_bot_list_event),
            cx.subscribe_in(&soul, window, Desktop::on_soul_event),
            cx.subscribe_in(&memory, window, Desktop::on_memory_event),
            cx.observe(&memory, |_, _, cx| cx.notify()),
            cx.subscribe_in(&new_bot, window, Desktop::on_new_bot_event),
            cx.subscribe_in(&settings, window, Desktop::on_bot_settings_event),
            cx.subscribe_in(&wake_editor, window, Desktop::on_wake_editor_event),
            cx.observe(&soul, |_, _, cx| cx.notify()),
        ];
        let screens = Self {
            search,
            list,
            connectors,
            soul,
            memory,
            new_bot,
            settings,
            selected: None,
            tab: Tab::Chat,
            panel: None,
            panel_glide: None,
            pane,
            menu: None,
            efforts: HashMap::new(),
            wake_editor,
            wake_menu: None,
            opened: HashSet::new(),
            marked: HashSet::new(),
            focused: None,
            awaited: None,
            folder_for: None,
            creating: HashMap::new(),
            memory_for: None,
            activity_for: None,
            history: Default::default(),
            chat,
            threads: Default::default(),
            waiting_since: None,
            saving: HashMap::new(),
            dismissed: HashSet::new(),
            tasks: Default::default(),
        };
        subs.extend(chat_subs);
        subs.extend(pane_subs);
        (screens, subs)
    }

    /// A settings change sent as `request`: its ack says it was saved to bot `name`'s settings.
    pub(crate) fn note_saving(&mut self, request: String, name: String) {
        self.saving.insert(request, name);
    }

    pub(crate) fn list_failed(&self) -> bool {
        waited_too_long(self.waiting_since, Instant::now())
    }

    pub(crate) fn capture_list_timeout(&mut self) {
        self.waiting_since = Some(Instant::now() - LIST_WAIT);
    }
}

impl Desktop {
    pub(crate) fn open_bots(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.bots_v2_offered() {
            return;
        }
        self.close_menus(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        if self.screen != Screen::Bots {
            self.bot_screens.focused = None;
            self.forget_bot_divider();
            if self.bot_screens.tab.shows_soul() {
                self.bot_screens.soul.update(cx, |s, cx| s.reread(cx));
            }
        }
        self.screen = Screen::Bots;
        if !self.agents.bots.listed {
            self.wait_for_bots(cx);
        }
        window.focus(&self.root, cx);
        self.settle_shown_bot(window, cx);
        self.welcome_bots(window, cx);
        cx.notify();
    }

    /// Starts the wait for pocketd's bots, redrawing once it runs out so the list can say it couldn't load them.
    fn wait_for_bots(&mut self, cx: &mut Context<Self>) {
        self.bot_screens.waiting_since = Some(Instant::now());
        cx.spawn(async |this, cx| {
            cx.background_executor().timer(LIST_WAIT).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// Shows the welcome if it is due, and marks it shown.
    fn welcome_bots(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bots = &self.agents.bots;
        if self.screen != Screen::Bots || self.overlay.is_some() || !should_welcome(bots.listed, bots.bots.len(), self.store.bots.welcomed) {
            return;
        }
        self.store.bots.welcomed = true;
        self.store.save();
        self.open(Overlay::BotWelcome, window, cx);
    }

    pub(crate) fn bots_listed(&self) -> bool {
        self.screen == Screen::Bots && self.agents.bots_v2_offered()
    }

    /// The bot on screen: the one picked while it exists, else the main bot.
    pub(crate) fn shown_bot(&self) -> Option<BotInfo> {
        if !self.bots_listed() {
            return None;
        }
        let bots = &self.agents.bots.bots;
        let picked = self.bot_screens.selected.as_deref().and_then(|id| self.agents.bots.bot(id));
        picked.or_else(|| list::logic::main_bot(bots, self.store.bots.main.as_deref())).cloned()
    }

    pub(crate) fn bots_waiting(&self) -> usize {
        if self.agents.bots_v2_offered() { status::waiting(&self.agents.bots.bots, &self.agents.list, &self.agents.pending) } else { 0 }
    }

    pub(crate) fn open_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.bot_screens.threads.reset();
        self.bot_screens.history.release_unread(bot);
        if self.bot_screens.selected.as_deref() != Some(bot) {
            self.bot_screens.soul.update(cx, |s, cx| s.leave(cx));
            self.forget_bot_divider();
            self.bot_screens.pane.reset(window, cx);
        }
        self.bot_screens.selected = Some(bot.to_string());
        self.change_tab(Tab::Chat, cx);
        self.settle_shown_bot(window, cx);
        cx.notify();
    }

    /// Shows the Chat tab of the bot whose Home chat runs in `terminal`, and says whether there is one.
    pub(crate) fn show_bot_home(&mut self, terminal: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.agents.bots_v2_offered() {
            return false;
        }
        let Some(bot) = list::logic::home_of(&self.agents.bots.bots, terminal).map(|b| b.id.clone()) else { return false };
        self.open_bots(window, cx);
        self.open_bot(&bot, window, cx);
        true
    }

    /// Run when the bot shown may have changed: a running one with no home chat is asked to start it, once, and a home
    /// chat newly shown takes the keys, once.
    pub(crate) fn settle_shown_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_memory();
        self.ask_activity();
        self.watch_tasks();
        self.place_bot_divider();
        self.ask_bot_history();
        self.mark_bot_read();
        let Some(bot) = self.shown_bot() else { return };
        if status::wants_open(&bot, &self.bot_screens.opened) {
            self.bot_screens.opened.insert(bot.id.clone());
            self.outbox.local.bot_open(&bot.id);
        } else if !bot.paused && !bot.first_run && bot.host_error.is_empty() && self.live_chat(&bot).is_some() && self.bot_screens.marked.insert(bot.id.clone())
        {
            self.outbox.local.bot_open(&bot.id);
        }
        if bot.terminal_id.is_empty() || self.bot_screens.focused.as_deref() == Some(bot.terminal_id.as_str()) {
            return;
        }
        self.bot_screens.focused = Some(bot.terminal_id.clone());
        cx.defer_in(window, |this, window, cx| this.bot_screens.chat.input.update(cx, |s, cx| s.focus(window, cx)));
    }

    /// Changes the bot's settings, telling the owner once pocketd saved them.
    pub(crate) fn save_bot_settings(&mut self, bot: &str, patch: &BotPatch) {
        let request = self.outbox.local.bot_update(bot, patch);
        if let Some(b) = self.agents.bots.bot(bot) {
            self.bot_screens.saving.insert(request, b.name.clone());
        }
    }

    pub(crate) fn set_bot_paused(&mut self, bot: &str, paused: bool, cx: &mut Context<Self>) {
        self.bot_screens.menu = None;
        self.outbox.local.bot_update(bot, &BotPatch { paused: Some(paused), ..Default::default() });
        cx.notify();
    }

    pub(crate) fn ask_delete_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.bot_screens.menu = None;
        self.open(Overlay::DeleteBot(bot.to_string()), window, cx);
    }

    pub(crate) fn delete_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.outbox.local.bot_delete(bot);
        if self.bot_screens.selected.as_deref() == Some(bot) {
            self.bot_screens.selected = None;
        }
        self.close_overlay(window, cx);
    }

    /// Shows `tab` of the bot; the soul's edits are saved on leaving its pages, and read again on coming back.
    pub(crate) fn change_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let showed = self.bot_screens.tab.shows_soul();
        self.bot_screens.tab = tab;
        self.bot_screens.menu = None;
        self.bot_screens.tasks.menu = false;
        self.watch_tasks();
        let reread = !showed && tab.shows_soul();
        self.bot_screens.soul.update(cx, |s, cx| if reread { s.reread(cx) } else { s.save(cx) });
        self.ask_memory();
        cx.notify();
    }

    pub(crate) fn toggle_bot_panel(&mut self, window: &Window, cx: &mut Context<Self>) {
        let shows = panel::logic::shows(self.bot_screens.panel, window.viewport_size().width.as_f32());
        self.bot_screens.panel = Some(!shows);
        cx.notify();
    }

    /// A new pocketd connection has no memory or activity subscriptions, so the page asks again.
    pub(crate) fn bots_reconnected(&mut self) {
        self.bot_screens.memory_for = None;
        self.bot_screens.activity_for = None;
        self.bot_screens.marked.clear();
        self.bot_screens.chat.proofs.forget_unanswered();
        self.bot_screens.chat.answered.clear();
        self.bot_screens.chat.images.loaded.retain(|_, l| !matches!(l, crate::lightbox::Loaded::Waiting));
        self.reset_bot_history();
        self.ask_memory();
        self.ask_activity();
    }

    /// Asks for the shown bot's memory once the Memory page shows it; pocketd then sends each change itself.
    fn ask_memory(&mut self) {
        let shown = self.shown_bot().filter(|_| self.bot_screens.tab == Tab::Memory || self.bot_screens.chat.library).map(|b| b.id);
        if shown != self.bot_screens.memory_for
            && let Some(bot) = &shown
        {
            self.outbox.local.bot_memory(bot);
        }
        self.bot_screens.memory_for = shown;
    }

    /// Asks for the shown bot's activity, for its panel; pocketd then sends each change itself.
    fn ask_activity(&mut self) {
        let shown = self.shown_bot().map(|b| b.id);
        if shown != self.bot_screens.activity_for
            && let Some(bot) = &shown
        {
            self.outbox.local.bot_activity(bot);
        }
        self.bot_screens.activity_for = shown;
    }

    fn on_connector_event(&mut self, _: &Entity<connectors::ConnectorsView>, ev: &connectors::ConnectorEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev {
            connectors::ConnectorEvent::Set { bot, name, config, secrets } => _ = self.outbox.local.bot_connector_set(bot, name, config, secrets),
            connectors::ConnectorEvent::Delete { bot, name } => _ = self.outbox.local.bot_connector_delete(bot, name),
        }
        cx.notify();
    }

    fn on_memory_event(&mut self, _: &Entity<MemoryView>, ev: &MemoryEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev {
            MemoryEvent::Set { bot, fact, change } => _ = self.outbox.local.bot_memory_set(bot, fact, change),
            MemoryEvent::Undo { bot, entry } => _ = self.outbox.local.bot_memory_undo(bot, entry),
            MemoryEvent::Remember { draft, edits } => _ = self.outbox.local.draft_accept(draft, edits.clone()),
            MemoryEvent::Dismiss { draft } => _ = self.outbox.local.draft_dismiss(draft),
        }
        cx.notify();
    }

    pub(crate) fn bots_menu_open(&self, cx: &App) -> bool {
        self.bot_screens.menu.is_some()
            || self.bot_screens.tasks.menu
            || self.bot_screens.threads.menu
            || self.bot_screens.wake_menu.is_some()
            || self.bot_screens.list.read(cx).menu_open()
            || self.bot_screens.soul.read(cx).menu_open()
            || self.bot_screens.memory.read(cx).menu_open()
    }

    pub(crate) fn shut_bots_menus(&mut self, cx: &mut App) {
        self.bot_screens.menu = None;
        self.bot_screens.tasks.menu = false;
        self.bot_screens.threads.menu = false;
        self.bot_screens.wake_menu = None;
        self.bot_screens.list.update(cx, |l, cx| l.shut_menu(cx));
        self.bot_screens.soul.update(cx, |s, cx| s.shut_menu(cx));
        self.bot_screens.memory.update(cx, |m, cx| m.shut_menu(cx));
    }

    fn on_bot_list_event(&mut self, _: &Entity<BotList>, ev: &BotListEvent, window: &mut Window, cx: &mut Context<Self>) {
        let out = &self.outbox.local;
        match ev {
            BotListEvent::Search => self.open(Overlay::BotSearch, window, cx),
            BotListEvent::Select(bot) => self.open_bot(bot, window, cx),
            BotListEvent::New(folder) => self.open_new_bot_in(folder.clone(), window, cx),
            BotListEvent::Fold(folder) => {
                let folded = &mut self.store.bots.folded;
                if !folded.remove(folder) {
                    folded.insert(folder.clone());
                }
                self.store.save();
            }
            BotListEvent::Rename { folder, name } => _ = out.group_rename(folder, name),
            BotListEvent::DeleteFolder(folder) => _ = out.group_delete(folder),
            BotListEvent::Move { bot, to } => _ = out.group_move(bot, to.as_deref()),
            BotListEvent::NewFolder(bot) => {
                let before = self.agents.bots.groups.iter().map(|g| g.id.clone()).collect();
                out.group_create(&list::logic::free_folder_name(&self.agents.bots.groups), std::slice::from_ref(bot));
                self.bot_screens.folder_for = Some((bot.clone(), before));
            }
            BotListEvent::Settings(bot) => {
                self.open_bot(bot, window, cx);
                self.change_tab(Tab::Settings, cx);
            }
            BotListEvent::Pin(bot, pinned) => _ = out.bot_update(bot, &BotPatch { pinned: Some(*pinned), ..Default::default() }),
            BotListEvent::MarkUnread(bot) => {
                self.bot_screens.history.hold_unread(bot);
                out.bot_unread(bot);
            }
            BotListEvent::Stop(bot) => _ = out.bot_stop(bot),
            BotListEvent::Retry => self.wait_for_bots(cx),
            BotListEvent::Delete(bot) => self.ask_delete_bot(bot, window, cx),
        }
        cx.notify();
    }

    fn on_soul_event(&mut self, soul: &Entity<SoulView>, ev: &SoulEvent, _: &mut Window, cx: &mut Context<Self>) {
        let out = &self.outbox.local;
        match ev {
            SoulEvent::Read { bot, path } => {
                let request = out.bot_file_read(bot, path);
                soul.update(cx, |s, _| s.reading(&request));
            }
            SoulEvent::Write { bot, path, content, base } => {
                let request = out.bot_file_write(bot, path, content, base);
                soul.update(cx, |s, cx| s.writing(&request, content, cx));
            }
            SoulEvent::Patch { bot, patch } => {
                // pocketd opens the home chat of a bot it moves; asking too would race it.
                if patch.host.is_some() {
                    self.bot_screens.opened.insert(bot.clone());
                }
                self.save_bot_settings(bot, patch);
            }
            SoulEvent::Approve { bot, name, sha } => _ = out.bot_skill_approve(bot, name, sha),
            SoulEvent::Reject { bot, name } => _ = out.bot_skill_reject(bot, name),
            SoulEvent::Accept(draft) => _ = out.draft_accept(draft, serde_json::Value::Null),
            SoulEvent::Dismiss(draft) => _ = out.draft_dismiss(draft),
        }
        cx.notify();
    }

    /// Whether `ev` answers a request of the file the soul pages have open.
    pub(crate) fn soul_owns(&self, ev: &agents::Event, cx: &App) -> bool {
        let s = self.bot_screens.soul.read(cx);
        match ev {
            agents::Event::BotFile { request, .. } => s.owns(request),
            agents::Event::BotError(e) => s.owns(&e.request),
            _ => false,
        }
    }

    pub(crate) fn on_soul_reply(&mut self, ev: agents::Event, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            agents::Event::BotFile { request, file } => self.bot_screens.soul.update(cx, |s, cx| s.on_file(&request, &file, window, cx)),
            agents::Event::BotError(e) => self.bot_screens.soul.update(cx, |s, cx| s.on_error(&e, cx)),
            _ => {}
        }
        cx.notify();
    }

    /// pocketd answered a bots.v2 request: the New bot sheet takes its own; any other refusal is an error toast.
    pub(crate) fn on_bot_reply(&mut self, request: &str, error: Option<&BotError>, window: &mut Window, cx: &mut Context<Self>) {
        self.panel_reply(request, error.is_none(), window, cx);
        self.thread_created(request, error.is_none(), window, cx);
        if self.new_bot_reply(request, error, window, cx) {
            return;
        }
        if error.is_some() && self.bot_screens.pane.shelf.refused(request) {
            self.fail("Couldn\u{2019}t load the Library", cx);
            return cx.notify();
        }
        if self.bot_proof_reply(request, error.is_some(), cx) {
            if let Some(e) = error {
                self.fail(reply_message(e), cx);
            }
            cx.notify();
            return;
        }
        if let Some(name) = self.bot_screens.saving.remove(request)
            && error.is_none()
        {
            self.tell(format!("Saved to {name}\u{2019}s settings"), cx);
        }
        if let Some(e) = error {
            self.fail(reply_message(e), cx);
        }
        cx.notify();
    }

    /// A create was acked: the bot is selected, and moved into its folder, once `bot.list` holds it.
    pub(crate) fn await_created_bot(&mut self, submitted: crate::modals::new_bot::draft::Submitted, window: &mut Window, cx: &mut Context<Self>) {
        self.bot_screens.awaited = Some(submitted);
        self.on_bot_list(window, cx);
    }

    /// After each `bot.list` or `group.list` from this Mac: a bot just created is selected, a folder just made opens
    /// for renaming, and the bot shown settles.
    pub(crate) fn on_bot_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.outbox.hold_here(self.agents.bots.bots.iter().filter(|b| !b.home_agent_id.is_empty()).map(|b| b.home_agent_id.clone()).collect());
        self.settle_shown_bot(window, cx);
        self.welcome_bots(window, cx);
        if let Some((bot, before)) = self.bot_screens.folder_for.clone()
            && let Some(made) = self.agents.bots.groups.iter().find(|g| !before.contains(&g.id) && g.members.contains(&bot))
        {
            self.bot_screens.folder_for = None;
            let id = made.id.clone();
            self.bot_screens.list.update(cx, |l, cx| l.rename_folder(&id, window, cx));
        }
        let Some(made) = self.bot_screens.awaited.clone() else { return };
        let Some(id) = crate::modals::new_bot::draft::created(&self.agents.bots.bots, &made.name).map(|b| b.id.clone()) else { return };
        self.bot_screens.awaited = None;
        if let Some(folder) = made.folder {
            self.outbox.local.group_move(&id, Some(&folder));
        }
        self.open_bot(&id, window, cx);
        if self.screen != Screen::Bots {
            self.open_bots(window, cx);
        }
    }

    /// Called when pocketd's caps change: an older one keeps no bots.
    pub(crate) fn leave_unoffered_bots(&mut self) {
        if self.screen == Screen::Bots && !self.agents.bots_v2_offered() {
            self.screen = Screen::Sessions;
        }
        if !self.tasks_available() && self.bot_screens.tab == Tab::Tasks {
            self.bot_screens.tab = Tab::Chat;
        }
    }

    pub(crate) fn escape_bots(&mut self, cx: &mut Context<Self>) {
        if self.close_menus(cx) || self.escape_tasks(cx) {
            return;
        }
        if self.bot_screens.tab != Tab::Chat {
            self.change_tab(Tab::Chat, cx);
        } else if self.bot_screens.threads.view != crate::bot_chat::threads::View::Home {
            self.show_threads(crate::bot_chat::threads::View::Home, cx);
        } else {
            self.screen = Screen::Sessions;
            self.leave_tasks();
            cx.notify();
        }
    }
}

pub(crate) fn reply_message(e: &BotError) -> String {
    match e.code.as_str() {
        agents::bots::BOT_EXISTS => "A bot with that name already exists. Pick another name.".to_string(),
        agents::bots::UNKNOWN_BOT => "That bot is gone. It was deleted, maybe on another device.".to_string(),
        agents::bots::DRAFT_GONE => "That proposal is gone: it was accepted, dismissed or it expired.".to_string(),
        _ if e.message.trim().is_empty() => "Something went wrong. Try again.".to_string(),
        _ => e.message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::{LIST_WAIT, reply_message, should_welcome, waited_too_long};
    use agents::bots::{BOT_EXISTS, BotError};
    use std::time::Instant;

    #[test]
    fn the_welcome_waits_for_the_list_and_comes_once_while_only_the_main_bot_exists() {
        assert!(should_welcome(true, 1, false));
        assert!(!should_welcome(false, 0, false), "not while the list loads");
        assert!(!should_welcome(true, 2, false));
        assert!(!should_welcome(true, 1, true));
    }

    #[test]
    fn the_list_gives_up_on_pocketd_only_after_its_wait() {
        let start = Instant::now();
        assert!(!waited_too_long(None, start + LIST_WAIT));
        assert!(!waited_too_long(Some(start), start + LIST_WAIT / 2));
        assert!(waited_too_long(Some(start), start + LIST_WAIT));
    }

    #[test]
    fn a_refusal_reads_as_a_plain_line_and_pocketds_own_words_otherwise() {
        let refused = |code: &str, message: &str| BotError { code: code.into(), message: message.into(), ..Default::default() };
        assert_eq!(reply_message(&refused(BOT_EXISTS, "raw")), "A bot with that name already exists. Pick another name.");
        assert_eq!(reply_message(&refused("spawn_failed", "claude exited")), "claude exited");
        assert_eq!(reply_message(&refused("", " ")), "Something went wrong. Try again.");
    }
}
