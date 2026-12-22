use crate::browser::Browser;
use crate::desktop::Desktop;
use crate::desktop::chrome::{id, state};
use crate::status::Status;
use crate::util::basename;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{self, dot};
use workspace::{Doc, Panel, Tab};

impl Desktop {
    /// A page's tab name, with the host's name when its `localhost` is a host's.
    fn web_label(&self, b: &Browser) -> String {
        let label = b.label();
        let Some(reach) = &b.reach else { return label.to_string() };
        let host = self.fleet.hosts.list.iter().find(|h| h.id == reach.host).map_or(reach.host.as_str(), |h| h.name.as_str());
        format!("{label} \u{b7} {host}")
    }

    /// What a tab is called: a doc's file name, a page's title, an agent's conversation title else its name, a terminal's running command else its label.
    pub(super) fn tab_text(&self, tab: &Tab, cx: &App) -> String {
        match tab {
            Tab::Web(id) => self.browsers.tabs.get(id).map_or_else(String::new, |b| self.web_label(b)),
            Tab::Design { host_id, design_id } => self.design_label(host_id, design_id, cx),
            Tab::Doc(Doc::File(p) | Doc::Diff(p)) => basename(p),
            Tab::Doc(Doc::CommitFile { sha, path }) => format!("{} ({})", basename(path), git::short_sha(sha)),
            Tab::Doc(Doc::PrFile { path, .. }) => format!("{} (PR)", basename(path)),
            Tab::Doc(Doc::CompareFile { against, path }) if git::compare::range(against).is_some() => format!("{} (turn)", basename(path)),
            Tab::Doc(Doc::CompareFile { against, path }) => format!("{} (vs {against})", basename(path)),
            Tab::Doc(Doc::Commit(sha)) => git::short_sha(sha).to_string(),
            Tab::Panel(panel) => panel_label(*panel).to_string(),
            Tab::Term(term) => match self.summary(term) {
                Some(a) if !a.title.is_empty() => a.title.clone(),
                Some(_) if self.is_sidechat(term) => panel_label(Panel::Sidechat).into(),
                Some(a) => self.agent_name(&a.provider),
                None => self.terminals.read(cx).sessions.get(term).and_then(|s| s.busy()).map_or_else(|| self.pane_label(term, cx), str::to_string),
            },
        }
    }

    /// The number a panel's tab carries: the sessions that need you.
    pub(super) fn panel_count(&self, panel: Panel, cx: &App) -> usize {
        match panel {
            Panel::Sessions => self.sessions_matching("", cx).iter().filter(|c| c.status == Status::NeedsYou).count(),
            _ => 0,
        }
    }

    pub(super) fn tab_lead(&self, tab: &Tab, preview: bool, selected: bool, cx: &App) -> Lead {
        let text = || self.tab_text(tab, cx);
        let kind = match tab {
            Tab::Panel(Panel::Changes) => Kind::Panel {
                icon: panel_icon(Panel::Changes),
                tint: None,
                text: text(),
                count: 0,
                totals: self.repo(cx).filter(|r| !r.files.is_empty()).map(|r| r.totals),
                failing: false,
            },
            Tab::Panel(Panel::PullRequest) => {
                let pr = self.place(cx).and_then(|tree| self.prs.get(&tree));
                let (icon, tint) =
                    pr.map(crate::git_ui::pull_requests::glyph).map_or((panel_icon(Panel::PullRequest), None), |(icon, tint)| (icon, Some(tint)));
                let failing = pr.is_some_and(|pr| pr.checks.failed > 0);
                Kind::Panel { icon, tint, text: text(), count: 0, totals: None, failing }
            }
            Tab::Panel(panel) => {
                Kind::Panel { icon: panel_icon(*panel), tint: None, text: text(), count: self.panel_count(*panel, cx), totals: None, failing: false }
            }
            Tab::Web(id) => {
                let b = self.browsers.tabs.get(id);
                Kind::Web { id: *id, loading: b.is_some_and(|b| b.loading), sim: b.is_some_and(|b| b.sim), text: text() }
            }
            Tab::Design { .. } => Kind::Design { text: text() },
            Tab::Doc(Doc::Commit(_)) => Kind::Commit { text: text() },
            Tab::Doc(doc @ (Doc::File(path) | Doc::Diff(path) | Doc::CommitFile { path, .. } | Doc::PrFile { path, .. } | Doc::CompareFile { path, .. })) => {
                let totals = match doc {
                    Doc::Diff(p) => self.repo(cx).and_then(|r| r.files.iter().find(|f| f.path == *p)).map(|f| (f.added, f.removed)),
                    _ => None,
                };
                let unsaved = matches!(doc, Doc::File(p) if self.preview.read(cx).dirty(p));
                Kind::File { path: path.clone(), text: text(), totals, unsaved }
            }
            Tab::Term(term) => match self.summary(term) {
                Some(a) => Kind::Agent {
                    agent: a.id.clone(),
                    provider: a.provider.clone(),
                    glyph: if self.is_sidechat(term) { panel_icon(Panel::Sidechat) } else { "session" },
                    name: text(),
                    state: Status::of(a).map(|s| state(s, 0, 0)),
                    still: cx.reduce_motion(),
                },
                None => {
                    let mark = match self.terminals.read(cx).sessions.get(term) {
                        Some(s) if s.failed() => Some(Mark::Failed),
                        Some(s) if s.busy().is_some() => Some(Mark::Busy),
                        _ => None,
                    };
                    Kind::Shell { text: text(), mark }
                }
            },
        };
        Lead { kind, preview, selected }
    }
}

pub(crate) fn panel_label(panel: Panel) -> &'static str {
    i18n::t(match panel {
        Panel::Sessions => "Sessions",
        Panel::Files => "Files",
        Panel::Changes => "Changes",
        Panel::PullRequest => "Pull request",
        Panel::Browser => "Browser",
        Panel::Terminal => "Terminal",
        Panel::Simulator => "Simulator",
        Panel::Sidechat => "Sidechat",
    })
}

pub(crate) fn panel_icon(panel: Panel) -> &'static str {
    match panel {
        Panel::Sessions => "sessions",
        Panel::Files => "copy",
        Panel::Changes => "branch",
        Panel::PullRequest => "github",
        Panel::Browser => "globe",
        Panel::Terminal => "terminal",
        Panel::Simulator => "phone",
        Panel::Sidechat => "sidechat",
    }
}

pub(crate) struct Lead {
    kind: Kind,
    preview: bool,
    selected: bool,
}

enum Kind {
    Web {
        id: u64,
        loading: bool,
        sim: bool,
        text: String,
    },
    Commit {
        text: String,
    },
    Design {
        text: String,
    },
    File {
        path: String,
        text: String,
        totals: Option<(usize, usize)>,
        unsaved: bool,
    },
    Agent {
        agent: String,
        provider: String,
        glyph: &'static str,
        name: String,
        state: Option<ui::State>,
        still: bool,
    },
    Shell {
        text: String,
        mark: Option<Mark>,
    },
    /// `tint` colours the icon (a PR's state); `failing` marks a PR whose checks fail.
    Panel {
        icon: &'static str,
        tint: Option<Token>,
        text: String,
        count: usize,
        totals: Option<(usize, usize)>,
        failing: bool,
    },
}

enum Mark {
    Failed,
    Busy,
}

impl Lead {
    /// The tab's face; `compact` keeps only its lead, for a strip too narrow for labels.
    pub(super) fn view(self, compact: bool) -> Div {
        let Self { kind, preview, selected } = self;
        let ink = if selected { TEXT } else { TEXT_2 };
        let row = div().flex().items_center().gap(px(6.));
        let lead = |el: AnyElement| div().flex_none().flex().child(el);
        let label = |text: String| (!compact).then(|| div().flex_1().truncate().child(text));
        let count = |n: usize| (!compact && n > 0).then(|| div().flex_none().text_size(px(11.)).text_color(TEXT_3).child(n.to_string()));
        match kind {
            Kind::Web { id, loading, sim, text } => {
                let glyph = if sim { "phone" } else { "globe" };
                let icon = if loading { spinner(format!("tab-loading:{id}"), 13., ink).into_any_element() } else { icon(glyph, 14., ink).into_any_element() };
                row.child(lead(icon)).children(label(text))
            }
            Kind::Design { text } => row.child(lead(icon("pen-tool", 14., INDIGO).into_any_element())).children(label(text)),
            Kind::Commit { text } => {
                row.child(lead(icon("diff-multiple", 14., ink).into_any_element())).children(label(text).map(|l| l.when(preview, |d| d.italic())))
            }
            Kind::File { path, text, totals, unsaved } => row
                .child(lead(file_icon(&path, false, false, 14.).into_any_element()))
                .children(label(text).map(|l| l.when(preview, |d| d.italic())))
                .children(totals.filter(|_| !compact).map(|(added, removed)| ui::meta_diff(added, removed, 11.)))
                .children((unsaved && !compact).then(|| dot(6., TEXT_2))),
            Kind::Agent { agent, provider, glyph, name, state, still } => match ui::status_mark(id(format!("tab-mark:{agent}")), state, still) {
                Some(mark) if compact => row.child(lead(mark)),
                None if compact => row.child(lead(provider_icon(&provider, 14., ink).into_any_element())),
                mark => row.child(lead(icon(glyph, 14., ink).into_any_element())).children(label(name)).children(mark.map(lead)),
            },
            Kind::Panel { icon: name, tint, text, count: n, totals, failing } => row
                .child(lead(icon(name, 14., tint.unwrap_or(ink)).into_any_element()))
                .children(label(text))
                .children(count(n))
                .children(totals.filter(|_| !compact).map(|(added, removed)| ui::meta_diff(added, removed, 11.)))
                .children((failing && !compact).then(|| dot(6., FAILED))),
            Kind::Shell { text, mark } => {
                let mark = mark.filter(|_| !compact).map(|mark| match mark {
                    Mark::Failed => icon("x", 12., FAILED).into_any_element(),
                    Mark::Busy => dot(6., ACCENT).into_any_element(),
                });
                row.child(lead(icon("terminal", 14., ink).into_any_element())).children(label(text)).children(mark)
            }
        }
    }
}
