use super::CONTEXT;
use super::ask::{MenuItem, Sheet, menu_items};
use super::surface::{self, Surface, Typing};
use crate::actions::{Back, FocusAddress, Forward, PageEdit, Reload};
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;
use theme::*;
use ui::Variant;
use workspace::tree::PaneId;

pub(crate) struct Slot {
    view: Entity<BrowserPane>,
    _sub: Subscription,
}

struct Look {
    /// Whether an agent's glow lights the frame around the page.
    glow: bool,
    url: String,
    /// Whether the system browser would load the same page: not a host's, whose `localhost` it can't reach.
    external: bool,
    /// The Simulator's page draws its own bar.
    sim: bool,
    back: bool,
    forward: bool,
    loading: bool,
    picking: bool,
    can_pick: bool,
    /// Weak: the pane keeps its last look after the tab closes, and a page kept alive stays drawn over GPUI.
    page: Option<Weak<Surface>>,
    /// The page's picture, drawn in its place while it is parked, and its opacity.
    shot: Option<(Arc<RenderImage>, f32)>,
    focus: Option<FocusHandle>,
    /// An open menu or toasts, which a page under one must make room for.
    covers: Vec<Bounds<Pixels>>,
    /// Whether the page stays up under `covers`, its picture not on screen yet.
    swapping: bool,
    /// The radius of the page's bottom corners inside the page preview's rounded card, which differs from a pane's.
    #[cfg(all(target_os = "macos", not(feature = "cef")))]
    corner: Option<f32>,
    /// The page's question, numbered by its tab and its asks there, for the sheet over it.
    ask: Option<((u64, u64), Sheet)>,
    /// The page's right-click menu: where, in the page, and its rows.
    page_menu: Option<(Point<Pixels>, Vec<Option<MenuItem>>)>,
}

fn button(id: &'static str, glyph: impl IntoElement) -> Stateful<Div> {
    inert(id, glyph).cursor_pointer().hover(|s| s.bg(FILL_2)).active(|s| s.bg(FILL_3))
}

fn inert(id: &'static str, glyph: impl IntoElement) -> Stateful<Div> {
    div().id(id).group(id).size(px(24.)).flex().flex_none().items_center().justify_center().rounded(px(6.)).child(glyph)
}

fn lit(button: &'static str, name: &str) -> Svg {
    icon(name, 15., TEXT_2).group_hover(button, |s| s.text_color(TEXT))
}

fn reload_glyph(loading: bool, reduce_motion: bool) -> AnyElement {
    let glyph = lit("browser-reload", "reload");
    if !loading {
        return glyph.into_any_element();
    }
    let turn = Duration::from_millis(if reduce_motion { 2000 } else { 700 });
    glyph
        .with_animation("browser-loading", Animation::new(turn).repeat_synced().with_max_fps(30.), |i, t| {
            i.with_transformation(Transformation::rotate(percentage(t)))
        })
        .into_any_element()
}

#[derive(Clone, Copy)]
pub(crate) enum Nav {
    Back,
    Forward,
    Reload,
}

pub(crate) enum BrowserEvent {
    Browse(String),
    Pick,
    /// The sheet's OK (true) or Cancel, with what its field holds.
    Answer(bool, String),
    /// A row of the page's menu, or `None` as it shut.
    MenuPick(Option<MenuItem>),
}

/// One pane's browser tab: its toolbar and address bar over the page, which WebKit draws above GPUI, or which the app
/// draws itself ([`web::OFFSCREEN`]).
pub(crate) struct BrowserPane {
    address: Entity<InputState>,
    /// A `prompt`'s field in the sheet.
    field: Entity<InputState>,
    /// The question the sheet last showed, to set up the next one once.
    asked: (u64, u64),
    look: Option<Look>,
    typing: Typing,
    _subs: [Subscription; 2],
}

impl EventEmitter<BrowserEvent> for BrowserPane {}

impl BrowserPane {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter address"));
        let sub = cx.subscribe_in(&address, window, |_, address, ev: &InputEvent, _, cx| {
            let text = address.read(cx).value();
            if let InputEvent::PressEnter { secondary: false, .. } = ev
                && !text.trim().is_empty()
            {
                cx.emit(BrowserEvent::Browse(text.to_string()));
            }
        });
        let field = cx.new(|cx| InputState::new(window, cx));
        let enter = cx.subscribe_in(&field, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.answer(true, cx);
            }
        });
        Self { address, field, asked: (0, 0), look: None, typing: Typing::new(), _subs: [sub, enter] }
    }

    fn answer(&mut self, ok: bool, cx: &mut Context<Self>) {
        let text = self.field.read(cx).value().to_string();
        cx.emit(BrowserEvent::Answer(ok, text));
    }

    /// The page's question over it, holding the pointer and the keys until answered.
    fn sheet(&self, sheet: &Sheet, cx: &mut Context<Self>) -> Stateful<Div> {
        let ok =
            ui::large(ui::button("page-ask-ok", Variant::Primary, None, sheet.ok)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.answer(true, cx)));
        let cancel = sheet.cancel.map(|c| {
            ui::large(ui::button("page-ask-cancel", Variant::Secondary, None, c)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.answer(false, cx)))
        });
        let card = ui::sheet(div())
            .w(px(400.))
            .max_w(relative(0.9))
            .line_height(relative(1.45))
            .rounded(px(R_DIALOG))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(sheet.title.clone()))
                    .when(!sheet.message.is_empty(), |d| {
                        d.child(
                            div()
                                .id("page-ask-message")
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .text_size(px(13.))
                                .text_color(TEXT_BODY)
                                .child(sheet.message.clone()),
                        )
                    })
                    .when(sheet.field.is_some(), |d| {
                        d.child(
                            div()
                                .mt(px(4.))
                                .h(px(30.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .rounded(px(8.))
                                .bg(FILL_2)
                                .text_size(px(13.))
                                .child(Input::new(&self.field).appearance(false).p_0()),
                        )
                    }),
            )
            .child(div().px(px(16.)).py(px(12.)).flex().justify_end().gap(px(8.)).border_t_1().border_color(HAIRLINE).children(cancel).child(ok));
        div().id("page-ask").absolute().inset_0().occlude().bg(SCRIM).flex().items_start().justify_center().pt(px(56.)).child(card)
    }

    /// The page's right-click menu, hung where the click landed.
    fn page_menu(&self, at: Point<Pixels>, rows: &[Option<MenuItem>], cx: &mut Context<Self>) -> Div {
        let rows = rows.iter().enumerate().map(|(i, row)| match *row {
            None => ui::menu_divider().into_any_element(),
            Some(item) => div()
                .id(("page-menu-row", i))
                .h(px(30.))
                .px(px(10.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.5))
                .text_color(TEXT)
                .hover(|s| s.bg(FILL_2))
                .child(item.label())
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BrowserEvent::MenuPick(Some(item)))))
                .into_any_element(),
        });
        let menu = ui::pop(div().id("page-menu"))
            .w(px(220.))
            .p(px(6.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(BrowserEvent::MenuPick(None))))
            .children(rows);
        div().absolute().left(at.x).top(at.y).child(deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1))
    }

    pub(crate) fn focus_address(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |s, cx| {
            s.set_value(url, window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }

    fn page(&self) -> Option<Rc<Surface>> {
        self.look.as_ref()?.page.as_ref()?.upgrade()
    }
}

impl Render for BrowserPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.look.take() else { return div().flex_1() };
        let address = self.address.clone();
        if !address.focus_handle(cx).is_focused(window) && *address.read(cx).value() != *look.url {
            address.update(cx, |s, cx| s.set_value(look.url.clone(), window, cx));
        }
        let nav = |id: &'static str, name: &str, on: bool| {
            if on { button(id, lit(id, name)) } else { inert(id, icon(name, 15., TEXT_5)) }
        };
        let url = look.url.clone();
        let bar = div()
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(8.))
            .border_b_1()
            .border_color(SEPARATOR)
            .child(nav("browser-back", "back", look.back).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.back(&Back, window, cx))))
            .child(nav("browser-forward", "forward", look.forward).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.forward(&Forward, window, cx))))
            .child(
                button("browser-reload", reload_glyph(look.loading, cx.reduce_motion()))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.reload(&Reload, window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .mx(px(6.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(FILL_2)
                    .text_size(px(12.))
                    .text_color(TEXT_BODY)
                    .child(Input::new(&address).appearance(false).p_0().text_size(px(12.))),
            )
            .child(
                if look.picking { button("browser-pick", icon("pointer", 15., TEXT)).bg(FILL_3) } else { nav("browser-pick", "pointer", look.can_pick) }
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BrowserEvent::Pick))),
            )
            .when(look.external, |d| {
                d.child(button("browser-external", lit("browser-external", "external")).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    if !url.is_empty() {
                        cx.open_url(&url);
                    }
                })))
            });
        let (page, focus, covers) = (look.page.clone(), look.focus.clone(), look.covers.clone());
        #[cfg(all(target_os = "macos", not(feature = "cef")))]
        let corner = look.corner;
        let (shot, sim, glow, swapping) = (look.shot.clone(), look.sim, look.glow, look.swapping);
        let margin = if glow && !sim && !web::NATIVE_GLOW { super::halo::MARGIN } else { 0. };
        let tint = theme::accent().unwrap_or(web::GLOW);
        let halo = page.is_some().then(|| {
            let (page, covers) = (page.clone(), covers.clone());
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(page) = page.and_then(|p| p.upgrade()) else { return };
                    // The halo is drawn over GPUI, so it goes out under a menu or toast anywhere on the pane.
                    let pane = (glow && !covered(&covers, bounds)).then(|| {
                        let b = window.unzoomed(bounds);
                        web::Rect { x: b.origin.x.into(), y: b.origin.y.into(), width: b.size.width.into(), height: b.size.height.into() }
                    });
                    page.set_accent(tint);
                    page.halo(pane);
                },
            )
            .absolute()
            .size_full()
        });
        let (ask, page_menu) = (look.ask.clone(), look.page_menu.clone());
        // While the page asks, the sheet holds the keys; a page holding them would take its Enter.
        let focused = look.focus.is_some() && ask.is_none();
        if let Some((n, sheet)) = &ask
            && self.asked != *n
        {
            self.asked = *n;
            match &sheet.field {
                Some(text) => self.field.update(cx, |f, cx| {
                    f.set_value(text.clone(), window, cx);
                    f.focus(window, cx);
                    f.select_all(window, cx);
                }),
                None => {
                    if let Some(focus) = &focus {
                        window.focus(focus, cx);
                    }
                }
            }
        }
        self.look = Some(look);
        let keys = (web::OFFSCREEN && ask.is_none()).then(|| (page.clone(), focus.clone()));
        let place = match page {
            Some(page) if web::OFFSCREEN => {
                let (entity, held, focus) = (cx.entity(), page.clone(), focus.filter(|_| focused));
                surface::canvas(page, focus.clone(), move |bounds, window, cx| {
                    let Some(page) = held.upgrade() else { return };
                    match focus.filter(|f| f.is_focused(window)) {
                        Some(focus) => {
                            page.take_keys();
                            window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                        }
                        None => page.give_keys(),
                    }
                })
                .into_any_element()
            }
            _ if web::OFFSCREEN => div().into_any_element(),
            page => canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let under = covered(&covers, bounds);
                    let bounds = window.unzoomed(bounds);
                    let rect =
                        web::Rect { x: bounds.origin.x.into(), y: bounds.origin.y.into(), width: bounds.size.width.into(), height: bounds.size.height.into() };
                    let Some(page) = page.and_then(|p| p.upgrade()) else { return };
                    if under && !swapping {
                        return page.park();
                    }
                    #[cfg(all(target_os = "macos", not(feature = "cef")))]
                    page.round_bottom(corner.map_or(web::PAGE_RADIUS, |c| c * window.zoom()));
                    if under {
                        page.lend_keys();
                    }
                    let back = page.place(rect) | (!swapping && page.keys_lent());
                    if back && focused && focus.as_ref().is_some_and(|f| f.is_focused(window)) {
                        page.take_keys();
                    }
                },
            )
            .absolute()
            .size_full()
            .into_any_element(),
        };
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .key_context(CONTEXT)
            .when_some(self.look.as_ref().and_then(|l| l.focus.clone()), |d, focus| d.track_focus(&focus))
            .on_action(cx.listener(Self::focus))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::forward))
            .on_action(cx.listener(Self::page_edit))
            .when_some(keys, |d, (page, focus): (Option<Weak<Surface>>, Option<FocusHandle>)| {
                // Keys the keymap leaves go to a page the app draws, while it holds them.
                let (Some(page), Some(focus)) = (page, focus) else { return d };
                let (up_page, up_focus) = (page.clone(), focus.clone());
                d.on_key_down(move |e: &KeyDownEvent, window, _| {
                    if focus.is_focused(window) {
                        surface::key(&page, surface::key_down(e));
                    }
                })
                .on_key_up(move |e: &KeyUpEvent, window, _| {
                    if up_focus.is_focused(window) {
                        surface::key(&up_page, surface::key_up(e));
                    }
                })
            })
            // On the pane, which holds the keys unless the prompt's field does.
            .when(ask.is_some(), |d| {
                d.on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| match e.keystroke.key.as_str() {
                    "escape" => {
                        this.answer(false, cx);
                        cx.stop_propagation();
                    }
                    "enter" => {
                        this.answer(true, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }))
            })
            .when(page_menu.is_some(), |d| {
                d.on_key_down(cx.listener(|_, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        cx.emit(BrowserEvent::MenuPick(None));
                        cx.stop_propagation();
                    }
                }))
            })
            .when(!sim, |d| d.child(bar))
            .child(
                div().flex_1().min_h_0().relative().when(glow && !web::NATIVE_GLOW, |d| d.child(super::halo::halo(tint))).child(
                    div()
                        .absolute()
                        .top(px(margin))
                        .left(px(margin))
                        .right(px(margin))
                        .bottom(px(margin))
                        .child(place)
                        .when_some(shot, |d, (shot, opacity)| {
                            d.child(img(shot).absolute().inset_0().size_full().rounded(px(web::PAGE_RADIUS)).opacity(opacity))
                        })
                        .when_some(page_menu.filter(|_| ask.is_none()), |d, (at, rows)| d.child(self.page_menu(at, &rows, cx)))
                        .when_some(ask, |d, (_, sheet)| d.child(self.sheet(&sheet, cx))),
                ),
            )
            .children(halo)
    }
}

impl BrowserPane {
    fn focus(&mut self, _: &FocusAddress, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.look.as_ref().map(|l| l.url.clone()) else { return };
        if let Some(page) = self.page() {
            page.give_keys();
        }
        self.focus_address(url, window, cx);
    }

    fn reload(&mut self, _: &Reload, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.page() {
            #[cfg(all(target_os = "macos", not(feature = "cef")))]
            if let Some(url) = page.preview_retry_url() {
                return cx.emit(BrowserEvent::Browse(url));
            }
            page.reload();
        } else if let Some(look) = &self.look
            && !look.url.is_empty()
        {
            cx.emit(BrowserEvent::Browse(look.url.clone()));
        }
    }

    fn back(&mut self, _: &Back, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.page() {
            page.back();
        }
    }

    fn forward(&mut self, _: &Forward, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.page() {
            page.forward();
        }
    }

    fn page_edit(&mut self, edit: &PageEdit, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.page() {
            paste_or_edit(&page, edit.0, cx);
        }
    }
}

/// `edit` in the page. A page the app draws pastes the app's clipboard, typed in: Chromium's own isn't the system's.
pub(crate) fn paste_or_edit(page: &Surface, edit: web::Edit, cx: &App) {
    if !(web::OFFSCREEN && edit == web::Edit::Paste) {
        return page.edit(edit);
    }
    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| !t.is_empty()) {
        page.send(web::Input::Paste(text));
    }
}

/// The window's text input, for a page the app draws while it holds the keys.
impl EntityInputHandler for BrowserPane {
    fn text_for_range(&mut self, _: std::ops::Range<usize>, _: &mut Option<std::ops::Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        self.typing.marked_range()
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.typing.unmark();
    }

    fn replace_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: &mut Window, _: &mut Context<Self>) {
        let page = self.page();
        self.typing.text(page, text);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let page = self.page();
        self.typing.compose(page, text);
    }

    fn bounds_for_range(&mut self, _: std::ops::Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl Desktop {
    pub(crate) fn browser_view(&mut self, pane: PaneId, id: u64, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if !self.browsers.tabs.contains_key(&id) {
            return div().flex_1();
        }
        let view = self.browser_entity(pane, window, cx);
        let focus = (pane == self.focused_pane(cx)).then(|| self.browsers.focus.clone());
        let covers = if web::OFFSCREEN {
            Vec::new()
        } else {
            let menu = (self.overlay == Some(Overlay::More)).then(|| self.panels.read(cx).more.read(cx).frame());
            menu.into_iter().chain(self.toasts.read(cx).covering().iter().copied()).collect()
        };
        let look = self.look(id, focus, covers, false, cx);
        view.update(cx, |p, _| p.look = look);
        div().flex_1().min_h_0().flex().flex_col().child(view)
    }

    /// The page preview's page, without the address bar: it shows one file, and holds the keys.
    pub(crate) fn preview_pane_view(&mut self, id: u64, cx: &mut Context<Self>) -> Option<Div> {
        let view = self.browsers.preview.pane.as_ref()?.view.clone();
        let look = self.look(id, Some(self.browsers.focus.clone()), Vec::new(), true, cx)?;
        view.update(cx, |p, _| p.look = Some(look));
        Some(div().flex_1().min_h_0().flex().flex_col().child(view))
    }

    /// Steps the preview's page as a browser bar would.
    pub(crate) fn preview_nav(&mut self, nav: Nav, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.browsers.preview.pane.as_ref().map(|s| s.view.clone()) else { return };
        view.update(cx, |p, cx| match nav {
            Nav::Back => p.back(&Back, window, cx),
            Nav::Forward => p.forward(&Forward, window, cx),
            Nav::Reload => p.reload(&Reload, window, cx),
        });
    }

    /// Builds the page preview's view once, its events going to the preview's tab.
    pub(crate) fn preview_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.browsers.preview.pane.is_some() {
            return;
        }
        let view = cx.new(|cx| BrowserPane::new(window, cx));
        let sub = cx.subscribe_in(&view, window, |this, _, ev, window, cx| {
            if let Some(id) = this.browsers.preview.tab {
                this.on_browser_event(id, ev, window, cx);
            }
        });
        self.browsers.preview.pane = Some(Slot { view, _sub: sub });
    }

    /// What tab `id`'s view draws; `bare` drops the address bar.
    fn look(&self, id: u64, focus: Option<FocusHandle>, covers: Vec<Bounds<Pixels>>, bare: bool, cx: &mut Context<Self>) -> Option<Look> {
        let b = self.browsers.tabs.get(&id)?;
        if let Some(page) = &b.page {
            page.set_marks(&self.pick_marks(b, cx));
            // A page an agent wrote, and any tab it opened, mustn't save files unasked.
            page.set_downloads(!bare && !b.private);
        }
        Some(Look {
            glow: !bare && b.glowing(),
            url: b.url.clone(),
            external: b.reach.is_none(),
            sim: b.sim || bare,
            back: b.page.as_ref().is_some_and(|p| p.can_go_back()),
            forward: b.page.as_ref().is_some_and(|p| p.can_go_forward()),
            loading: b.loading,
            picking: b.picking,
            can_pick: b.page.is_some(),
            page: b.page.as_ref().filter(|_| self.browsers.shown.contains(&id)).map(Rc::downgrade),
            // Faded under a held tab, to show the page is in motion; whole under a menu or sheet.
            shot: b.shot.clone().map(|s| (s, if self.panels.read(cx).holding() { 0.6 } else { 1. })),
            focus,
            covers,
            swapping: b.swap.pending(),
            #[cfg(all(target_os = "macos", not(feature = "cef")))]
            corner: bare.then_some(crate::page_preview::CORNER),
            ask: b.asking.as_ref().map(|a| ((id, b.asked), a.sheet(&b.url))),
            page_menu: b.menu.as_ref().map(|m| {
                let rows = menu_items(m, b.page.as_ref().is_some_and(|p| p.can_go_back()), b.page.as_ref().is_some_and(|p| p.can_go_forward()));
                (point(px(m.x), px(m.y)), rows)
            }),
        })
    }

    pub(crate) fn browser_entity(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) -> Entity<BrowserPane> {
        if let Some(slot) = self.browsers.panes.get(&pane) {
            return slot.view.clone();
        }
        let view = cx.new(|cx| BrowserPane::new(window, cx));
        let sub = cx.subscribe_in(&view, window, move |this, _, ev, window, cx| this.on_browser_pane(pane, ev, window, cx));
        self.browsers.panes.insert(pane, Slot { view: view.clone(), _sub: sub });
        view
    }

    fn on_browser_pane(&mut self, pane: PaneId, ev: &BrowserEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.web_tab(pane, cx) {
            self.on_browser_event(id, ev, window, cx);
        }
    }

    fn on_browser_event(&mut self, id: u64, ev: &BrowserEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            BrowserEvent::Browse(text) => {
                let url = web::resolve(text, self.store.browser.search_url());
                if let Some(b) = self.browsers.tabs.get_mut(&id) {
                    b.user_goes(&url);
                }
                self.browse(id, url, window, cx)
            }
            BrowserEvent::Pick => self.toggle_pick(id, window, cx),
            BrowserEvent::Answer(ok, text) => self.answer_page(id, *ok, text.clone(), window, cx),
            BrowserEvent::MenuPick(item) => self.page_menu_pick(id, *item, window, cx),
        }
    }
}

/// Whether a page drawn at `page` sits under any of `covers`, and so must park.
fn covered(covers: &[Bounds<Pixels>], page: Bounds<Pixels>) -> bool {
    covers.iter().any(|c| c.intersects(&page))
}

#[cfg(test)]
mod tests {
    use super::covered;
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn a_page_parks_under_a_toast_and_stays_beside_one() {
        let page = Bounds::new(point(px(900.), px(120.)), size(px(1300.), px(1500.)));
        let toast = Bounds::new(point(px(1880.), px(56.)), size(px(300.), px(80.)));
        let menu = Bounds::new(point(px(100.), px(40.)), size(px(230.), px(76.)));
        assert!(covered(&[menu, toast], page), "a toast over the page's corner");
        let beside = Bounds::new(point(px(500.), px(56.)), size(px(300.), px(80.)));
        assert!(!covered(&[menu, beside], page), "a menu and a toast over another pane");
        assert!(!covered(&[], page));
    }
}
