//! The Simulator's device list: a drawer floating over the canvas's left edge, every device this Mac can show by
//! kind, to put one on the canvas or pick one already there.

use super::{INSET, SimCanvas};
use device::api;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

pub(super) const WIDTH: f32 = 272.;
/// Rows a group shows before "Show more".
const SHOWN: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Group {
    Devices,
    Simulators,
    Emulators,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Group::Devices => "Devices",
            Group::Simulators => "Simulators",
            Group::Emulators => "Android Emulators",
        }
    }

    fn of(d: &api::Info) -> Group {
        match d.kind.as_str() {
            "simulator" => Group::Simulators,
            "emulator" => Group::Emulators,
            _ => Group::Devices,
        }
    }
}

/// The devices matching `filter` by kind, in the order they came, which is running first. Devices always has its
/// group, empty, so it can say how to connect one; the others only when they hold any.
pub(super) fn groups<'a>(list: &'a [api::Info], filter: &str) -> Vec<(Group, Vec<&'a api::Info>)> {
    let filter = filter.trim().to_lowercase();
    let shown = |d: &&api::Info| filter.is_empty() || d.name.to_lowercase().contains(&filter) || d.os.to_lowercase().contains(&filter);
    [Group::Devices, Group::Simulators, Group::Emulators]
        .into_iter()
        .map(|g| (g, list.iter().filter(|d| Group::of(d) == g).filter(shown).collect::<Vec<_>>()))
        .filter(|(g, ds)| *g == Group::Devices && filter.is_empty() || !ds.is_empty())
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

fn badge(glyph: &'static str, color: impl Into<Hsla>, dot: bool) -> Div {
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

/// iPhones and iPads are reached through Xcode, so only from a Mac.
const CONNECT: &str = if cfg!(target_os = "macos") { "Connect an iPhone, iPad or Android" } else { "Connect an Android phone" };

impl SimCanvas {
    pub(super) fn device_drawer(&self, t: f32, cx: &mut Context<Self>) -> AnyElement {
        let filter = self.filter.read(cx).value().to_string();
        let mut body = div().flex().flex_col().px(px(8.)).pb(px(8.));
        for (group, devices) in groups(&self.list, &filter) {
            body = body
                .child(div().px(px(8.)).pt(px(14.)).pb(px(6.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT_3).child(group.title()));
            if devices.is_empty() {
                body = body.child(
                    div().px(px(6.)).py(px(6.)).flex().items_center().gap(px(10.)).child(badge("phone", TEXT_3, false)).child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child("No devices"))
                            .child(div().text_size(px(11.5)).text_color(TEXT_3).child(CONNECT)),
                    ),
                );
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
                                .child(div().text_size(px(11.5)).text_color(TEXT_3).child(kind(d))),
                        )
                        .child(div().text_size(px(12.)).text_color(TEXT_2).child(os))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.pick(id.clone(), cx))),
                );
            }
            if hidden > 0 || self.expanded.contains(&group) && filter.is_empty() && devices.len() > SHOWN {
                let label = if hidden > 0 { format!("Show {hidden} more") } else { "Show less".into() };
                body = body.child(
                    div()
                        .id(SharedString::from(format!("more-{}", group.title())))
                        .px(px(8.))
                        .py(px(8.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(TEXT_2)
                        .hover(|s| s.text_color(TEXT))
                        .child(label)
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            if !s.expanded.remove(&group) {
                                s.expanded.insert(group);
                            }
                            cx.notify();
                        })),
                );
            }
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
    use super::{Group, groups};
    use device::api::Info;

    fn info(name: &str, kind: &str, booted: bool) -> Info {
        Info {
            id: name.into(),
            name: name.into(),
            platform: if kind == "simulator" { "ios" } else { "android" }.into(),
            os: String::new(),
            booted,
            kind: kind.into(),
        }
    }

    #[test]
    fn devices_group_by_kind_with_an_empty_devices_group_to_say_how_to_connect_one() {
        let list = [info("iPhone 17", "simulator", true), info("Pixel 9", "emulator", false), info("iPad", "simulator", false)];
        let got: Vec<(Group, Vec<&str>)> = groups(&list, "").into_iter().map(|(g, ds)| (g, ds.iter().map(|d| d.name.as_str()).collect())).collect();
        assert_eq!(got, vec![(Group::Devices, vec![]), (Group::Simulators, vec!["iPhone 17", "iPad"]), (Group::Emulators, vec!["Pixel 9"])]);
    }

    #[test]
    fn a_filter_keeps_only_the_groups_with_a_match() {
        let list = [info("iPhone 17", "simulator", true), info("Pixel 9", "emulator", false)];
        let got = groups(&list, " pixel ");
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].0, got[0].1[0].name.as_str()), (Group::Emulators, "Pixel 9"));
    }
}
