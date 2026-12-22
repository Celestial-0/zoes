//! Settings › Machines' live readings: each host's last minute of CPU, memory, disk and network, and the selected host's
//! processes. Readings are asked for once a second, only while the page is drawn.

mod cards;
mod chart;
mod procs;

use super::Settings;
use crate::handoff::THIS_MAC;
use agents::hosts::Link;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use hosts::remote::Client;
use hosts::stats::{self, Battery, Level, Mem, Sample, Series, Sort, Stats, Volume};
use i18n::{t, tf};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui::nested_scroll::Wheeled;

/// Capture mode asks every 100ms; its fixture stamps readings 1s apart.
const EVERY: Duration = if cfg!(feature = "capture") { Duration::from_millis(100) } else { Duration::from_secs(1) };
/// Past this without a draw, the page isn't showing, so asking stops.
const UNSEEN: Duration = Duration::from_secs(3);

/// What a host's pocketd can report, as its `status` said while it ran `version`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reach {
    pub stats: bool,
    pub os: String,
    version: Option<String>,
}

pub(crate) struct Watch {
    pub series: HashMap<String, Series>,
    pub reach: HashMap<String, Reach>,
    /// The host whose cards show; the last one picked, else This Mac.
    pub selected: String,
    /// The selected host's minute as it was when paused.
    pub frozen: Option<Series>,
    /// The process list's order while the pointer is over it, so rows don't move under it.
    pub held: Option<Vec<(u32, i64)>>,
    /// The process clicked last, which stays highlighted as the list re-sorts.
    pub picked: Option<(u32, i64)>,
    /// Hosts whose last ask hasn't come back, so a slow one isn't asked again on top.
    asking: HashSet<String>,
}

impl Default for Watch {
    fn default() -> Self {
        Self { series: HashMap::new(), reach: HashMap::new(), selected: THIS_MAC.into(), frozen: None, held: None, picked: None, asking: HashSet::new() }
    }
}

impl Watch {
    /// The minute the selected host's cards show: as paused, or live.
    pub fn shown(&self) -> Option<&Series> {
        self.frozen.as_ref().or_else(|| self.series.get(&self.selected))
    }

    pub fn select(&mut self, id: &str) {
        if self.selected == id {
            return;
        }
        if let Some(s) = self.series.get_mut(&self.selected) {
            s.forget_procs();
        }
        (self.selected, self.frozen, self.held, self.picked) = (id.into(), None, None, None);
    }

    pub fn toggle_pause(&mut self) {
        self.frozen = match self.frozen {
            Some(_) => None,
            None => self.series.get(&self.selected).cloned(),
        };
    }

    /// Forgets hosts no longer listed, and which pocketd changed version, then says who to ask now: each online host
    /// that can report and isn't still answering.
    fn due(&mut self, hosts: &[HostFacts]) -> Vec<Due> {
        let listed = |id: &str| hosts.iter().find(|h| h.id == id);
        self.series.retain(|id, _| listed(id).is_some());
        self.reach.retain(|id, r| listed(id).is_some_and(|h| h.version == r.version));
        if listed(&self.selected).is_none() {
            self.select(THIS_MAC);
        }
        let due: Vec<Due> = hosts
            .iter()
            .filter(|h| h.online && !self.asking.contains(&h.id) && self.reach.get(&h.id).is_none_or(|r| r.stats))
            .map(|h| Due { id: h.id.clone(), procs: h.id == self.selected, probe: !self.reach.contains_key(&h.id), version: h.version.clone() })
            .collect();
        self.asking.extend(due.iter().map(|d| d.id.clone()));
        due
    }

    /// A host's answer, kept only while the host is still `listed`.
    fn apply(&mut self, r: Reply, listed: bool) {
        self.asking.remove(&r.id);
        if !listed {
            return;
        }
        if let Some(reach) = r.reach {
            self.reach.insert(r.id.clone(), reach);
        }
        if let Some(stats) = r.stats {
            self.series.entry(r.id).or_default().push(stats);
        }
    }
}

pub(crate) struct Monitor {
    pub watch: Watch,
    pub sort: Sort,
    pub tree: bool,
    pub filter: Entity<InputState>,
    pub scroll: UniformListScrollHandle,
    pub wheel: Wheeled,
    drawn: Option<Instant>,
    polling: bool,
    local: Arc<Client>,
}

impl Monitor {
    pub fn new(window: &mut Window, cx: &mut Context<Settings>) -> (Self, Vec<Subscription>) {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("Filter by name, command, user or PID")));
        let sub = cx.subscribe_in(&filter, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        let monitor = Self {
            watch: Watch::default(),
            sort: Sort::default(),
            tree: false,
            filter,
            scroll: UniformListScrollHandle::new(),
            wheel: Wheeled::default(),
            drawn: None,
            polling: false,
            local: Arc::new(Client::to(THIS_MAC, daemon::Endpoint::own())),
        };
        (monitor, vec![sub])
    }
}

pub(crate) struct HostFacts {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub online: bool,
    pub version: Option<String>,
    /// pocketd's own uptime, for when no reading says when the machine booted.
    pub uptime: Option<u64>,
}

struct Due {
    id: String,
    procs: bool,
    /// Its `status` hasn't been read since this version.
    probe: bool,
    version: Option<String>,
}

struct Reply {
    id: String,
    reach: Option<Reach>,
    stats: Option<Stats>,
}

/// Asks one host; `client` is `None` when its link went away since it was listed.
fn ask(d: Due, client: Option<Arc<Client>>) -> Reply {
    let Some(client) = client else { return Reply { id: d.id, reach: None, stats: None } };
    let reach =
        d.probe.then(|| client.status().ok()).flatten().map(|info| Reach { stats: info.caps.iter().any(|c| c == stats::CAP), os: info.os, version: d.version });
    let probe_failed = d.probe && reach.is_none();
    let can = !probe_failed && reach.as_ref().is_none_or(|r| r.stats);
    let stats = can.then(|| client.stats(d.procs).ok()).flatten();
    Reply { id: d.id, reach, stats }
}

impl Settings {
    /// This Mac, then each host, as the list shows them.
    pub(super) fn host_facts(&self) -> Vec<HostFacts> {
        let hosts = &self.side.hosts;
        let here = HostFacts {
            id: THIS_MAC.into(),
            name: channel::this_machine!().into(),
            address: None,
            online: !self.side.link_down,
            version: self.host.status.as_ref().map(|s| s.version.clone()),
            uptime: self.host.status.as_ref().map(|s| s.uptime),
        };
        let remotes = hosts.rows.iter().map(|r| {
            let (online, version, uptime) = match &r.link {
                Some(Link::Online { version, uptime }) => (true, Some(version.clone()), Some(*uptime)),
                _ => (false, None, None),
            };
            HostFacts { id: r.host.id.clone(), name: r.shown.clone(), address: Some(r.host.address()), online, version, uptime }
        });
        std::iter::once(here).chain(remotes).collect()
    }

    pub(super) fn monitor_view(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        if self.side.hosts.read_only {
            return None;
        }
        self.watch_hosts(cx);
        let facts = self.host_facts();
        let at = facts.iter().position(|f| f.id == self.monitor.watch.selected).unwrap_or(0);
        Some(self.host_detail(&facts[at], cx))
    }

    pub(crate) fn select_machine(&mut self, id: &str, cx: &mut Context<Self>) {
        self.monitor.watch.select(id);
        cx.notify();
    }

    pub(crate) fn capture_scroll_end(&mut self, cx: &mut Context<Self>) {
        let max = self.reach.body.max_offset().y;
        self.reach.body.set_offset(point(px(0.), -max));
        cx.notify();
    }

    /// Called as the Machines page draws: starts asking, and keeps it going while the page shows. Each host's answer
    /// lands on its own, so a slow link doesn't hold the others back.
    pub(super) fn watch_hosts(&mut self, cx: &mut Context<Self>) {
        self.monitor.drawn = Some(Instant::now());
        if std::mem::replace(&mut self.monitor.polling, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            while let Ok(Some(asks)) = this.update(cx, |s, _| s.monitor_asks()) {
                for (due, client) in asks {
                    let reply = cx.background_executor().spawn(async move { ask(due, client) });
                    let this = this.clone();
                    cx.spawn(async move |cx| {
                        let reply = reply.await;
                        this.update(cx, |s, cx| {
                            let listed = s.host_facts().iter().any(|f| f.id == reply.id);
                            s.monitor.watch.apply(reply, listed);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                }
                cx.background_executor().timer(EVERY).await;
            }
        })
        .detach();
    }

    /// The hosts to ask now, or `None` once the page stopped showing, which ends the asking. Off the Machines page its
    /// host list isn't built, so asking then would forget every host.
    fn monitor_asks(&mut self) -> Option<Vec<(Due, Option<Arc<Client>>)>> {
        if self.section != super::Section::Hosts || self.monitor.drawn.is_none_or(|t| t.elapsed() > UNSEEN) {
            self.monitor.polling = false;
            return None;
        }
        let facts = self.host_facts();
        let local = self.monitor.local.clone();
        let due = self.monitor.watch.due(&facts);
        Some(
            due.into_iter()
                .map(|d| {
                    let client = if d.id == THIS_MAC { Some(local.clone()) } else { hosts::remote::connected(&d.id) };
                    (d, client)
                })
                .collect(),
        )
    }
}

/// Memory in gigabytes as the OS counts them (2^30 bytes): one decimal under 100, none for a whole amount like a total.
pub(crate) fn gb(bytes: u64) -> String {
    let g = bytes as f64 / (1u64 << 30) as f64;
    if g >= 99.95 || (g - g.round()).abs() < 0.005 { format!("{g:.0}") } else { format!("{g:.1}") }
}

/// A size with its unit, three figures at most: `416 GB`, `3.06 TB`, `17 KB`.
pub(crate) fn size(bytes: u64) -> String {
    let (value, unit) = size_apart(bytes);
    format!("{value} {unit}")
}

/// A size and its unit apart, as the cards set the unit smaller: `("281", "GB")`.
pub(crate) fn size_apart(bytes: u64) -> (String, &'static str) {
    let (value, unit) = scale(bytes as f64, &["B", "KB", "MB", "GB", "TB", "PB"]);
    (figures(value, unit == "B"), unit)
}

/// Power as Activity Monitor reads it: `427 mW` under a watt, `1.7 W` from one.
pub(crate) fn power(mw: f64) -> String {
    if mw < 999.5 { format!("{mw:.0} mW") } else { format!("{:.1} W", mw / 1000.) }
}

/// `2h 11m`, `45m`.
pub(crate) fn duration(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, m) => format!("{h}h {m}m"),
    }
}

pub(crate) fn mean_peak(values: &[f32]) -> Option<(f32, f32)> {
    let peak = values.iter().copied().reduce(f32::max)?;
    Some((values.iter().sum::<f32>() / values.len() as f32, peak))
}

/// The readings `of` has a value for, with each one's age in seconds before the newest sample, so a gap stays a gap.
pub(crate) fn measured(samples: &[Sample], of: impl Fn(&Sample) -> Option<f32>) -> (Vec<f32>, Vec<f32>) {
    let newest = samples.last().map_or(0, |s| s.t);
    samples.iter().filter_map(|s| Some((of(s)?, (newest - s.t) as f32 / 1000.))).unzip()
}

/// Three per row past four cards, so six fill two rows.
pub(crate) fn columns(cards: usize) -> usize {
    if cards > 4 { 3 } else { 2 }
}

/// What the Disk card says over its figure, and how worried it is: the fullest volume once it's past 80%, else the
/// space there is.
pub(crate) fn disk_caption(volumes: &[Volume]) -> (String, Level) {
    match volumes.iter().max_by(|a, b| a.pct().total_cmp(&b.pct())) {
        Some(v) if Level::of(v.pct()) > Level::Normal => (tf("{} is {}% full", &[&v.mount, &format!("{:.0}", v.pct())]), Level::of(v.pct())),
        Some(_) => (tf("Free of {}", &[&size(volumes.iter().map(|v| v.total).sum())]), Level::Normal),
        None => (t("Capacity unknown").into(), Level::Normal),
    }
}

/// What the Battery card says the power is doing, and what its time left counts down to.
pub(crate) fn battery_state(b: &Battery) -> (&'static str, &'static str) {
    match (b.external, b.charging) {
        (_, true) => ("Charging", "Until Full"),
        (true, false) => ("On Power", "Remaining"),
        (false, false) => ("On Battery", "Remaining"),
    }
}

/// What a slice of memory is in Memory by Type: in use, the cache the OS can take back, or free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// The n-th part in use, which picks its colour.
    Used(usize),
    Cache,
    Free,
}

/// Memory by Type's slices: the OS's own parts, then what none of them hold.
pub(crate) fn memory_types(m: &Mem) -> Vec<(String, u64, Kind)> {
    let mut used = 0;
    let mut out: Vec<(String, u64, Kind)> = m
        .parts
        .iter()
        .map(|p| {
            let kind = if p.cache {
                Kind::Cache
            } else {
                used += 1;
                Kind::Used(used - 1)
            };
            (p.name.clone(), p.bytes, kind)
        })
        .collect();
    let held: u64 = m.parts.iter().map(|p| p.bytes).sum();
    out.push(("Free".into(), m.total.saturating_sub(held), Kind::Free));
    out
}

/// A rate and its unit apart, as the cards set the unit smaller: `("36.6", "MB/s")`.
pub(crate) fn rate(per_sec: f64) -> (String, &'static str) {
    let (value, unit) = scale(per_sec, &["B/s", "KB/s", "MB/s", "GB/s", "TB/s"]);
    (figures(value, unit == "B/s"), unit)
}

fn scale(mut v: f64, units: &[&'static str]) -> (f64, &'static str) {
    let mut i = 0;
    while v >= 999.5 && i + 1 < units.len() {
        v /= 1000.;
        i += 1;
    }
    (v, units[i])
}

fn figures(v: f64, whole: bool) -> String {
    match v {
        _ if whole || v >= 99.95 => format!("{v:.0}"),
        _ if v >= 9.995 => format!("{v:.1}"),
        _ => format!("{v:.2}"),
    }
}

/// How long ago a host last answered: `2h 14m`, `41d 9h`, `12m`.
/// What a reporting host's row says of it: `Connected · MacBook Pro · M3 Max` for this Mac, which needs no address,
/// `Connected · Ubuntu 24.04 · up 12d 4h` for another.
pub(crate) fn live_line(here: bool, s: &Stats) -> Option<String> {
    let up = (s.boot > 0).then(|| tf("up {}", &[&ago((s.t / 1000 - s.boot).max(0) as u64)]));
    let parts: Vec<String> = if here { vec![s.machine.clone()] } else { [Some(s.system.clone()), up].into_iter().flatten().collect() };
    let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    (!parts.is_empty()).then(|| tf("Connected \u{b7} {}", &[&parts.join(" \u{b7} ")]))
}

pub(crate) const TOO_OLD: &str = "Connected \u{b7} pocketd is too old to report metrics";

pub(crate) fn ago(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{}m", m.max(1)),
        (0, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Battery, HostFacts, Kind, Level, Mem, Reach, Reply, Stats, THIS_MAC, Volume, Watch, ago, battery_state, columns, disk_caption, duration, gb, live_line,
        mean_peak, measured, memory_types, power, rate, size, size_apart,
    };
    use hosts::stats::{Part, Sample};

    #[test]
    fn sizes_keep_three_figures_and_climb_a_unit_before_reaching_a_thousand() {
        assert_eq!(size(416_000_000_000), "416 GB");
        assert_eq!(size(3_060_000_000_000), "3.06 TB");
        assert_eq!(size(17_400), "17.4 KB");
        assert_eq!(size(999_600), "1.00 MB");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(0), "0 B");
    }

    #[test]
    fn rates_split_their_unit_off_for_the_cards() {
        assert_eq!(rate(36_600_000.), ("36.6".into(), "MB/s"));
        assert_eq!(rate(138_000_000.), ("138".into(), "MB/s"));
        assert_eq!(rate(0.4), ("0".into(), "B/s"));
    }

    #[test]
    fn gigabytes_count_in_powers_of_two_and_drop_the_decimal_from_100_on_or_when_whole() {
        const GIB: u64 = 1 << 30;
        assert_eq!(gb(18 * GIB + 4 * GIB / 10), "18.4");
        assert_eq!(gb(111 * GIB + 6 * GIB / 10), "112");
        assert_eq!(gb(36 * GIB), "36");
        assert_eq!(gb(38_654_705_664), "36");
    }

    #[test]
    fn a_size_splits_its_unit_off_for_the_cards() {
        assert_eq!(size_apart(281_000_000_000), ("281".into(), "GB"));
        assert_eq!(size_apart(512), ("512".into(), "B"));
    }

    #[test]
    fn power_reads_in_milliwatts_under_a_watt_and_watts_from_one() {
        assert_eq!(power(427.2), "427 mW");
        assert_eq!(power(999.4), "999 mW");
        assert_eq!(power(999.6), "1.0 W");
        assert_eq!(power(19_512.), "19.5 W");
    }

    #[test]
    fn time_left_reads_in_hours_and_minutes() {
        assert_eq!(duration(131), "2h 11m");
        assert_eq!(duration(45), "45m");
        assert_eq!(duration(0), "0m");
    }

    #[test]
    fn the_minutes_mean_and_peak_and_none_for_an_empty_minute() {
        assert_eq!(mean_peak(&[10., 30., 20.]), Some((20., 30.)));
        assert_eq!(mean_peak(&[]), None);
    }

    #[test]
    fn the_grid_fills_even_rows_of_two_or_three() {
        assert_eq!([1, 2, 3, 4, 5, 6].map(columns), [2, 2, 2, 2, 3, 3]);
    }

    #[test]
    fn the_disk_names_its_fullest_volume_past_80_percent_else_the_space_there_is() {
        let vol = |mount: &str, used, total| Volume { name: mount.into(), mount: mount.into(), used, total };
        assert_eq!(disk_caption(&[vol("/", 46, 100), vol("/data", 84, 100)]), ("/data is 84% full".into(), Level::Busy));
        assert_eq!(disk_caption(&[vol("/data", 97, 100)]).1, Level::Critical);
        assert_eq!(disk_caption(&[vol("/", 213_000_000_000, 494_000_000_000)]), ("Free of 494 GB".into(), Level::Normal));
        assert_eq!(disk_caption(&[]), ("Capacity unknown".into(), Level::Normal));
    }

    #[test]
    fn a_reading_without_a_value_leaves_a_gap_rather_than_a_zero() {
        let at = |t, gpu| Sample { t, gpu, ..Sample::default() };
        let samples = [at(1000, Some(40.)), at(2000, None), at(3000, Some(60.))];
        assert_eq!(measured(&samples, |s| s.gpu), (vec![40., 60.], vec![2., 0.]));
        assert_eq!(measured(&[at(1000, None)], |s| s.gpu), (vec![], vec![]));
    }

    #[test]
    fn the_battery_says_whether_it_charges_runs_on_power_or_drains() {
        let b = |external, charging| Battery { external, charging, ..Battery::default() };
        assert_eq!(battery_state(&b(true, true)), ("Charging", "Until Full"));
        assert_eq!(battery_state(&b(true, false)), ("On Power", "Remaining"));
        assert_eq!(battery_state(&b(false, false)), ("On Battery", "Remaining"));
    }

    #[test]
    fn memory_by_type_lists_the_parts_then_whats_left_free() {
        let part = |name: &str, bytes, cache| Part { name: name.into(), bytes, cache };
        let m = Mem { total: 100, parts: vec![part("App", 40, false), part("Cached", 30, true), part("Wired", 10, false)], ..Mem::default() };
        let kinds: Vec<(String, u64, Kind)> = memory_types(&m);
        assert_eq!(
            kinds,
            [("App".into(), 40, Kind::Used(0)), ("Cached".into(), 30, Kind::Cache), ("Wired".into(), 10, Kind::Used(1)), ("Free".into(), 20, Kind::Free)]
        );
        let over = Mem { total: 10, parts: vec![part("App", 40, false)], ..Mem::default() };
        assert_eq!(memory_types(&over).last().map(|f| f.1), Some(0));
    }

    #[test]
    fn last_seen_reads_in_the_two_largest_units() {
        assert_eq!(ago(8040), "2h 14m");
        assert_eq!(ago(41 * 86_400 + 9 * 3600 + 5), "41d 9h");
        assert_eq!(ago(5), "1m");
    }

    #[test]
    fn a_row_names_this_macs_chip_and_another_hosts_system_and_uptime() {
        let s = Stats {
            t: 900_000_000,
            boot: 900_000 - 3 * 86_400 - 7200,
            machine: "MacBook Pro \u{b7} M3 Max".into(),
            system: "Ubuntu 24.04".into(),
            ..Stats::default()
        };
        assert_eq!(live_line(true, &s).as_deref(), Some("Connected \u{b7} MacBook Pro \u{b7} M3 Max"));
        assert_eq!(live_line(false, &s).as_deref(), Some("Connected \u{b7} Ubuntu 24.04 \u{b7} up 3d 2h"));
        let bare = Stats { system: String::new(), boot: 0, machine: String::new(), ..s };
        assert_eq!(live_line(false, &bare), None);
        assert_eq!(live_line(true, &bare), None);
    }

    fn host(id: &str, online: bool, version: &str) -> HostFacts {
        HostFacts { id: id.into(), name: id.into(), address: None, online, version: Some(version.into()), uptime: None }
    }

    fn answer(w: &mut Watch, id: &str, t: i64, stats: bool) {
        let reach = Some(Reach { stats, os: "linux".into(), version: Some("1.4".into()) });
        w.apply(Reply { id: id.into(), reach, stats: stats.then(|| Stats { t, ..Stats::default() }) }, true);
    }

    fn asked(w: &mut Watch, hosts: &[HostFacts]) -> Vec<(String, bool, bool)> {
        w.due(hosts).into_iter().map(|d| (d.id, d.procs, d.probe)).collect()
    }

    #[test]
    fn each_online_host_is_asked_once_at_a_time_with_processes_only_for_the_selected_one() {
        let hosts = [host(THIS_MAC, true, "1.4"), host("devbox", true, "1.4"), host("mini", false, "1.4")];
        let mut w = Watch::default();
        assert_eq!(asked(&mut w, &hosts), [(THIS_MAC.into(), true, true), ("devbox".into(), false, true)]);
        assert!(asked(&mut w, &hosts).is_empty(), "nobody answered yet");
        answer(&mut w, "devbox", 1000, true);
        assert_eq!(asked(&mut w, &hosts), [("devbox".into(), false, false)]);
    }

    #[test]
    fn a_pocketd_that_cant_report_is_left_alone_until_its_version_changes() {
        let mut w = Watch::default();
        asked(&mut w, &[host("old", true, "1.4")]);
        answer(&mut w, "old", 0, false);
        assert!(asked(&mut w, &[host("old", true, "1.4")]).is_empty());
        assert_eq!(asked(&mut w, &[host("old", true, "1.5")]), [("old".into(), false, true)]);
    }

    #[test]
    fn a_removed_host_loses_its_readings_and_the_cards_fall_back_to_this_mac() {
        let mut w = Watch::default();
        asked(&mut w, &[host("devbox", true, "1.4")]);
        answer(&mut w, "devbox", 1000, true);
        w.select("devbox");
        asked(&mut w, &[host(THIS_MAC, true, "1.4")]);
        assert!(w.series.is_empty() && w.reach.is_empty());
        assert_eq!(w.selected, THIS_MAC);
    }

    #[test]
    fn an_answer_from_a_host_no_longer_listed_is_dropped_but_frees_it_to_be_asked() {
        let hosts = [host("devbox", true, "1.4")];
        let mut w = Watch::default();
        asked(&mut w, &hosts);
        w.apply(Reply { id: "devbox".into(), reach: None, stats: Some(Stats { t: 1, ..Stats::default() }) }, false);
        assert!(w.series.is_empty());
        assert_eq!(asked(&mut w, &hosts).len(), 1);
    }

    #[test]
    fn pausing_keeps_the_minute_shown_while_readings_keep_arriving() {
        let mut w = Watch::default();
        answer(&mut w, THIS_MAC, 1000, true);
        w.toggle_pause();
        answer(&mut w, THIS_MAC, 2000, true);
        assert_eq!(w.shown().and_then(|s| s.latest()).map(|s| s.t), Some(1000));
        w.toggle_pause();
        assert_eq!(w.shown().and_then(|s| s.latest()).map(|s| s.t), Some(2000));
    }
}
