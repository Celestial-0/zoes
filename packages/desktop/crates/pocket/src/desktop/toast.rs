use crate::add_to_chat::toast::added;
use crate::desktop::Desktop;
use crate::explorer::toast::{Notice, notice};
use crate::git_ui::pull_request::PrSide;
use crate::region::notify_after_draw;
use gpui_kit::*;
use theme::*;
use ui::Variant;
use workspace::Tab;

/// The pane tab strip's height.
const STRIP: f32 = 40.;
/// How long a toast telling a small result stays.
const TOLD_FOR: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Frame {
    pub over_chat: bool,
    pub deleting: Option<String>,
    pub added: Option<String>,
    pub tree: Option<Notice>,
}

pub(crate) enum ToastEvent {
    UndoTrash,
    UpdateHost(String),
}

/// What the error toast says, and the host its Update host button updates when updating that host would fix it.
#[derive(Debug, PartialEq)]
pub(crate) struct Failure {
    pub message: String,
    pub update: Option<String>,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { message, update: None }
    }
}

impl EventEmitter<ToastEvent> for Toasts {}

pub(crate) struct Toasts {
    error: Option<Failure>,
    /// A small result to tell, and how many were told before it, so only the newest one's timer takes it away.
    told: Option<(String, u64)>,
    pr: Entity<PrSide>,
    frame: Frame,
    /// Where the toasts that park a native page under them drew last, in the window.
    covering: Vec<Bounds<Pixels>>,
    _subs: Vec<Subscription>,
}

impl Toasts {
    pub(crate) fn new(pr: Entity<PrSide>, cx: &mut Context<Self>) -> Self {
        let _subs = vec![cx.observe(&pr, |_, _, cx| cx.notify())];
        Self { error: None, told: None, pr, frame: Frame::default(), covering: Vec::new(), _subs }
    }

    pub(crate) fn fail(&mut self, failure: Failure, cx: &mut Context<Self>) {
        self.error = Some(failure);
        cx.notify();
    }

    /// Shows `text` beside a check for a moment.
    pub(crate) fn tell(&mut self, text: String, cx: &mut Context<Self>) {
        let n = self.told.as_ref().map_or(0, |(_, n)| n + 1);
        self.told = Some((text, n));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOLD_FOR).await;
            this.update(cx, |t, cx| {
                if t.told.as_ref().is_some_and(|(_, m)| *m == n) {
                    t.told = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn told_toast(&self) -> Option<impl IntoElement + use<>> {
        let (text, n) = self.told.as_ref()?;
        let toast = self
            .float(ui::pop(div()).id(("told-toast", *n as usize)), if self.error.is_some() { 72. } else { 16. })
            .h(px(36.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(18.))
            .text_size(px(13.))
            .text_color(TEXT)
            .whitespace_nowrap()
            .child(icon("circle-check", 15., SUCCESS_TEXT))
            .child(text.clone());
        Some(toast.with_animation(("told-toast-in", *n as usize), Animation::new(MENU_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
    }

    pub(crate) fn covering(&self) -> &[Bounds<Pixels>] {
        &self.covering
    }

    pub(crate) fn clear_error(&mut self, cx: &mut Context<Self>) {
        if self.error.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn hand(&mut self, frame: Frame, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            notify_after_draw(cx);
        }
    }

    /// Floats `toast` `offset` in from the main area's bottom-right corner, or from its top-right under the pane strip while a chat shows, clear of the chat's composer.
    pub(crate) fn float<E: Styled>(&self, toast: E, offset: f32) -> E {
        let toast = toast.absolute().right(px(16.));
        if self.frame.over_chat { toast.top(px(STRIP + offset)) } else { toast.bottom(px(offset)) }
    }

    fn error_toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Failure { message, update } = self.error.as_ref()?;
        let mark =
            div().mt(px(1.)).size(px(18.)).flex().flex_none().items_center().justify_center().rounded(px(9.)).bg(FAILED).child(icon("x-bold", 9., WHITE));
        let dismiss = div()
            .id("error-toast-dismiss")
            .size(px(20.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_3))
            .child(icon("x", 12., TEXT_3))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_error(cx)));
        let update = update.clone().map(|id| {
            ui::button("error-toast-update", Variant::Secondary, None, "Update host").h(px(26.)).px(px(10.)).rounded(px(7.)).text_size(px(12.5)).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.clear_error(cx);
                    cx.emit(ToastEvent::UpdateHost(id.clone()));
                }),
            )
        });
        let toast = self
            .float(ui::pop(div()).id("error-toast"), if self.frame.deleting.is_some() { 56. } else { 16. })
            .w(px(300.))
            .pl(px(12.))
            .pr(px(10.))
            .py(px(11.))
            .flex()
            .items_start()
            .gap(px(10.))
            .rounded(px(14.))
            .occlude()
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(TEXT)
                    .child(message.clone())
                    .children(update),
            )
            .child(dismiss);
        Some(toast.with_animation("error-toast-in", Animation::new(MENU_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
    }

    /// Worktrees being deleted, floated under the error toast until their folders are gone from git.
    fn deleting_toast(&self) -> Option<impl IntoElement + use<>> {
        let label = self.frame.deleting.clone()?;
        let toast = self
            .float(ui::pop(div()), 16.)
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(10.))
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .whitespace_nowrap()
            .child(spinner("deleting-toast-spinner", 12., TEXT_3))
            .child(label);
        Some(toast.with_animation("deleting-toast-in", Animation::new(MENU_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
    }

    fn added_toast(&self) -> Option<impl IntoElement + use<>> {
        let toast = self.float(added(self.frame.added.as_deref()?), 16.);
        Some(toast.with_animation("added-toast-in", Animation::new(MENU_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
    }

    fn tree_toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let toast = self.float(notice(self.frame.tree.as_ref()?, cx)?, 16.);
        Some(toast.with_animation("tree-toast-in", Animation::new(MENU_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)))
    }

    fn pr_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // Updating PrSide from here counts as a write and rebuilds its readers, so skip it when nothing shows.
        if self.error.is_some() || self.pr.read(cx).notice.is_none() {
            return None;
        }
        let raised = self.frame.deleting.is_some() || self.frame.added.is_some();
        let toast = self.pr.update(cx, |p, cx| p.toast(cx))?;
        Some(self.float(toast, if raised { 56. } else { 16. }).with_animation(
            "pr-notice-in",
            Animation::new(std::time::Duration::from_millis(200)).with_easing(ui::ease::glide()),
            |d, t| d.opacity(t).mt(px(8. * (1. - t))).mb(px(-8. * (1. - t))),
        ))
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        // Only toasts that go on their own or can be closed park the page under them; deleting stays until git is done.
        let parking = div()
            .absolute()
            .inset_0()
            .on_children_prepainted(move |drawn, _, cx| {
                if this.upgrade().is_some_and(|t| t.read(cx).covering != drawn) {
                    let this = this.clone();
                    cx.defer(move |cx| {
                        this.update(cx, |t, cx| {
                            t.covering = drawn;
                            cx.notify();
                        })
                        .ok();
                    });
                }
            })
            .children(self.error_toast(cx))
            .children(self.told_toast())
            .children(self.added_toast())
            .children(self.tree_toast(cx))
            .children(self.pr_notice(cx));
        div().absolute().inset_0().children(self.deleting_toast()).child(parking)
    }
}

impl Desktop {
    /// Shows `message` as an error toast; inside Settings, in Settings' own stack, since the main view's isn't on screen there.
    pub(crate) fn fail(&self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.fail_with(message.into().into(), cx);
    }

    /// Shows `failure` as an error toast; inside Settings without its Update host button, as Hosts there updates hosts.
    pub(crate) fn fail_with(&self, failure: Failure, cx: &mut Context<Self>) {
        if self.screen == crate::desktop::chrome::Screen::Settings {
            let toast = crate::settings::toasts::Toast::failed(failure.message, None);
            return self.settings.update(cx, |s, cx| s.toast(toast, cx));
        }
        self.toasts.update(cx, |t, cx| t.fail(failure, cx));
    }

    /// Tells a small result in a toast with a check; inside Settings, in Settings' own stack.
    pub(crate) fn tell(&self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text = text.into();
        if self.screen == crate::desktop::chrome::Screen::Settings {
            return self.settings.update(cx, |s, cx| s.toast(crate::settings::toasts::Toast::tell(text), cx));
        }
        self.toasts.update(cx, |t, cx| t.tell(text, cx));
    }

    pub(crate) fn toasts_view(&self, cx: &mut Context<Self>) -> Entity<Toasts> {
        let shown = self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)).map(|w| w.shown()).unwrap_or_default();
        let frame = Frame {
            over_chat: over_chat(shown.iter().map(|(_, t)| *t), |t| self.chat_shown(t)),
            deleting: self.removals.label(),
            added: self.chat.read(cx).added().map(|p| self.agent_name(p)),
            tree: self.explorer.read(cx).notice.as_ref().map(|(n, _)| n.clone()),
        };
        self.toasts.update(cx, |t, cx| t.hand(frame, cx));
        self.toasts.clone()
    }

    pub(crate) fn on_toasts_event(&mut self, _: &Entity<Toasts>, ev: &ToastEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            ToastEvent::UndoTrash => _ = self.undo_trash(cx),
            ToastEvent::UpdateHost(id) => self.offer_update(id, window, cx),
        }
    }
}

/// Whether a chat shows in one of the `shown` tabs.
fn over_chat<'a>(shown: impl IntoIterator<Item = &'a Tab>, chat: impl Fn(&str) -> bool) -> bool {
    shown.into_iter().any(|t| matches!(t, Tab::Term(id) if chat(id)))
}

#[cfg(test)]
mod tests {
    use super::over_chat;
    use workspace::Tab;

    #[test]
    fn toasts_move_up_off_a_chat_on_screen() {
        let tabs = [Tab::Web(1), Tab::Term("t1".into())];
        assert!(over_chat(&tabs, |t| t == "t1"));
        assert!(!over_chat(&tabs, |_| false), "a terminal tab showing the terminal, not its chat, leaves them in the corner");
        assert!(!over_chat(&[Tab::Web(1)], |_| true));
    }
}
