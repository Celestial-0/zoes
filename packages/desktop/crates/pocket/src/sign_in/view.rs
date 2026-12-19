use super::{Attempt, Gate, Provider, SignIn, dither, still_skipped};
use crate::desktop::Desktop;
use agents::cloud::{Account, Stage};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;
use theme::{icon, spinner};

const WINDOW: u32 = 0x121212;
const DITHER_BG: u32 = 0x121214;
const INK: u32 = 0xebebeb;
const INK_2: u32 = 0xa1a1a1;
const INK_3: u32 = 0x818181;
const FAILED: u32 = 0xe5484d;
const VIOLET: u32 = 0x8a7ac8;
const MINT: u32 = 0x7fe0c4;
const FILL: u32 = 0xebebeb0d;
const FILL_HOVER: u32 = 0xebebeb14;
const LINE: u32 = 0xebebeb24;
const LINE_SOFT: u32 = 0xebebeb14;
const FRAME_EVERY: Duration = Duration::from_millis(33);
const TERMS: &str = "https://zoes.dev/terms";
const PRIVACY: &str = "https://zoes.dev/privacy";

fn ink(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn alpha(hex: u32) -> Hsla {
    rgba(hex).into()
}

impl Desktop {
    pub(crate) fn sync_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Gate {
        let (offered, said_hello) = (self.agents.cloud_offered(), self.agents.said_hello());
        let skipped = self.store.account_skipped;
        let gate = self.with_sign_in(cx, |sign_in, account| sign_in.sync(account, offered, said_hello, skipped));
        if gate == Gate::SignIn {
            self.cut_texture(window, cx);
        } else {
            self.with_sign_in(cx, |sign_in, _| {
                sign_in.drive = None;
                sign_in.cut_for = (0, 0, 0);
            });
        }
        gate
    }

    fn with_sign_in<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut SignIn, &Account) -> R) -> R {
        self.settings.update(cx, |s, _| f(&mut s.sign_in, &s.cloud))
    }

    fn cut_texture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let panel = window.viewport_size();
        let cut = ((f32::from(panel.width) / 2. * scale).round() as u32, (f32::from(panel.height) * scale).round() as u32, dither::cell_px(scale));
        if cut == self.settings.read(cx).sign_in.cut_for || cut.0 == 0 || cut.1 == 0 {
            return;
        }
        let (width, height, cell) = cut;
        if cx.reduce_motion() || self.capturing {
            let still = Arc::new(dither::frame(width, height, cell, STILL_AT));
            self.with_sign_in(cx, |sign_in, _| {
                (sign_in.cut_for, sign_in.drive, sign_in.texture) = (cut, None, Some(still));
            });
            return;
        }
        let since = self.settings.read(cx).sign_in.since;
        let drive = cx.spawn(async move |this, cx| {
            loop {
                let t = since.elapsed().as_secs_f64();
                let frame = cx.background_spawn(async move { dither::frame(width, height, cell, t) }).await;
                if this
                    .update(cx, |d, cx| {
                        d.with_sign_in(cx, |sign_in, _| sign_in.texture = Some(Arc::new(frame)));
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(FRAME_EVERY).await;
            }
        });
        self.with_sign_in(cx, |sign_in, _| (sign_in.cut_for, sign_in.drive) = (cut, Some(drive)));
    }

    pub(crate) fn sign_in_view(&mut self, gate: Gate, cx: &mut Context<Self>) -> Option<AnyElement> {
        match gate {
            Gate::Open => None,
            Gate::Hold => Some(div().absolute().inset_0().bg(theme::window_fill()).into_any_element()),
            Gate::SignIn => Some(self.sign_in_screen(cx).into_any_element()),
        }
    }

    pub(crate) fn pick_provider(&mut self, provider: Provider, cx: &mut Context<Self>) {
        self.with_sign_in(cx, |sign_in, _| sign_in.attempt = Attempt::Starting(provider));
        self.cloud_ask(agents::cloud::Verb::Login, cx);
    }

    pub(crate) fn continue_without_account(&mut self, cx: &mut Context<Self>) {
        self.with_sign_in(cx, |sign_in, _| sign_in.attempt = Attempt::Idle);
        self.store.account_skipped = true;
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn end_skip_once_signed_in(&mut self, cx: &mut Context<Self>) {
        let skipped = still_skipped(self.store.account_skipped, &self.settings.read(cx).cloud);
        if skipped != self.store.account_skipped {
            self.store.account_skipped = skipped;
            self.save_soon(cx);
        }
    }

    fn cancel_cloud_sign_in(&mut self, cx: &mut Context<Self>) {
        self.with_sign_in(cx, |sign_in, _| sign_in.attempt = Attempt::Cancelling);
        self.cloud_ask(agents::cloud::Verb::Cancel, cx);
    }

    pub(crate) fn sign_in_link(&self, link: &str, cx: &Context<Self>) -> String {
        self.settings.read(cx).sign_in.attempt.provider().map_or_else(|| link.to_string(), |p| p.link(link))
    }

    fn signed_out_notice(&self, cx: &Context<Self>) -> Option<Div> {
        let cloud = &self.settings.read(cx).cloud;
        let notice = cloud.notice(None)?;
        let line = agents::cloud::signed_out_line(notice.by.as_deref()?, cloud.device_name(), notice.at, &chrono::Local);
        Some(banner(&line, "Sign in again to continue."))
    }

    fn sign_in_screen(&mut self, cx: &mut Context<Self>) -> Div {
        let (attempt, texture) = {
            let sign_in = &self.settings.read(cx).sign_in;
            (sign_in.attempt.clone(), sign_in.texture.clone())
        };
        let picking = attempt.picking();
        let mut buttons = Vec::new();
        for p in Provider::ALL {
            buttons.push(self.provider_button(p, &attempt, picking, cx));
        }
        let lead = match &attempt {
            Attempt::Failed { provider, reason } => Some(failure(*provider, reason.as_deref())),
            Attempt::Idle => self.signed_out_notice(cx),
            _ => None,
        };
        let foot = match &attempt {
            Attempt::Starting(_) | Attempt::Waiting(_) | Attempt::Cancelling => self.waiting_note(&attempt, cx).into_any_element(),
            _ => div()
                .flex()
                .flex_col()
                .items_center()
                .child(note("Signing in creates your account."))
                .child(
                    quiet_button("sign-in-skip", "Continue without an account")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.continue_without_account(cx))),
                )
                .into_any_element(),
        };
        let main = div()
            .relative()
            .w_1_2()
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(340.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .child(crate::mascot::app_icon(64.))
                    .child(
                        div().mt(px(24.)).text_size(px(30.)).line_height(px(36.)).font_weight(FontWeight::BOLD).text_color(ink(INK)).child("Sign in to Zoes"),
                    )
                    .child(div().mt(px(32.)).w_full().flex().flex_col().gap(px(10.)).children(lead).children(buttons))
                    .child(div().mt(px(16.)).child(foot)),
            )
            .child(self.legal(cx));
        let texture = div()
            .relative()
            .w_1_2()
            .h_full()
            .flex_none()
            .overflow_hidden()
            .child(div().absolute().left_0().top_0().bottom_0().w(px(1.)).bg(alpha(LINE_SOFT)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if let Some(frame) = &texture {
                            paint(frame, bounds, window);
                        }
                    },
                )
                .size_full(),
            );
        let drag = crate::desktop::chrome::drag_area(div().absolute().top_0().left_0().right_0().h(px(40.)));
        div().absolute().inset_0().flex().bg(ink(WINDOW)).text_color(ink(INK)).child(main).child(texture).child(drag)
    }

    fn provider_button(&mut self, provider: Provider, attempt: &Attempt, picking: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = attempt.provider() == Some(provider) && !picking;
        let dimmed = !picking && !chosen;
        let mark: AnyElement = if chosen && !matches!(attempt, Attempt::Cancelling) {
            spinner(format!("sign-in-{}", provider.name()), 16., ink(INK)).into_any_element()
        } else {
            mark(provider)
        };
        div()
            .id(format!("sign-in-{}", provider.name()))
            .h(px(48.))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .rounded(px(8.))
            .bg(alpha(FILL))
            .border_1()
            .border_color(alpha(LINE))
            .text_size(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink(INK))
            .when(dimmed, |b| b.opacity(0.4))
            .when(picking, |b| {
                b.cursor_pointer().hover(|s| s.bg(alpha(FILL_HOVER))).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_provider(provider, cx)))
            })
            .child(mark)
            .child(format!("Continue with {}", provider.name()))
    }

    fn waiting_note(&mut self, attempt: &Attempt, cx: &mut Context<Self>) -> Div {
        let (head, line) = match attempt {
            Attempt::Starting(_) => ("Opening your browser…".to_string(), String::new()),
            Attempt::Cancelling => ("Cancelling…".to_string(), String::new()),
            _ => (
                "Waiting for your browser…".to_string(),
                match attempt.provider() {
                    Some(p) => format!("Finish signing in with {} in the tab that opened.", p.name()),
                    None => "Finish signing in, in the tab that opened.".to_string(),
                },
            ),
        };
        let cancel = matches!(attempt, Attempt::Waiting(_) | Attempt::Starting(_))
            .then(|| quiet_button("sign-in-cancel", "Cancel").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_cloud_sign_in(cx))));
        let code = match self.settings.read(cx).cloud.stage() {
            Stage::Pending(p) if matches!(attempt, Attempt::Waiting(_)) => Some(code_boxes(&p.user_code)),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .children(code)
            .child(div().text_size(px(13.)).line_height(px(18.)).text_color(ink(INK)).child(head))
            .when(!line.is_empty(), |d| d.child(note(line)))
            .children(cancel)
    }

    fn legal(&mut self, cx: &mut Context<Self>) -> Div {
        let link = |id: &'static str, label: &'static str, url: &'static str, cx: &mut Context<Self>| {
            div()
                .id(id)
                .cursor_pointer()
                .hover(|s| s.text_color(ink(INK_2)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_link(url, cx)))
                .child(label)
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(28.))
            .flex()
            .justify_center()
            .gap(px(8.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(ink(INK_3))
            .child(link("sign-in-terms", "Terms", TERMS, cx))
            .child("\u{b7}")
            .child(link("sign-in-privacy", "Privacy", PRIVACY, cx))
    }
}

const STILL_AT: f64 = 3.;

fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).line_height(px(17.)).text_color(ink(INK_3)).child(text.into())
}

fn quiet_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div().id(id).mt(px(16.)).cursor_pointer().text_size(px(13.)).text_color(ink(INK_2)).hover(|s| s.text_color(ink(INK))).child(label)
}

/// The sign-in screen stays dark whatever the theme, so these don't use `ui::code_boxes`, and they fit its 340px column.
fn code_boxes(code: &str) -> Div {
    let letter = |c: char| {
        div()
            .size(px(40.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .bg(alpha(FILL))
            .border_1()
            .border_color(alpha(LINE))
            .font_family(theme::MONO)
            .text_size(px(20.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink(INK))
            .child(c.to_string())
    };
    let mut row = div().mb(px(16.)).flex().items_center().gap(px(8.));
    for (i, group) in code.split('-').enumerate() {
        if i > 0 {
            row = row.child(div().w(px(10.)).flex().justify_center().text_color(ink(INK_3)).child("\u{2013}"));
        }
        row = row.children(group.chars().map(letter));
    }
    row
}

fn failure(provider: Option<Provider>, reason: Option<&str>) -> Div {
    let what = provider.map_or("Couldn’t sign in.".to_string(), |p| format!("Couldn’t sign in with {}.", p.name()));
    let why = reason.map_or("The sign-in was cancelled or timed out. Try again, or pick another way.", |r| r);
    banner(&what, why)
}

fn banner(what: &str, why: &str) -> Div {
    let (lead, text) = (what.len(), format!("{what} {why}"));
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(px(10.))
        .px(px(14.))
        .py(px(12.))
        .mb(px(10.))
        .rounded(px(8.))
        .bg(alpha(FILL))
        .border_1()
        .border_color(alpha(LINE_SOFT))
        .text_align(TextAlign::Left)
        .text_size(px(13.))
        .line_height(px(20.))
        .child(div().mt(px(7.)).size(px(6.)).flex_none().rounded_full().bg(ink(FAILED)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(ink(INK_2))
                .child(StyledText::new(text).with_highlights([(0..lead, HighlightStyle { color: Some(ink(INK)), ..Default::default() })])),
        )
}

fn mark(provider: Provider) -> AnyElement {
    match provider {
        Provider::Apple => div().mt(px(-2.)).child(icon("apple", 17., ink(INK))).into_any_element(),
        Provider::GitHub => icon("github-mark", 18., ink(INK)).into_any_element(),
        Provider::Google => div()
            .relative()
            .size(px(18.))
            .flex_none()
            .children(
                [("google-yellow", 0xffc107), ("google-red", 0xff3d00), ("google-green", 0x4caf50), ("google-blue", 0x1976d2)]
                    .map(|(name, hex)| icon(name, 18., ink(hex)).absolute().top_0().left_0()),
            )
            .into_any_element(),
    }
}

fn paint(frame: &dither::Frame, bounds: Bounds<Pixels>, window: &mut Window) {
    let cell = dither::cell_px(window.scale_factor()) as f32 / window.scale_factor();
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let at = |col: u16, row: u16| (left + f32::from(col) * cell + cell / 2., top + f32::from(row) * cell + cell / 2.);
    let disc =
        |(x, y): (f32, f32), r: f32, color: Hsla| fill(Bounds::new(point(px(x - r), px(y - r)), size(px(2. * r), px(2. * r))), color).corner_radii(px(r));
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.paint_quad(fill(bounds, ink(DITHER_BG)));
        window.paint_layer(bounds, |window| {
            for d in &frame.dots {
                let color: Hsla = rgba(VIOLET << 8 | u32::from(d.alpha)).into();
                window.paint_quad(disc(at(d.col, d.row), cell * 0.32, color));
            }
            for g in &frame.glints {
                let color: Hsla = rgba(MINT << 8 | (255. * (0.15 + 0.8 * g.lift)).round() as u32).into();
                window.paint_quad(disc(at(g.col, g.row), cell * (0.28 + 0.2 * g.lift), color));
            }
        });
    });
}
