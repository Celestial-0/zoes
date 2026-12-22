//! The sidebar header's machine filter: a pill naming what the sidebar lists, and the menu that changes it.

use crate::actions::FilterMachine;
use crate::desktop::Desktop;
use crate::machines::MachineFilter;
use crate::region;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

#[derive(PartialEq)]
pub(crate) struct MachineRow {
    pub(crate) choice: MachineFilter,
    pub(crate) glyph: &'static str,
    pub(crate) tint: Option<u32>,
    pub(crate) name: String,
    pub(crate) offline: bool,
    /// The shortcut that picks it, as the keymap has it now.
    pub(crate) keys: Option<String>,
}

#[derive(PartialEq)]
pub(crate) struct MachineFrame {
    pub(crate) current: MachineFilter,
    /// "All machines", then one row per machine.
    pub(crate) rows: Vec<MachineRow>,
}

pub(crate) enum MachineEvent {
    Open,
    Pick(MachineFilter),
    Manage,
}

impl EventEmitter<MachineEvent> for MachineMenu {}

pub(crate) struct MachineMenu {
    frame: Option<MachineFrame>,
    open: bool,
}

fn glyph(glyph: &'static str, tint: Option<u32>, size: f32) -> Div {
    div().flex().flex_none().child(icon(glyph, size, tint.map_or(TEXT_2.into(), |c| Hsla::from(rgb(c)))))
}

impl MachineMenu {
    pub(crate) fn new() -> Self {
        Self { frame: None, open: false }
    }

    pub(crate) fn set(&mut self, frame: MachineFrame, cx: &mut Context<Self>) {
        if self.frame.as_ref() != Some(&frame) {
            self.frame = Some(frame);
            region::notify_after_draw(cx);
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn open(&mut self, cx: &mut Context<Self>) {
        self.open = true;
        cx.notify();
    }

    pub(crate) fn shut(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.notify();
        }
    }

    fn pill(&self, f: &MachineFrame, cx: &mut Context<Self>) -> Stateful<Div> {
        let shown = f.rows.iter().find(|r| r.choice == f.current).or(f.rows.first());
        let (name, lead) = match (&f.current, shown) {
            (MachineFilter::All, _) | (_, None) => (i18n::t("All machines").to_string(), None),
            (_, Some(r)) => (r.name.clone(), Some(glyph(r.glyph, r.tint, 14.))),
        };
        let pill = div()
            .id("aside-machines")
            .h(px(28.))
            .px(px(7.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT)
            .when(self.open, |d| d.bg(FILL_2))
            .hover(|s| s.bg(FILL_2))
            .children(lead)
            .child(div().max_w(px(150.)).truncate().child(name))
            .child(icon("chevron-down", 11., TEXT_3));
        ui::popover_trigger(pill, self.open, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(MachineEvent::Open)))
    }

    fn menu(&self, f: &MachineFrame, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = |ix: usize, r: &MachineRow| {
            let choice = r.choice.clone();
            let lead = match &r.choice {
                MachineFilter::All => icon("layout-grid", 14., TEXT_2).into_any_element(),
                MachineFilter::Only(_) => glyph(r.glyph, r.tint, 14.).into_any_element(),
            };
            div()
                .id(("machine-row", ix))
                .h(px(32.))
                .px(px(10.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.5))
                .hover(|s| s.bg(FILL_2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .when(r.offline, |d| d.opacity(0.45))
                        .child(lead)
                        .child(div().min_w_0().truncate().child(r.name.clone())),
                )
                .children(r.keys.as_deref().map(ui::kbd))
                .child(div().w(px(14.)).flex().flex_none().justify_center().when(r.choice == f.current, |d| d.child(icon("check", 14., TEXT))))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MachineEvent::Pick(choice.clone()))))
        };
        let (all, machines) = f.rows.split_first().map_or((None, &[][..]), |(all, rest)| (Some(all), rest));
        let manage = ui::menu_row("machines-manage", "settings", "Manage machines\u{2026}", None)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(MachineEvent::Manage)));
        ui::pop(div().id("aside-machines-menu"))
            .min_w(px(250.))
            .p(px(6.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.shut(cx)))
            .children(all.map(|r| row(0, r)))
            .child(ui::menu_divider())
            .children(machines.iter().enumerate().map(|(i, r)| row(i + 1, r)))
            .child(ui::menu_divider())
            .child(manage)
    }
}

impl Render for MachineMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(f) = self.frame.as_ref() else { return div() };
        let pill = self.pill(f, cx);
        let open = self.open.then(|| ui::dropdown(32., ui::menu_in("aside-machines-menu-in", self.menu(f, cx))));
        div().relative().flex_none().child(pill).children(open)
    }
}

impl Desktop {
    pub(crate) fn machine_menu_set(&self, cx: &mut Context<Self>) {
        let current = self.machine_filter();
        let key = |n: usize| crate::settings::hint(&FilterMachine(n), cx);
        let mut rows = vec![MachineRow {
            choice: MachineFilter::All,
            glyph: "layout-grid",
            tint: None,
            name: i18n::t("All machines").into(),
            offline: false,
            keys: key(0),
        }];
        rows.extend(self.machine_order().into_iter().enumerate().map(|(i, space)| MachineRow {
            glyph: self.space_glyph(&space),
            tint: self.space_colour(&space),
            name: self.space_name(&space),
            offline: self.space_offline(&space),
            keys: (i < 9).then(|| key(i + 1)).flatten(),
            choice: MachineFilter::Only(space),
        }));
        self.sidebar.read(cx).machine_menu.clone().update(cx, |m, cx| m.set(MachineFrame { current, rows }, cx));
    }

    pub(crate) fn on_machine_menu_event(&mut self, _: &Entity<MachineMenu>, ev: &MachineEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            MachineEvent::Open => {
                self.close_menus(cx);
                self.sidebar.read(cx).machine_menu.clone().update(cx, |m, cx| m.open(cx));
            }
            MachineEvent::Pick(filter) => {
                self.sidebar.read(cx).machine_menu.clone().update(cx, |m, cx| m.shut(cx));
                self.set_machine_filter(filter.clone(), cx);
            }
            MachineEvent::Manage => {
                self.sidebar.read(cx).machine_menu.clone().update(cx, |m, cx| m.shut(cx));
                self.show_hosts(window, cx);
            }
        }
        cx.notify();
    }
}
