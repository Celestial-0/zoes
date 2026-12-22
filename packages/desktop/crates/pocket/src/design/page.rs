use super::Saves;
use super::{Design, DesignEvent};
use crate::desktop::chrome::{self, Overlay, Screen};
use crate::desktop::{Desktop, caption};
use agents::design::{Code, Done, Pending};
use gpui_kit::*;
use std::collections::HashMap;
use theme::*;

impl Render for Design {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().relative().flex_1().min_w_0().min_h_0().flex().flex_col();
        if let Some(state) = self.state_in_place_of_library(cx) {
            return page.child(state);
        }
        let body = if self.view.cards.is_empty() { self.nothing_to_show(self.view.empty, cx).into_any_element() } else { self.design_grid(cx) };
        page.children(self.stale_banner(cx))
            .children(self.filter_chips(cx))
            .child(self.folder_strip(window, cx))
            .child(self.results_header(cx))
            .child(body)
            .children(self.bulk_bar(cx))
    }
}

impl Desktop {
    /// Opens the library; `projects` scopes it to those, `None` shows every design. Coming back from the preview keeps what was open.
    pub(crate) fn open_design(&mut self, projects: Option<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.design_offered() {
            return;
        }
        self.close_menus(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        self.screen = Screen::Design;
        self.browsers.design.update(cx, |d, cx| d.scope_to(projects, window, cx));
        self.agents.design.refresh();
        self.design_pump(window, cx);
        window.focus(&self.root, cx);
        cx.notify();
    }

    /// Back to the library as it was left: its folder, filters and search kept.
    pub(crate) fn resume_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.design_offered() {
            return;
        }
        self.close_menus(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        self.screen = Screen::Design;
        self.agents.design.refresh();
        self.design_pump(window, cx);
        window.focus(&self.root, cx);
        cx.notify();
    }

    /// The rail's button on the page: shows every design again if it was narrowed, else goes back to the sessions.
    pub(crate) fn toggle_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.browsers.design.read(cx).narrowed() {
            return self.browsers.design.update(cx, |d, cx| d.scope_to(None, window, cx));
        }
        self.go_to_screen(Screen::Sessions, window, cx);
    }

    pub(crate) fn leave_unoffered_design(&mut self) {
        if self.screen == Screen::Design && !self.agents.design_offered() {
            self.screen = Screen::Sessions;
        }
    }

    /// The registry's name for each project of this Mac, by the id the library's designs name it by.
    pub(super) fn design_names(&self) -> HashMap<String, String> {
        self.store.ids.iter().filter(|(path, _)| hosts::split(path).0.is_none()).map(|(path, id)| (id.clone(), self.repo_name(path))).collect()
    }

    pub(crate) fn design_page(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        self.drive_thumbs(cx);
        let names = self.design_names();
        let size = window.viewport_size();
        let width = page_width(size.width.as_f32() - self.lead_width(cx), chrome::framed());
        let design = self.browsers.design.clone();
        let (crumb, right, dialog) = design.update(cx, |d, cx| {
            d.sync(&self.agents.design, &names);
            d.width = width;
            d.now_ms = crate::util::now_ms();
            let (crumb, right) = d.bar(cx);
            (crumb, right, d.dialog_view(size, cx))
        });
        let bar = self.detail_bar(crumb, right, cx).h(px(48.)).border_color(HAIRLINE);
        let palette = (self.overlay == Some(Overlay::Palette)).then(|| {
            div()
                .absolute()
                .inset_0()
                .child(ui::scrim("design-command-scrim").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx))))
                .child(self.palette_view(cx))
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(CANVAS)
            .child(bar)
            .child(design)
            .children(dialog)
            .children(palette)
            .children(caption::corner())
    }

    pub(crate) fn escape_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.browsers.design.update(cx, |d, cx| d.escape(window, cx)) {
            self.go_to_screen(Screen::Sessions, window, cx);
        }
    }

    /// `/` goes to the search field and `F` opens the project filter, from anywhere on the page that isn't a text field.
    pub(crate) fn design_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.screen != Screen::Design
            || self.overlay.is_some()
            || key.modifiers.modified()
            || !matches!(key.key.as_str(), "/" | "f")
            || !self.root.is_focused(window)
        {
            return false;
        }
        if self.browsers.design.read(cx).is_modal_open() {
            return false;
        }
        let filter = key.key == "f";
        self.browsers.design.update(cx, |d, cx| if filter { d.open_filter(cx) } else { d.focus_search(window, cx) });
        true
    }

    pub(crate) fn on_design_event(&mut self, _: &Entity<Design>, ev: &DesignEvent, window: &mut Window, cx: &mut Context<Self>) {
        let catalog = &mut self.agents.design;
        let ask = match ev {
            DesignEvent::Leave => return self.go_to_screen(Screen::Sessions, window, cx),
            DesignEvent::FocusRoot => return window.focus(&self.root, cx),
            DesignEvent::Refresh => return self.refresh_design(window, cx),
            DesignEvent::Pictures => return self.drive_thumbs(cx),
            DesignEvent::Open(id) => return self.open_design_tab(id, window, cx),
            DesignEvent::CreateFolder { name, designs } => catalog.create_folder(&agents::design::new_id(), name, designs.clone()),
            DesignEvent::RenameFolder { id, name } => catalog.rename_folder(id, name),
            DesignEvent::DeleteFolder(id) => catalog.delete_folder(id),
            DesignEvent::Move { designs, folder } => catalog.move_designs(designs.clone(), folder.as_deref()),
        };
        match ask {
            Some(ask) => self.outbox.local.design(&ask),
            None => self.browsers.design.update(cx, |d, cx| d.said("Offline. Nothing was changed.", cx)),
        }
    }

    /// The chat's page card asked to keep the page its call rendered.
    pub(crate) fn save_design_page(&mut self, agent: &str, call: &str, cx: &mut Context<Self>) {
        if !self.agents.design_offered() || !cx.default_global::<Saves>().begin(agent, call) {
            return;
        }
        match self.agents.design.import(agent, call) {
            Some(ask) => self.outbox.local.design(&ask),
            None => cx.default_global::<Saves>().finish(agent, call, Err("Zoes is offline.".to_string())),
        }
        self.chats.views.values().for_each(|v| v.update(cx, |_, cx| cx.notify()));
    }

    fn page_saved(&mut self, agent: &str, call: &str, outcome: Result<String, String>, cx: &mut Context<Self>) {
        cx.default_global::<Saves>().finish(agent, call, outcome);
        self.chats.views.values().for_each(|v| v.update(cx, |_, cx| cx.notify()));
    }

    /// Opens a saved design beside the chat once its document is read, whatever page is up.
    pub(crate) fn open_saved_design(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(ask) = self.agents.design.get(id) else {
            return self.browsers.design.update(cx, |d, cx| d.said("Offline. The design can't be opened.", cx));
        };
        self.browsers.design.update(cx, |d, _| d.opening = Some(id.to_string()));
        self.outbox.local.design(&ask);
    }

    fn refresh_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agents.design.refresh();
        self.design_pump(window, cx);
    }

    /// Sends what the catalog wants sent and hands the page what came back; run after every event of this Mac's pocketd that touched it.
    pub(crate) fn design_pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asks = self.agents.design.take_asks();
        for ask in &asks {
            self.outbox.local.design(ask);
        }
        let offered = self.agents.design_offered();
        if cx.default_global::<Saves>().offered() != offered {
            cx.default_global::<Saves>().offer(offered);
            self.chats.views.values().for_each(|v| v.update(cx, |_, cx| cx.notify()));
        }
        let online = self.agents.design.online();
        let design = self.browsers.design.clone();
        if design.read(cx).link_seen != online {
            design.update(cx, |d, _| d.link_seen = online);
            self.design_link(online, cx);
        }
        let names = self.design_names();
        let catalog = &self.agents.design;
        design.update(cx, |d, cx| {
            d.thumbs.connection(catalog.generation());
            if d.sync(catalog, &names) {
                cx.notify();
            }
        });
        for done in self.agents.design.take_done() {
            self.design_done(done, window, cx);
        }
        self.design_agent_pump(window, cx);
        cx.notify();
    }

    fn design_done(&mut self, done: Done, window: &mut Window, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        match done {
            Done::Listed => self.design_catch_up(cx),
            Done::ListFailed(message) => design.update(cx, |d, cx| d.said(message, cx)),
            Done::Document { request, design: record, bytes } => self.design_document(&request, record, bytes, window, cx),
            Done::DocumentFailed { request, design_id, code, message } => {
                let why = refusal(code, &message, "open");
                let editor = design.read(cx).editor_of(&design_id).and_then(|s| design.read(cx).editors.get(&s).cloned());
                if let Some(editor) = editor {
                    editor.update(cx, |e, cx| e.read_failed(&request, why.clone(), cx));
                }
                design.update(cx, |d, cx| {
                    d.thumbs.unread(&design_id);
                    if d.opening.as_deref() == Some(design_id.as_str()) {
                        d.opening = None;
                    }
                    d.said(why, cx)
                });
            }
            Done::Acked { pending: pending @ Pending::Save { .. }, acked } => {
                self.design_saved(&pending, Ok(acked.content_rev.unwrap_or(0)), cx);
            }
            Done::Refused { pending: pending @ Pending::Save { .. }, code, message } => {
                self.design_saved(&pending, Err((code, refusal_text(code, &message))), cx);
            }
            Done::Unknown(pending @ Pending::Save { .. }) => self.design_save_lost(&pending, cx),
            Done::Acked { pending: Pending::Import { agent_id, call_id }, acked } => {
                self.page_saved(&agent_id, &call_id, acked.design_id.ok_or_else(|| "Zoes sent no design for it.".to_string()), cx)
            }
            Done::Refused { pending: Pending::Import { agent_id, call_id }, code, message } => {
                self.page_saved(&agent_id, &call_id, Err(refusal(code, &message, "save the page")), cx)
            }
            Done::Unknown(Pending::Import { agent_id, call_id }) => {
                self.page_saved(&agent_id, &call_id, Err("The connection dropped while saving. Try again.".to_string()), cx)
            }
            Done::Unknown(Pending::Bind { .. }) => {}
            Done::Acked { pending: pending @ Pending::Bind { .. }, .. } => self.design_bound(&pending, None, cx),
            Done::Refused { pending: pending @ Pending::Bind { .. }, code, message } => {
                self.design_bound(&pending, Some(refusal(code, &message, verb(&pending))), cx)
            }
            Done::Acked { pending, .. } => design.update(cx, |d, cx| {
                d.moved(cx);
                d.said(acked(&pending), cx)
            }),
            Done::Refused { pending, code, message } => design.update(cx, |d, cx| {
                if code == Code::Conflict {
                    d.close_all();
                }
                d.said(refusal(code, &message, verb(&pending)), cx)
            }),
            Done::Changed { design_id, content_rev } => self.design_content_changed(&design_id, content_rev, cx),
            Done::Unknown(pending) => {
                design.update(cx, |d, cx| d.said(format!("The connection dropped while {}. Check the library before trying again.", verb(&pending)), cx))
            }
        }
    }
}

fn page_width(room: f32, framed: bool) -> f32 {
    if framed { room - 2. * (crate::desktop::chrome::INSET + 1.) } else { room }
}

/// What a refused save says on the pane, which keeps the draft.
fn refusal_text(code: Code, message: &str) -> String {
    match code {
        Code::NotFound => "This design is gone from the library.".to_string(),
        Code::NoProject => "This design's project isn't in Zoes any more, so it can't be changed.".to_string(),
        _ => message.to_string(),
    }
}

fn verb(pending: &Pending) -> &'static str {
    match pending {
        Pending::List { .. } | Pending::Get { .. } => "open",
        Pending::Import { .. } => "save the page",
        Pending::Save { .. } => "save",
        Pending::FolderCreate { .. } => "create the folder",
        Pending::FolderRename { .. } => "rename the folder",
        Pending::FolderDelete { .. } => "delete the folder",
        Pending::Move { .. } => "move",
        Pending::Bind { .. } => "use the design with the chat",
    }
}

fn acked(pending: &Pending) -> String {
    match pending {
        Pending::FolderCreate { name, design_ids, .. } if !design_ids.is_empty() => format!("Created {name} and moved {} in", count(design_ids.len())),
        Pending::FolderCreate { name, .. } => format!("Created {name}"),
        Pending::FolderRename { name, .. } => format!("Renamed to {name}"),
        Pending::FolderDelete { .. } => "Folder deleted. Its designs are in Unfiled".to_string(),
        Pending::Move { design_ids, .. } => format!("Moved {}", count(design_ids.len())),
        Pending::Save { .. } => "Saved".to_string(),
        Pending::Import { .. } => "Saved to Designs".to_string(),
        Pending::List { .. } | Pending::Get { .. } | Pending::Bind { .. } => String::new(),
    }
}

fn count(n: usize) -> String {
    if n == 1 { "1 design".to_string() } else { format!("{n} designs") }
}

/// What a refusal says, in the user's words rather than pocketd's code.
fn refusal(code: Code, message: &str, doing: &str) -> String {
    match code {
        Code::Conflict => "The library changed while you were working. Review it and try again.".to_string(),
        Code::NotFound => format!("Couldn't {doing}: that design or folder is gone."),
        Code::TooLarge => "That page is too large to keep as a design.".to_string(),
        Code::NoProject => "That chat's project isn't in Zoes any more, so its page can't be saved.".to_string(),
        Code::NoPage => "That page can't be saved: Zoes found no page for that call.".to_string(),
        Code::Forbidden => "That design belongs to another project, so the chat can't use it.".to_string(),
        Code::Invalid | Code::Other => format!("Couldn't {doing}: {message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{acked, page_width, refusal};
    use agents::design::{Code, Pending};

    #[test]
    fn a_framed_library_gives_up_18_px_and_a_bare_one_fills_the_room() {
        assert_eq!(page_width(872., true), 854.);
        assert_eq!(page_width(872., false), 872.);
    }

    #[test]
    fn a_conflict_says_the_library_moved_and_a_missing_design_names_what_was_attempted() {
        assert!(refusal(Code::Conflict, "version", "move").starts_with("The library changed"));
        assert_eq!(refusal(Code::NotFound, "", "rename the folder"), "Couldn't rename the folder: that design or folder is gone.");
    }

    #[test]
    fn a_refusal_without_a_known_code_passes_pocketds_words_on() {
        assert_eq!(refusal(Code::Other, "disk full", "save"), "Couldn't save: disk full");
    }

    #[test]
    fn a_folder_made_with_designs_says_how_many_went_in() {
        let pending = Pending::FolderCreate { create_id: "c".into(), name: "Summer".into(), design_ids: vec!["a".into(), "b".into()] };
        assert_eq!(acked(&pending), "Created Summer and moved 2 designs in");
        let single = Pending::FolderCreate { create_id: "c".into(), name: "Summer".into(), design_ids: vec!["a".into()] };
        assert_eq!(acked(&single), "Created Summer and moved 1 design in");
    }
}
