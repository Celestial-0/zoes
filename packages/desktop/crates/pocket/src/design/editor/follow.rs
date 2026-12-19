//! The agent's pointer in the pane: where the agent says it is working, resolved in the page and drawn there.
//! The pointer is drawn inside the page and glides on its own, so the pane notifies only when something changes
//! in what it shows, never per frame.

use super::Editor;
use agents::design::agent::Activity;
use agents::design::follow::{self, Ended, Page, Plan, Why};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use std::time::Duration;
use theme::*;
use web::design::{Viewport, aim};

/// How long the page gets to answer a measure.
const MEASURE_WITHIN: Duration = Duration::from_secs(2);

/// The page settles after its viewport changes before it is measured again.
const SETTLE: Duration = Duration::from_millis(150);

/// What the page was last told about the pointer.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) enum Aim {
    /// Nothing is drawn.
    #[default]
    None,
    /// The page is being asked where `selector` is, in page instance `page`.
    Measuring { selector: String, page: u64 },
    /// The pointer is on `selector`.
    At(String),
    /// The page has no one element for `selector`.
    Missing(String),
}

impl Aim {
    /// Whether this already is, or is on its way to being, the answer to `selector` in page instance `now`.
    fn serves(&self, selector: &str, now: u64) -> bool {
        match self {
            Self::Measuring { selector: s, page } => s == selector && *page == now,
            Self::At(s) | Self::Missing(s) => s == selector,
            Self::None => false,
        }
    }
}

impl Editor {
    /// An activity of the chat this design is bound to, which the gate took.
    pub(crate) fn agent_activity(&mut self, a: &Activity, name: &str, cx: &mut Context<Self>) {
        self.follow_name = name.into();
        if self.follow.activity(a) == Ended::Failed {
            self.notice = Some(format!("{name} couldn't finish its work on this design."));
        }
        self.follow_sync(cx);
    }

    /// The pane's tab closed with work still in it: the agent's pointer goes, as nothing shows it.
    pub(crate) fn follow_clear(&mut self, cx: &mut Context<Self>) {
        if self.follow.working() || self.aim != Aim::None {
            self.follow.clear();
            self.follow_sync(cx);
        }
    }

    pub(super) fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let paused = !self.follow.paused();
        self.follow.set_paused(paused);
        self.follow_sync(cx);
    }

    /// Brings the page's pointer in line with the follow: draws it where the agent works, or takes it away.
    pub(super) fn follow_sync(&mut self, cx: &mut Context<Self>) {
        self.follow.set_picked(self.selected.is_some());
        let plan = self.follow.plan(Page { rev: self.editing.rev(), ready: self.ready });
        match plan {
            _ if self.capturing => {}
            Plan::Aim(selector) if !self.aim.serves(&selector, self.page_gen) => self.measure(selector, cx),
            Plan::Aim(_) => {}
            Plan::Idle | Plan::Quiet(_) => self.put_down(),
        }
        cx.notify();
    }

    fn put_down(&mut self) {
        if self.aim != Aim::None {
            self.aim = Aim::None;
            if let Some(surface) = &self.surface {
                surface.clear_pointer();
            }
        }
    }

    fn measure(&mut self, selector: String, cx: &mut Context<Self>) {
        let Some(surface) = self.surface.clone() else { return };
        let (page, viewport) = (self.page_gen, self.device.viewport());
        self.aim = Aim::Measuring { selector: selector.clone(), page };
        cx.spawn(async move |this, cx| {
            let measured = surface.measure(std::slice::from_ref(&selector), MEASURE_WITHIN).await;
            this.update(cx, |e, cx| e.aimed(page, selector, viewport, measured.ok().and_then(|m| m.first().copied()), cx)).ok();
        })
        .detach();
    }

    /// The page answered where the element is. An answer about a page instance or a target the follow has left is dropped.
    fn aimed(&mut self, page: u64, selector: String, viewport: Viewport, found: Option<web::design::Measure>, cx: &mut Context<Self>) {
        if self.aim != (Aim::Measuring { selector: selector.clone(), page }) {
            return;
        }
        let target = found.and_then(|m| aim(&m, viewport));
        match (target, &self.surface) {
            (Some(bounds), Some(surface)) => {
                surface.pointer_to(&self.follow_name, bounds, cx.reduce_motion());
                self.aim = Aim::At(selector);
            }
            _ => {
                self.aim = Aim::Missing(selector);
                if let Some(surface) = &self.surface {
                    surface.clear_pointer();
                }
            }
        }
        cx.notify();
    }

    /// A page was loaded: nothing of the last one's pointer is in it, and it can be measured once it is laid out.
    pub(super) fn follow_page_loaded(&mut self) {
        self.page_gen += 1;
        self.ready = false;
        self.aim = Aim::None;
    }

    /// The page is laid out: a pointer waiting for it is drawn.
    pub(super) fn follow_page_ready(&mut self, cx: &mut Context<Self>) {
        self.ready = true;
        self.follow_sync(cx);
    }

    /// The viewport changed: where the element is has moved, so it is asked for again once the page has settled.
    pub(super) fn follow_resized(&mut self, cx: &mut Context<Self>) {
        if !self.follow.working() {
            return;
        }
        self.put_down();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update(cx, |e, cx| e.follow_sync(cx)).ok();
        })
        .detach();
    }

    /// In a capture of the window, where no native page shows, the element the pointer is on, for the picture of the page to draw it.
    pub(super) fn pointed(&self) -> Option<web::design::Pointing> {
        match self.follow.plan(Page { rev: self.editing.rev(), ready: true }) {
            Plan::Aim(selector) => Some(web::design::Pointing { name: self.follow_name.clone(), selector }),
            _ => None,
        }
    }

    /// The line the header says while an agent works, and the trouble it has finding what it named.
    pub(super) fn follow_line(&self) -> Option<String> {
        let phase = self.follow.phase()?;
        let plan = self.follow.plan(Page { rev: self.editing.rev(), ready: self.ready });
        let why = if let Plan::Quiet(why) = plan { Some(why) } else { None };
        let found = !matches!(self.aim, Aim::Missing(_));
        Some(follow::status(&self.follow_name, phase, self.follow.selector(), found, why.filter(|w| matches!(w, Why::Paused | Why::Picked))))
    }

    pub(super) fn follow_chip(&self, cx: &mut Context<Self>) -> Option<Div> {
        let line = self.follow_line()?;
        let paused = self.follow.paused();
        let label = if paused { "Resume following" } else { "Pause following" };
        let button = ui::icon_button_sized("design-follow", if paused { "play" } else { "status-paused" }, 24., TEXT_2)
            .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_follow(cx)));
        Some(
            div().min_w_0().flex().items_center().gap(px(2.)).child(div().min_w_0().truncate().text_size(px(12.)).text_color(ACCENT).child(line)).child(button),
        )
    }
}
