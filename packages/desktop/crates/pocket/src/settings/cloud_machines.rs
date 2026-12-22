use super::machines::{Glyph, Item, Line, Who, chip, grid_row, more};
use super::ssh_hosts::Other;
use super::{Settings, SettingsEvent};
use crate::util::now_ms;
use agents::cloud::relay::{Dot, machine_line};
use gpui_kit::*;
use i18n::t;

fn dot_glyph(dot: Dot) -> Glyph {
    match dot {
        Dot::Live => Glyph::Done,
        Dot::Waiting => Glyph::Working,
        Dot::Off => Glyph::Needs,
    }
}

impl Settings {
    /// An account machine this Mac dials on the network: how it's doing, and Reconnect. When it can't be reached, the
    /// line says what to do about it.
    pub(super) fn cloud_row(&self, n: usize, cx: &mut Context<Self>) -> Other {
        let row = &self.side.cloud_hosts[n];
        let m = &row.machine;
        let line = machine_line(m, row.reach.as_ref(), row.sessions, now_ms());
        let host = m.host_id.clone();
        let reconnect = Item::new(t("Reconnect"), move |_, cx| cx.emit(SettingsEvent::ReconnectCloud(host.clone())));
        let owner = format!("cloud:{}", m.host_id);
        let index = self.side.hosts.rows.len() + 1 + n;
        let who = Who {
            id: SharedString::from(format!("machine-cloud-{}", m.host_id)),
            icon: "machine-server",
            name: m.name.clone(),
            glyph: dot_glyph(line.dot),
            line: line.advice.unwrap_or(line.text),
        };
        let online = line.dot == Dot::Live;
        let line = Line {
            who,
            meters: self.row_meters(&m.host_id, online),
            access: vec![chip("Zoes Cloud")],
            actions: Some(more(index, owner, &m.name, vec![reconnect], self, cx)),
        };
        (grid_row(line).id(("machine-cloud", n)), Vec::new(), false)
    }
}
