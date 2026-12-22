//! The selected host's header, metric cards and breakdowns.

use super::chart::{bars, donut, top};
use super::{
    HostFacts, Kind, TOO_OLD, ago, battery_state, columns, disk_caption, duration, gb, live_line, mean_peak, measured, memory_types, power, rate, size,
    size_apart,
};
use crate::settings::Settings;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use hosts::stats::{Battery, ByApp, Gpu, Level, Pressure, Sample, Series, Slice, Stats};
use i18n::{t, tf};
use theme::*;

pub(super) const BLUE: Token = Token::new(0x2f72dcff, 0x3e8ef7ff);
/// Told from blue under protanopia, where violet isn't, and apart from the warning amber.
pub(super) const ORANGE: Token = Token::new(0xb8642cff, 0xd4864aff);
const VIOLET: Token = Token::new(0x8250dfff, 0xa371f7ff);
const PINK: Token = Token::new(0xc2298aff, 0xe93d82ff);
const TEAL: Token = Token::new(0x008573ff, 0x12a594ff);

#[derive(Clone, Copy)]
struct Metric {
    accent: Token,
    glyph: &'static str,
    title: &'static str,
}

const CPU: Metric = Metric { accent: BLUE, glyph: "metric-cpu", title: "CPU" };
const MEMORY: Metric = Metric { accent: VIOLET, glyph: "metric-memory", title: "Memory" };
const GPU: Metric = Metric { accent: PINK, glyph: "metric-layers", title: "GPU" };
const DISK: Metric = Metric { accent: ORANGE, glyph: "metric-disk", title: "Disk" };
const NETWORK: Metric = Metric { accent: TEAL, glyph: "metric-globe", title: "Network" };
const BATTERY: Metric = Metric { accent: SUCCESS, glyph: "metric-battery", title: "Battery" };
const MEMORY_BY_TYPE: Metric = Metric { accent: BLUE, glyph: "metric-memory", title: "Memory by Type" };
const MEMORY_BY_APP: Metric = Metric { accent: VIOLET, glyph: "metric-grid", title: "Memory by App" };
const POWER_BY_APP: Metric = Metric { accent: SUCCESS, glyph: "metric-bolt", title: "Power by App" };

/// Memory by Type's colours for the parts in use, in the order the OS lists them.
const PARTS: [Token; 3] = [BLUE, ORANGE, TEAL];

pub(super) fn level_color(level: Level, normal: Token) -> Token {
    match level {
        Level::Normal => normal,
        Level::Busy => WAITING_TEXT,
        Level::Critical => FAILED_TEXT,
    }
}

/// Drawn like Automations' starter cards: a neutral tile holding the coloured glyph, the title, and under it the
/// caption in the card's colour, which past its threshold takes a dot and the warning colour.
fn card(m: Metric, caption: Option<(String, Level)>, body: Vec<AnyElement>) -> Div {
    let level = caption.as_ref().map_or(Level::Normal, |c| c.1);
    let edge = match level {
        Level::Normal => Hsla::transparent_black(),
        Level::Busy => Hsla::from(WAITING_DOT).opacity(0.45),
        Level::Critical => Hsla::from(FAILED).opacity(0.5),
    };
    let tile = div().size(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(9.)).bg(FILL_3).child(icon(m.glyph, 16., m.accent));
    let caption = caption.map(|(text, level)| {
        let warning = (level > Level::Normal).then(|| ui::dot(6., if level == Level::Busy { WAITING_DOT } else { FAILED }));
        div()
            .mt(px(1.))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(level_color(level, m.accent))
            .children(warning)
            .child(div().truncate().child(t(&text).to_string()))
    });
    let head = div().flex().items_center().gap(px(11.)).child(tile).child(
        div().min_w_0().child(div().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(t(m.title))).children(caption),
    );
    div()
        .flex_1()
        .min_w_0()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .line_height(relative(1.45))
        .rounded(px(13.))
        .bg(SURFACE)
        .border_1()
        .border_color(edge)
        .shadow(ui::row_shadow())
        .child(head)
        .children(body)
}

/// Rows of `per_row` cards; a short last row keeps its cards as wide as the others.
fn grid(cards: Vec<Div>, per_row: usize) -> Div {
    let mut rows = Vec::new();
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let row: Vec<Div> = cards.by_ref().take(per_row).collect();
        let gaps = per_row - row.len();
        rows.push(div().flex().gap(px(12.)).children(row).children((0..gaps).map(|_| div().flex_1().min_w_0())));
    }
    div().flex().flex_col().gap(px(12.)).children(rows)
}

fn headline(value: String, unit: &'static str, level: Level, badge: Option<Div>) -> AnyElement {
    let figure = div()
        .flex()
        .items_baseline()
        .gap(px(4.))
        .child(div().text_size(px(28.)).line_height(px(34.)).font_weight(FontWeight::BOLD).text_color(level_color(level, TEXT)).child(value))
        .child(div().text_size(px(13.)).text_color(TEXT_2).child(unit));
    div().flex().items_center().justify_between().gap(px(8.)).child(figure).children(badge).into_any_element()
}

fn fact(label: impl Into<SharedString>, value: String, dot: Option<Token>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .children(dot.map(|c| ui::dot(6., c)))
                .child(div().truncate().text_size(px(11.5)).text_color(TEXT_2).child(t(&label.into()).to_string())),
        )
        .child(div().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(value))
}

fn facts(items: Vec<Div>) -> AnyElement {
    div().flex().gap(px(10.)).children(items).into_any_element()
}

/// The last minute's chart, kept to the card's foot when a neighbour in its row is taller.
fn minute(values: Vec<f32>, ages: Vec<f32>, max: f32, accent: Token) -> [AnyElement; 1] {
    [div()
        .mt_auto()
        .h(px(44.))
        .w_full()
        .px(px(6.))
        .pt(px(6.))
        .rounded(px(8.))
        .bg(SURFACE_SUNKEN)
        .child(bars(values, ages, max, accent.into()))
        .into_any_element()]
}

fn pct(value: Option<f32>) -> String {
    value.map_or_else(|| "\u{2014}".into(), |v| format!("{v:.0}%"))
}

fn per_sec(bytes: f64) -> String {
    let (value, unit) = rate(bytes);
    format!("{value} {unit}")
}

impl Settings {
    pub(in crate::settings) fn host_detail(&self, facts: &HostFacts, cx: &mut Context<Self>) -> Div {
        let m = &self.monitor;
        let series = m.watch.shown();
        let reach = m.watch.reach.get(&facts.id);
        let head = self.detail_head(facts, series.and_then(Series::latest), cx);
        let body: AnyElement = match (reach, series.and_then(|s| Some((s, s.latest()?, s.now()?)))) {
            (Some(r), _) if !r.stats => empty_state(
                "metric-radar",
                if r.os == "windows" { "No metrics on Windows yet".into() } else { "This pocketd can't report metrics".into() },
                if r.os == "windows" {
                    "Live CPU, memory, disk and network readings come to Mac and Linux hosts first.".into()
                } else {
                    tf("Update pocketd on {} to see live CPU, memory, disk and network.", &[&facts.name])
                },
            ),
            (_, Some((series, latest, now))) => {
                let samples = series.samples();
                let metrics = metric_cards(latest, &now, &samples);
                let per_row = columns(metrics.len());
                let cards = grid(metrics, per_row);
                let breakdown = grid(breakdown_cards(latest, &now, series.by_app()), per_row);
                let offline =
                    (!facts.online).then(|| div().text_size(px(12.)).text_color(TEXT_3).child(tf("Offline \u{b7} last seen {} ago", &[&seen_ago(latest.t)])));
                let procs = self.process_list(!facts.online, cx);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .children(offline)
                    .child(div().flex().flex_col().gap(px(12.)).child(cards).child(breakdown).when(!facts.online, |d| d.opacity(0.55)))
                    .child(procs)
                    .into_any_element()
            }
            _ if facts.online => {
                div().py(px(28.)).flex().justify_center().text_size(px(12.5)).text_color(TEXT_3).child(t("Loading metrics\u{2026}")).into_any_element()
            }
            _ => empty_state("metric-server", tf("{} isn\u{2019}t connected", &[&facts.name]), "Its readings show here once it\u{2019}s back.".into()),
        };
        div().flex().flex_col().gap(px(14.)).child(head).child(body)
    }

    fn detail_head(&self, facts: &HostFacts, latest: Option<&Stats>, cx: &mut Context<Self>) -> Div {
        let mut line: Vec<String> = Vec::new();
        if let Some(s) = latest {
            line.extend([&s.system, &s.machine].into_iter().filter(|v| !v.is_empty()).cloned());
        }
        line.extend(facts.address.clone());
        let booted = latest.filter(|s| s.boot > 0).map(|s| (s.t / 1000 - s.boot).max(0) as u64);
        line.extend(booted.or(facts.uptime).map(|u| tf("up {}", &[&ago(u)])));
        let paused = self.monitor.watch.frozen.is_some();
        let reports = self.monitor.watch.reach.get(&facts.id).is_none_or(|r| r.stats);
        let toggle = (facts.online && reports).then(|| {
            let (label, color) = if paused { ("Paused", TEXT_4) } else { ("Live", SUCCESS) };
            div()
                .id("monitor-live")
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(FILL_2))
                .text_size(px(12.))
                .text_color(TEXT_2)
                .child(ui::dot(6., color))
                .child(t(label))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t(if paused { "Back to live" } else { "Pause to inspect" })).build(window, cx)
                })
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.monitor.watch.toggle_pause();
                    cx.notify();
                }))
        });
        div()
            .px(px(4.))
            .flex()
            .items_end()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .line_height(relative(1.45))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(facts.name.clone()))
                    .child(div().truncate().text_size(px(12.)).text_color(TEXT_3).child(line.join(" \u{b7} "))),
            )
            .children(toggle)
    }
}

fn empty_state(glyph: &'static str, title: String, text: String) -> AnyElement {
    div()
        .py(px(36.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .rounded(px(10.))
        .bg(FILL_1)
        .child(icon(glyph, 18., TEXT_4))
        .child(div().mt(px(4.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_2).child(t(&title).to_string()))
        .child(div().text_size(px(12.)).text_color(TEXT_3).child(t(&text).to_string()))
        .into_any_element()
}

fn seen_ago(t: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    ago((now - t).max(0) as u64 / 1000)
}

/// Seconds before the newest reading each sample was taken.
fn ages(samples: &[Sample]) -> Vec<f32> {
    measured(samples, |_| Some(0.)).1
}

/// Linux hosts have no GPU; desktop Macs no battery.
fn metric_cards(s: &Stats, now: &Sample, samples: &[Sample]) -> Vec<Div> {
    [
        Some(cpu_card(now, samples)),
        Some(memory_card(s, now, samples)),
        s.gpu.as_ref().map(|g| gpu_card(g, samples)),
        Some(disk_card(s, now, samples)),
        Some(network_card(s, now, samples)),
        s.battery.as_ref().map(|b| battery_card(b, samples)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn cpu_card(now: &Sample, samples: &[Sample]) -> Div {
    let level = Level::of(now.cpu);
    let values: Vec<f32> = samples.iter().map(|x| x.cpu).collect();
    let mean = mean_peak(&values).map(|(m, _)| m);
    card(
        CPU,
        Some((t("Now").into(), level)),
        [
            headline(format!("{:.0}", now.cpu), "%", level, None),
            facts(vec![fact("User", pct(now.cpu_user), None), fact("System", pct(now.cpu_system), None), fact("Average", pct(mean), None)]),
        ]
        .into_iter()
        .chain(minute(values, ages(samples), 100., CPU.accent))
        .collect(),
    )
}

fn pressure_badge(p: Pressure) -> Option<Div> {
    let (word, color) = match p {
        Pressure::Unknown => return None,
        Pressure::Normal => ("Normal", SUCCESS),
        Pressure::Elevated => ("Elevated", WAITING_DOT),
        Pressure::High => ("High", WAITING_DOT),
    };
    Some(ui::status_pill(t(word), ui::StatusMark::Dot(color)))
}

fn part_color(kind: Kind) -> Hsla {
    match kind {
        Kind::Used(i) => PARTS[i.min(PARTS.len() - 1)].into(),
        Kind::Cache => TEXT_4.into(),
        Kind::Free => FILL_4.into(),
    }
}

fn memory_card(s: &Stats, now: &Sample, samples: &[Sample]) -> Div {
    let level = Level::of(now.mem_pct);
    let parts = s.mem.parts.iter().filter(|p| !p.cache).enumerate().take(PARTS.len());
    let parts = parts.map(|(i, p)| fact(p.name.clone(), format!("{} GB", gb(p.bytes)), Some(PARTS[i]))).collect();
    card(
        MEMORY,
        Some((tf("In Use of {} GB", &[&gb(s.mem.total)]), level)),
        [headline(gb(now.mem_used), "GB", level, pressure_badge(s.mem.pressure)), facts(parts)]
            .into_iter()
            .chain(minute(samples.iter().map(|x| x.mem_pct).collect(), ages(samples), 100., MEMORY.accent))
            .collect(),
    )
}

fn gpu_card(gpu: &Gpu, samples: &[Sample]) -> Div {
    let level = Level::of(gpu.util);
    let (values, ages) = measured(samples, |x| x.gpu);
    let (mean, peak) = mean_peak(&values).unzip();
    let name = if gpu.name.is_empty() { t("Graphics").to_string() } else { gpu.name.clone() };
    card(
        GPU,
        Some((name, level)),
        [
            headline(format!("{:.0}", gpu.util), "%", level, None),
            facts(vec![fact("Memory", format!("{} GB", gb(gpu.mem)), None), fact("Average", pct(mean), None), fact("Peak", pct(peak), None)]),
        ]
        .into_iter()
        .chain(minute(values, ages, 100., GPU.accent))
        .collect(),
    )
}

fn disk_card(s: &Stats, now: &Sample, samples: &[Sample]) -> Div {
    let (caption, level) = disk_caption(&s.disk.volumes);
    let free: u64 = s.disk.volumes.iter().map(|v| v.total.saturating_sub(v.used)).sum();
    let (value, unit) = if s.disk.volumes.is_empty() { ("\u{2014}".into(), "") } else { size_apart(free) };
    let values: Vec<f32> = samples.iter().map(|x| (x.disk_read + x.disk_write) as f32).collect();
    let max = top(&[&values], 1e6);
    card(
        DISK,
        Some((caption, level)),
        [
            headline(value, unit, level, None),
            facts(vec![
                fact("Reading", per_sec(now.disk_read), None),
                fact("Writing", per_sec(now.disk_write), None),
                fact("Total Written", size(s.disk.written), None),
            ]),
        ]
        .into_iter()
        .chain(minute(values, ages(samples), max, DISK.accent))
        .collect(),
    )
}

fn network_card(s: &Stats, now: &Sample, samples: &[Sample]) -> Div {
    let (value, unit) = rate(now.net_down);
    let values: Vec<f32> = samples.iter().map(|x| x.net_down as f32).collect();
    let max = top(&[&values], 1e6);
    card(
        NETWORK,
        Some((t("Downloading").into(), Level::Normal)),
        [
            headline(value, unit, Level::Normal, None),
            facts(vec![fact("Uploading", per_sec(now.net_up), None), fact("Received", size(s.net.rx), None), fact("Sent", size(s.net.tx), None)]),
        ]
        .into_iter()
        .chain(minute(values, ages(samples), max, NETWORK.accent))
        .collect(),
    )
}

fn battery_card(b: &Battery, samples: &[Sample]) -> Div {
    let (state, left) = battery_state(b);
    let dash = || "\u{2014}".to_string();
    card(
        BATTERY,
        Some((t(state).into(), Level::Normal)),
        [
            headline(format!("{:.0}", b.pct), "%", Level::Normal, None),
            facts(vec![
                fact(left, b.minutes.map_or_else(dash, duration), None),
                fact("Power Draw", b.power_mw.map_or_else(dash, |mw| format!("{:.1} W", mw as f64 / 1000.)), None),
                fact("Health", pct(b.health), None),
            ]),
        ]
        .into_iter()
        .chain({
            let (values, ages) = measured(samples, |x| x.battery);
            minute(values, ages, 100., BATTERY.accent)
        })
        .collect(),
    )
}

/// What holds the memory, and with the process list, which apps hold it and draw power.
fn breakdown_cards(s: &Stats, now: &Sample, apps: &ByApp) -> Vec<Div> {
    let gigabytes = |bytes: f64| format!("{} GB", gb(bytes as u64));
    let types = memory_types(&s.mem).into_iter().map(|(name, bytes, kind)| (t(&name).to_string(), bytes as f64, part_color(kind))).collect();
    let by_type = breakdown(MEMORY_BY_TYPE, (format!("{:.0}%", now.mem_pct), "in use"), types, gigabytes);
    let by_app = |m: Metric, rows: &[(String, f64, Slice)], value: fn(f64) -> String| {
        let total: f64 = rows.iter().map(|r| r.1).sum();
        let shade = |slice| match slice {
            Slice::Named(i) => Hsla::from(m.accent).opacity(1. - i as f32 * 0.2),
            Slice::Other => FILL_4.into(),
        };
        let named = |name: &String, slice: Slice| if matches!(slice, Slice::Other) { t(name).to_string() } else { name.clone() };
        let rows: Vec<(String, f64, Hsla)> = rows.iter().map(|(name, v, slice)| (named(name, *slice), *v, shade(*slice))).collect();
        (!rows.is_empty()).then(|| breakdown(m, (value(total), "all apps"), rows, value))
    };
    let memory = by_app(MEMORY_BY_APP, &apps.memory, gigabytes);
    let watts = by_app(POWER_BY_APP, &apps.power, power);
    [Some(by_type), memory, watts].into_iter().flatten().collect()
}

fn breakdown(m: Metric, center: (String, &'static str), rows: Vec<(String, f64, Hsla)>, value: impl Fn(f64) -> String) -> Div {
    let ring = div().relative().flex_none().size(px(92.)).child(donut(rows.iter().map(|r| (r.1 as f32, r.2)).collect(), FILL_2.into(), 11.)).child(
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(center.0))
            .child(div().text_size(px(10.5)).text_color(TEXT_3).child(t(center.1))),
    );
    let legend = div().flex_1().min_w_0().flex().flex_col().gap(px(6.)).children(rows.iter().map(|(name, v, color)| {
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(12.5))
            .child(div().flex_none().size(px(7.)).rounded_full().bg(*color))
            .child(div().flex_1().min_w_0().truncate().text_color(TEXT).child(name.clone()))
            .child(div().flex_none().text_color(TEXT_2).child(value(*v)))
    }));
    card(m, None, vec![div().flex().items_center().gap(px(14.)).child(ring).child(legend).into_any_element()])
}

impl Settings {
    /// A row's CPU and Memory meters, from the newest reading of a host online; nothing without one.
    pub(in crate::settings) fn row_meters(&self, id: &str, online: bool) -> Option<[Div; 2]> {
        let series = self.monitor.watch.series.get(id).filter(|_| online)?;
        let (latest, now) = (series.latest()?, series.now()?);
        Some(super::super::machines::meters(now.cpu, gb(now.mem_used), gb(latest.mem.total), now.mem_pct))
    }

    /// A row's second line from what the host reported, or `None` to keep its link's own: when an offline host was last
    /// heard from, why a pocketd too old has no readings, or what the machine is.
    pub(in crate::settings) fn reading_line(&self, id: &str, online: bool) -> Option<String> {
        let watch = &self.monitor.watch;
        let latest = watch.series.get(id).and_then(Series::latest);
        if !online {
            return latest.map(|s| tf("Offline \u{b7} last seen {} ago", &[&seen_ago(s.t)]));
        }
        if watch.reach.get(id).is_some_and(|r| !r.stats) {
            return Some(t(TOO_OLD).into());
        }
        latest.and_then(|s| live_line(id == super::THIS_MAC, s))
    }
}
