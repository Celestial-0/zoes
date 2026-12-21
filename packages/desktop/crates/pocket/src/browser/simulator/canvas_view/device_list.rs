//! The Simulator's device list: a drawer floating over the canvas's left edge, every device this machine can show by
//! kind and then each linked machine's, to put one on the canvas or pick one already there.

use super::{INSET, SimCanvas};
use device::api;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

pub(super) const WIDTH: f32 = 272.;
/// Rows a group shows before "Show more".
const SHOWN: usize = 5;

/// What a part of the list holds: a kind of this machine's devices, or all of a linked machine's, by its id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Group {
    Devices,
    Simulators,
    Emulators,
    Machine(String),
}

impl Group {
    fn of(d: &api::Info) -> Group {
        match d.kind.as_str() {
            _ if !d.machine.is_empty() => Group::Machine(d.machine.clone()),
            "simulator" => Group::Simulators,
            "emulator" => Group::Emulators,
            _ => Group::Devices,
        }
    }

    /// What tells the group's own rows from another's: two machines can go by one name, never by one id.
    fn key(&self) -> String {
        match self {
            Group::Devices => "devices".into(),
            Group::Simulators => "simulators".into(),
            Group::Emulators => "emulators".into(),
            Group::Machine(id) => format!("machine-{id}"),
        }
    }
}

/// A group as the list shows it.
#[derive(Debug, PartialEq)]
pub(super) struct Section<'a> {
    group: Group,
    title: &'a str,
    devices: Vec<&'a api::Info>,
    /// Why a machine's devices don't show.
    trouble: Option<&'a str>,
}

/// The devices matching `filter` by kind and then by machine, in the order they came, which is running first. Devices
/// always has its group, empty, so it can say how to connect one; the others only when they hold any, or a machine
/// when it can't show its own.
pub(super) fn sections<'a>(list: &'a [api::Info], machines: &'a [api::Machine], filter: &str) -> Vec<Section<'a>> {
    let filter = filter.trim().to_lowercase();
    let shown = |d: &&api::Info| [&d.name, &d.os, &d.on].iter().any(|s| s.to_lowercase().contains(&filter));
    let kinds = [(Group::Devices, "Devices"), (Group::Simulators, "Simulators"), (Group::Emulators, "Android Emulators")];
    let here = kinds.map(|(group, title)| (group, title, None));
    let there = machines.iter().map(|m| (Group::Machine(m.id.clone()), m.name.as_str(), Some(m.error.as_str()).filter(|e| !e.is_empty())));
    here.into_iter()
        .chain(there)
        .map(|(group, title, trouble)| Section { devices: list.iter().filter(|d| Group::of(d) == group).filter(shown).collect(), group, title, trouble })
        .filter(|s| !s.devices.is_empty() || filter.is_empty() && (s.group == Group::Devices || s.trouble.is_some()))
        .collect()
}

fn kind(d: &api::Info) -> &'static str {
    match (d.kind.as_str(), d.platform.as_str()) {
        ("simulator", _) => "Simulator",
        ("emulator", _) => "Android Emulator",
        (_, "android") => "Android device",
        _ => "Device",
    }
}

/// A device's second line: what it is, or the chat whose agent uses it.
fn about(d: &api::Info) -> String {
    d.used_by.as_ref().map_or_else(|| kind(d).to_string(), |a| format!("Used by “{}”", a.chat()))
}

pub(super) fn badge(glyph: &'static str, color: impl Into<Hsla>, dot: bool) -> Div {
    div()
        .relative()
        .size(px(36.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(18.))
        .bg(FILL_2)
        .child(icon(glyph, 18., color))
        .when(dot, |d| d.child(div().absolute().left(px(-1.)).bottom(px(-1.)).size(px(11.)).rounded(px(6.)).bg(SUCCESS).border_2().border_color(POPOVER)))
}

fn heading(title: &str, glyph: Option<&'static str>) -> Div {
    div()
        .px(px(8.))
        .pt(px(14.))
        .pb(px(6.))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_3)
        .children(glyph.map(|g| icon(g, 12., TEXT_3)))
        .child(div().min_w_0().truncate().child(title.to_string()))
}

/// iPhones and iPads are reached through Xcode, so only from a Mac.
const CONNECT: &str = if cfg!(target_os = "macos") { "Connect an iPhone, iPad or Android" } else { "Connect an Android phone" };

fn no_devices() -> Div {
    div().px(px(6.)).py(px(6.)).flex().items_center().gap(px(10.)).child(badge("phone", TEXT_3, false)).child(
        div()
            .flex()
            .flex_col()
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child("No devices"))
            .child(div().text_size(px(11.5)).text_color(TEXT_3).child(CONNECT)),
    )
}

impl SimCanvas {
    pub(super) fn device_drawer(&self, t: f32, cx: &mut Context<Self>) -> AnyElement {
        let filter = self.filter.read(cx).value().to_string();
        let mut body = div().flex().flex_col().px(px(8.)).pb(px(8.));
        for Section { group, title, devices, trouble } in sections(&self.list, &self.machines, &filter) {
            body = body.child(heading(title, matches!(group, Group::Machine(_)).then_some("server")));
            if let Some(why) = trouble {
                body = body.child(div().px(px(8.)).pb(px(6.)).text_size(px(11.5)).text_color(TEXT_3).child(why.to_string()));
            }
            if devices.is_empty() {
                if group == Group::Devices {
                    body = body.child(no_devices());
                }
                continue;
            }
            let open = self.expanded.contains(&group) || !filter.is_empty();
            let hidden = if open { 0 } else { devices.len().saturating_sub(SHOWN) };
            for d in devices.iter().take(devices.len() - hidden) {
                let (id, on_canvas) = (d.id.clone(), self.canvas.get(&d.id).is_some());
                let selected = self.canvas.selected.as_deref() == Some(d.id.as_str());
                let os = d.os.trim_start_matches("iOS ").to_string();
                body = body.child(
                    div()
                        .id(SharedString::from(format!("device-{id}")))
                        .px(px(6.))
                        .py(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .when(selected, |r| r.bg(FILL_2))
                        .hover(|s| s.bg(FILL_1))
                        .child(badge("phone", if d.booted { TEXT } else { TEXT_3 }, on_canvas))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(TEXT)
                                        .child(d.name.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(TEXT_3)
                                        .child(self.power.says(&d.id).map_or_else(|| about(d), str::to_string)),
                                ),
                        )
                        .child(div().text_size(px(12.)).text_color(TEXT_2).child(os))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.pick(id.clone(), cx))),
                );
            }
            if hidden > 0 || self.expanded.contains(&group) && filter.is_empty() && devices.len() > SHOWN {
                let label = if hidden > 0 { format!("Show {hidden} more") } else { "Show less".into() };
                body = body.child(
                    div()
                        .id(SharedString::from(format!("more-{}", group.key())))
                        .px(px(8.))
                        .py(px(8.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(TEXT_2)
                        .hover(|s| s.text_color(TEXT))
                        .child(label)
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            if !s.expanded.remove(&group) {
                                s.expanded.insert(group.clone());
                            }
                            cx.notify();
                        })),
                );
            }
        }
        let offers = if filter.trim().is_empty() { self.offer_rows(cx) } else { Vec::new() };
        if !offers.is_empty() {
            body = body.child(heading("New device", None)).children(offers);
        }
        let search = div()
            .m(px(10.))
            .h(px(32.))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(16.))
            .bg(FILL_1)
            .child(icon("filter", 13., TEXT_3))
            .child(div().flex_1().min_w_0().text_size(px(13.)).text_color(TEXT).child(Input::new(&self.filter).appearance(false).p_0().text_size(px(13.))))
            .child(div().text_size(px(11.5)).text_color(TEXT_3).child(ui::os_keys("⌘F")));
        ui::sheet(div())
            .absolute()
            .top(px(INSET))
            .bottom(px(INSET))
            .left(px(INSET - (1. - t) * (WIDTH + 2. * INSET)))
            .w(px(WIDTH))
            .rounded(px(R_DIALOG))
            .opacity(t.clamp(0., 1.))
            .overflow_hidden()
            .occlude()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(40.))
                    .flex_none()
                    .pl(px(16.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(SEPARATOR)
                    .text_size(px(13.))
                    .font_weight(FontWeight(620.))
                    .text_color(TEXT)
                    .child("Devices")
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("devices-close")
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(12.))
                            .cursor_pointer()
                            .hover(|s| s.bg(FILL_2))
                            .child(icon("x", 14., TEXT_2))
                            .on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.set_devices(false, cx))),
                    ),
            )
            .child(div().id("device-list").flex_1().min_h_0().overflow_y_scroll().child(body))
            .child(search)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Group, Section, sections};
    use device::api::{Info, Machine};

    fn info(name: &str, kind: &str, machine: &str) -> Info {
        Info {
            id: name.into(),
            name: name.into(),
            platform: if kind == "simulator" { "ios" } else { "android" }.into(),
            os: String::new(),
            booted: false,
            kind: kind.into(),
            machine: machine.into(),
            used_by: None,
            on: machine.to_uppercase(),
            steady: String::new(),
        }
    }

    fn named(got: &[Section]) -> Vec<(Group, Vec<String>)> {
        got.iter().map(|s| (s.group.clone(), s.devices.iter().map(|d| d.name.clone()).collect())).collect()
    }

    #[test]
    fn devices_group_by_kind_with_an_empty_devices_group_to_say_how_to_connect_one() {
        let list = [info("iPhone 17", "simulator", ""), info("Pixel 9", "emulator", ""), info("iPad", "simulator", "")];
        let want = vec![
            (Group::Devices, vec![]),
            (Group::Simulators, vec!["iPhone 17".to_string(), "iPad".to_string()]),
            (Group::Emulators, vec!["Pixel 9".to_string()]),
        ];
        assert_eq!(named(&sections(&list, &[], "")), want);
    }

    #[test]
    fn a_linked_machines_devices_come_after_under_its_name() {
        let list = [info("iPhone 17", "simulator", "mac"), info("Pixel 9", "emulator", "")];
        let machines = [Machine { id: "mac".into(), name: "Mac mini".into(), error: String::new() }];
        let got = sections(&list, &machines, "");
        assert_eq!(named(&got)[1..], [(Group::Emulators, vec!["Pixel 9".to_string()]), (Group::Machine("mac".into()), vec!["iPhone 17".to_string()])]);
        assert_eq!(got[2].title, "Mac mini");
    }

    #[test]
    fn a_machine_shows_with_no_devices_only_to_say_why() {
        let machines = [
            Machine { id: "a".into(), name: "A".into(), error: String::new() },
            Machine { id: "b".into(), name: "B".into(), error: "Update Zoes there".into() },
        ];
        let got = sections(&[], &machines, "");
        assert_eq!(got.iter().map(|s| s.trouble).collect::<Vec<_>>(), [None, Some("Update Zoes there")]);
        assert!(sections(&[], &machines, "pixel").is_empty());
    }

    #[test]
    fn two_machines_of_one_name_keep_their_own_rows() {
        let machines = [
            Machine { id: "a".into(), name: "Mac mini".into(), error: "Update Zoes there".into() },
            Machine { id: "b".into(), name: "Mac mini".into(), error: "Update Zoes there".into() },
        ];
        let got = sections(&[], &machines, "");
        assert_eq!(got.iter().map(|s| s.title).collect::<Vec<_>>(), ["Devices", "Mac mini", "Mac mini"]);
        assert_eq!(got.iter().map(|s| s.group.key()).collect::<Vec<_>>(), ["devices", "machine-a", "machine-b"]);
    }

    #[test]
    fn a_filter_keeps_only_the_groups_with_a_match_by_name_or_machine() {
        let list = [info("iPhone 17", "simulator", "mac"), info("Pixel 9", "emulator", "")];
        let machines = [Machine { id: "mac".into(), name: "Mac".into(), error: String::new() }];
        assert_eq!(named(&sections(&list, &machines, " pixel ")), [(Group::Emulators, vec!["Pixel 9".to_string()])]);
        assert_eq!(named(&sections(&list, &machines, "mac")), [(Group::Machine("mac".into()), vec!["iPhone 17".to_string()])]);
    }
}
