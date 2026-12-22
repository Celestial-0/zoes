//! The selected host's processes, htop-style: sortable, filtered, flat or as a tree, with only the visible rows built.

use super::size;
use crate::settings::Settings;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use hosts::stats::{Column, Line, ProcRow, hold, lines};
use i18n::{t, tf};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use theme::*;
use ui::nested_scroll::inner_wheel;

const ROW: f32 = 28.;
/// Rows shown before the list scrolls.
const SHOWN: usize = 12;
const INDENT: f32 = 14.;

/// Each column's header and width; `None` takes what's left.
const COLUMNS: [(Column, &str, Option<f32>); 6] = [
    (Column::Pid, "PID", Some(64.)),
    (Column::Process, "Process", None),
    (Column::User, "User", Some(96.)),
    (Column::Cpu, "CPU%", Some(96.)),
    (Column::Mem, "MEM%", Some(60.)),
    (Column::Rss, "RSS", Some(72.)),
];

fn cell(width: Option<f32>, right: bool) -> Div {
    let d = div().flex_none().flex().items_center().overflow_hidden();
    let d = match width {
        Some(w) => d.w(px(w)),
        None => d.flex_1().min_w_0(),
    };
    if right { d.justify_end() } else { d }
}

impl Settings {
    pub(in crate::settings) fn process_list(&self, frozen: bool, cx: &mut Context<Self>) -> Div {
        let m = &self.monitor;
        let rows: Arc<[ProcRow]> = m.watch.shown().map_or_else(Arc::default, |s| s.procs().clone());
        let query = m.filter.read(cx).value().to_string();
        let shown = lines(&rows, m.sort, &query, m.tree);
        let shown = match &m.watch.held {
            Some(held) => hold(&rows, shown, held),
            None => shown,
        };
        let count = rows.len();
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(t("Processes")))
            .child(div().text_size(px(12.)).text_color(TEXT_3).child(tf("{} processes \u{b7} CPU% is per core, like htop", &[&count.to_string()])));
        let tree = m.tree;
        let label = div().flex().items_center().gap(px(5.)).child(icon("metric-tree", 13., if tree { TEXT } else { TEXT_2 })).child(t("Tree"));
        let variant = if tree { ui::Variant::Secondary } else { ui::Variant::Ghost };
        let tree_toggle = crate::settings::machines::small("monitor-tree", variant, label).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.monitor.tree = !this.monitor.tree;
            cx.notify();
        }));
        let tools = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().child(crate::settings::machines::input(&m.filter, false, self.has_focus(&m.filter, cx))))
            .child(tree_toggle);
        let sort = m.sort;
        let header = div().h(px(28.)).px(px(16.)).flex().items_center().gap(px(10.)).border_b(px(0.5)).border_color(SEPARATOR).children(COLUMNS.iter().map(
            |&(column, label, width)| {
                let on = sort.column == column;
                let arrow = on.then_some(if sort.descending { " \u{2193}" } else { " \u{2191}" });
                let right = !matches!(column, Column::Process | Column::User);
                cell(width, right).child(
                    div()
                        .id(("monitor-col", column as usize))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(if on { TEXT } else { TEXT_3 })
                        .hover(|d| d.text_color(TEXT))
                        .child(format!("{}{}", t(label), arrow.unwrap_or_default()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.monitor.sort = this.monitor.sort.press(column);
                            this.monitor.watch.held = None;
                            cx.notify();
                        })),
                )
            },
        ));
        let n = shown.len();
        let data = Rc::new((rows, shown));
        let picked = m.watch.picked;
        let list = uniform_list(
            "monitor-procs",
            n,
            cx.processor(move |_, range: Range<usize>, _, cx| {
                let (rows, shown) = &*data;
                range.map(|i| process_row(&rows[shown[i].row], shown[i], picked, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&m.scroll)
        .on_scroll(inner_wheel(&m.scroll.0.borrow().base_handle, &m.wheel, &self.reach.wheeled))
        .h(px(ROW * n.clamp(1, SHOWN) as f32));
        let body =
            div().id("monitor-procs-body").relative().child(list).vertical_scrollbar(&m.scroll).on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.monitor.watch.held = hovered.then(|| this.held_order(cx));
            }));
        let empty = (n == 0).then(|| {
            let text = t(if count == 0 { "Loading processes\u{2026}" } else { "No process matches" });
            div().py(px(16.)).flex().justify_center().text_size(px(12.)).text_color(TEXT_3).child(text)
        });
        div()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .bg(SURFACE)
            .shadow(vec![ui::ring(SEPARATOR, 0.5), ui::shadow(rgba(0x00000009), 1., 2.)])
            .overflow_hidden()
            .when(frozen, |d| d.opacity(0.55))
            .child(div().p(px(16.)).pb(px(12.)).flex().flex_col().gap(px(10.)).child(head).child(tools))
            .child(header)
            .map(|d| match empty {
                Some(e) => d.child(e),
                None => d.child(body),
            })
    }

    fn held_order(&self, cx: &App) -> Vec<(u32, i64)> {
        let m = &self.monitor;
        let rows: &[ProcRow] = m.watch.shown().map_or(&[], |s| s.procs());
        let query = m.filter.read(cx).value().to_string();
        lines(rows, m.sort, &query, m.tree).iter().map(|l| (rows[l.row].pid, rows[l.row].start)).collect()
    }
}

fn process_row(r: &ProcRow, line: Line, picked: Option<(u32, i64)>, cx: &mut Context<Settings>) -> Stateful<Div> {
    let key = (r.pid, r.start);
    let on = picked == Some(key);
    let dim = if line.dim { TEXT_4 } else { TEXT };
    let guide = (line.depth > 0).then(|| {
        div()
            .flex_none()
            .w(px(INDENT * line.depth as f32))
            .h_full()
            .flex()
            .justify_end()
            .child(div().w(px(8.)).h(px(ROW / 2.)).border_l(px(1.)).border_b(px(1.)).border_color(SEPARATOR_STRONG).rounded_bl(px(4.)).mr(px(4.)))
    });
    let name = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .children(guide)
        .child(div().flex_none().text_color(dim).child(r.name.clone()))
        .child(div().truncate().text_color(TEXT_3).child(r.cmd.clone()));
    let bar_w = (r.cpu / 100.).clamp(0., 1.);
    let cpu = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().w(px(32.)).h(px(3.)).rounded(px(1.5)).bg(FILL_2).child(div().h_full().rounded(px(1.5)).w(relative(bar_w)).bg(TEXT_3)))
        .child(div().w(px(44.)).flex().justify_end().text_color(dim).child(format!("{:.1}", r.cpu)));
    let rss = size(r.rss);
    let (rss_value, rss_unit) = rss.split_once(' ').map_or((rss.clone(), String::new()), |(v, u)| (v.to_string(), u.to_string()));
    div()
        .id(("monitor-proc", r.pid as usize))
        .w_full()
        .h(px(ROW))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(10.))
        .border_b(px(0.5))
        .border_color(HAIRLINE)
        .text_size(px(12.))
        .cursor_pointer()
        .when(on, |d| d.bg(SELECTION))
        .when(!on, |d| d.hover(|d| d.bg(FILL_1)))
        .child(cell(Some(64.), true).text_color(TEXT_3).child(r.pid.to_string()))
        .child(cell(None, false).child(name))
        .child(cell(Some(96.), false).child(div().truncate().text_color(TEXT_2).child(r.user.clone())))
        .map(|d| {
            if r.restricted {
                let unknown = || div().text_color(TEXT_4).child("\u{2014}");
                return d
                    .child(cell(Some(96.), true).child(unknown()))
                    .child(cell(Some(60.), true).child(unknown()))
                    .child(cell(Some(72.), true).child(unknown()));
            }
            d.child(cell(Some(96.), true).child(cpu)).child(cell(Some(60.), true).text_color(dim).child(format!("{:.1}", r.mem))).child(
                cell(Some(72.), true)
                    .gap(px(3.))
                    .child(div().text_color(dim).child(rss_value))
                    .child(div().text_size(px(10.5)).text_color(TEXT_3).child(rss_unit)),
            )
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.monitor.watch.picked = Some(key);
            cx.notify();
        }))
}
