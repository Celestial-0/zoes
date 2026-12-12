//! A bot's Connectors page: the MCP servers it has, each with Remove, and a form adding an HTTP one by address and
//! token, which a connector card in its chat opens with the name the bot asked for.

use agents::bots::BotInfo;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};
use theme::*;
use ui::Variant;

pub(crate) enum ConnectorEvent {
    Set { bot: String, name: String, config: Value, secrets: Value },
    Delete { bot: String, name: String },
}

/// What `bot.connector.set` takes for an HTTP server at `url`: a token goes in as a secret, sent as a bearer header.
pub(crate) fn http(url: &str, token: &str) -> Result<(Value, Value), &'static str> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("The address starts with https://");
    }
    let token = token.trim();
    if token.is_empty() {
        return Ok((json!({"type": "http", "url": url}), json!({})));
    }
    let bearer = if token.to_ascii_lowercase().starts_with("bearer ") { token.to_string() } else { format!("Bearer {token}") };
    Ok((json!({"type": "http", "url": url, "headers": {"Authorization": "{{secret:TOKEN}}"}}), json!({"TOKEN": bearer})))
}

pub(crate) struct ConnectorsView {
    bot: Option<BotInfo>,
    name: Entity<InputState>,
    url: Entity<InputState>,
    token: Entity<InputState>,
    error: Option<&'static str>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ConnectorEvent> for ConnectorsView {}

impl ConnectorsView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let (name, url, token) =
            (field("Name, as linear", window, cx), field("https://mcp.example.com/mcp", window, cx), field("Token (optional)", window, cx));
        let subs = [&name, &url, &token]
            .map(|input| {
                cx.subscribe(input, |this, _, ev: &InputEvent, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.add(cx);
                    }
                    this.error = None;
                    cx.notify();
                })
            })
            .into();
        Self { bot: None, name, url, token, error: None, _subs: subs }
    }

    pub(crate) fn set(&mut self, bot: &BotInfo, cx: &mut Context<Self>) {
        if self.bot.as_ref() != Some(bot) {
            self.bot = Some(bot.clone());
            cx.notify();
        }
    }

    /// Opens the form on connector `name`, which the bot asked for.
    pub(crate) fn ask_for(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        self.url.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(bot) = &self.bot else { return };
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error = Some("Name the connector");
            return cx.notify();
        }
        match http(&self.url.read(cx).value(), &self.token.read(cx).value()) {
            Ok((config, secrets)) => cx.emit(ConnectorEvent::Set { bot: bot.id.clone(), name, config, secrets }),
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
}

impl Render for ConnectorsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(bot) = self.bot.clone() else { return div() };
        let rows: Vec<Div> = bot
            .connectors
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let (id, named) = (bot.id.clone(), name.clone());
                let remove = ui::button(("bot-connector-remove", i), Variant::Ghost, None, "Remove")
                    .h(px(26.))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ConnectorEvent::Delete { bot: id.clone(), name: named.clone() })));
                div()
                    .h(px(44.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when(i > 0, |d| d.border_t(px(0.5)).border_color(HAIRLINE))
                    .child(icon("link", 14., TEXT_2))
                    .child(div().flex_1().text_size(px(13.)).text_color(TEXT).child(name.clone()))
                    .child(ui::tag("Connected"))
                    .child(remove)
            })
            .collect();
        let list = if rows.is_empty() {
            div().px(px(16.)).py(px(14.)).text_size(px(13.)).text_color(TEXT_2).child(format!("{} has no connectors yet.", bot.name))
        } else {
            div().flex().flex_col().children(rows)
        };
        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(ui::field_label(label))
                .child(ui::field_box().h(px(34.)).child(Input::new(input).appearance(false).flex_1()))
        };
        let add = ui::button("bot-connector-add", Variant::Primary, Some("plus"), "Add connector")
            .h(px(28.))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add(cx)));
        let form = div()
            .px(px(16.))
            .py(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Add an MCP server"))
            .child(field("Name", &self.name))
            .child(field("Address", &self.url))
            .child(field("Token", &self.token))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(add)
                    .children(self.error.map(|e| div().text_size(px(12.)).text_color(FAILED_TEXT).child(e)))
                    .when(self.error.is_none(), |d| d.child(div().text_size(px(12.)).text_color(TEXT_3).child("The token is kept as a secret on this Mac."))),
            );
        let card = || div().rounded(px(14.)).bg(SURFACE).shadow(vec![ui::ring(HAIRLINE, 1.)]).overflow_hidden();
        div().flex().flex_col().gap(px(16.)).child(card().child(list)).child(card().child(form))
    }
}

#[cfg(test)]
mod tests {
    use super::http;
    use serde_json::json;

    #[test]
    fn an_http_connector_sends_its_token_as_a_secret_bearer_header_as_the_golden_does() {
        let want: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/bot_connector_set.json")).unwrap();
        let (config, secrets) = http(" https://mcp.linear.app/mcp ", "lin_123").unwrap();
        assert_eq!((config, secrets), (want["config"].clone(), want["secrets"].clone()));
        assert_eq!(http("https://x.dev/mcp", "").unwrap(), (json!({"type": "http", "url": "https://x.dev/mcp"}), json!({})));
        assert!(http("mcp.linear.app", "").is_err());
    }
}
