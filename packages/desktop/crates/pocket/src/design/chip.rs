//! A picked design element as the composer's chip and the agent's prompt carry it: the same `web::Element`, with an
//! address that names the host, design and revision it was picked in.

const SCHEME: &str = "zoes-design://";

/// What a chip's heading calls the page: the place `web::host` reads out of the address.
pub(crate) const HOST: &str = "Design";

pub(crate) fn url(host_id: &str, design_id: &str, rev: i64) -> String {
    format!("{SCHEME}{HOST}/{}/{}@{rev}", escape(host_id), escape(design_id))
}

/// Which host, design and revision an element's address names, if it is a design's.
pub(crate) fn parse(url: &str) -> Option<(String, String, i64)> {
    let rest = url.strip_prefix(SCHEME)?.strip_prefix(HOST)?.strip_prefix('/')?;
    let (host, rest) = rest.split_once('/')?;
    let (design, rev) = rest.rsplit_once('@')?;
    Some((unescape(host), unescape(design), rev.parse().ok()?))
}

/// The element a pick comes to for the chip: its text and tag, with `context` (a bounded piece of source) as its HTML.
pub(crate) fn element(pick: &web::design::Pick, context: String) -> web::Element {
    let b = &pick.binding;
    web::Element {
        url: url(&b.host_id, &b.design_id, b.content_rev as i64),
        selector: pick.selector.clone(),
        name: pick.tag.clone(),
        text: match (pick.text.is_empty(), pick.truncated) {
            (true, _) => pick.label.clone(),
            (false, true) => format!("{}…", pick.text),
            (false, false) => pick.text.clone(),
        },
        html: context,
        width: pick.bounds.width.round() as u32,
        height: pick.bounds.height.round() as u32,
    }
}

/// Drops from `elements` the chips of design `design_id` on `host_id` picked in a revision before `rev`: their selectors name a document that is gone.
pub(crate) fn retire(elements: &mut Vec<web::Element>, host_id: &str, design_id: &str, rev: i64) {
    elements.retain(|e| parse(&e.url).is_none_or(|(h, d, r)| h != host_id || d != design_id || r >= rev));
}

/// The chats that took a pick of one design, each of which may hold its chips.
#[derive(Default)]
pub(crate) struct Takers(std::collections::BTreeSet<String>);

impl Takers {
    pub(crate) fn add(&mut self, chat: String) {
        self.0.insert(chat);
    }

    pub(crate) fn chats(&self) -> Vec<String> {
        self.0.iter().cloned().collect()
    }
}

fn escape(part: &str) -> String {
    part.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c.to_string() } else { format!("%{:02X}", c as u32) }).collect()
}

fn unescape(part: &str) -> String {
    let mut out = String::new();
    let mut rest = part;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let hex = rest.get(i + 1..i + 3).and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32);
        match hex {
            Some(c) => {
                out.push(c);
                rest = &rest[i + 3..];
            }
            None => {
                out.push('%');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(design: &str, rev: i64) -> web::Element {
        web::Element { url: url("h1", design, rev), selector: "h1".into(), name: "h1".into(), text: String::new(), html: String::new(), width: 1, height: 1 }
    }

    #[test]
    fn a_chips_text_is_the_picked_sample_with_an_ellipsis_only_when_it_was_cut() {
        let bridge = web::design::Binding { host_id: "h1".into(), design_id: "d1".into(), content_rev: 1 };
        let pick = |text: &str, truncated| web::design::Pick {
            binding: bridge.clone(),
            selector: "h1".into(),
            label: "Label".into(),
            tag: "h1".into(),
            text: text.into(),
            truncated,
            font_px: 16.,
            bounds: web::design::Bounds { x: 0., y: 0., width: 1., height: 1. },
        };
        assert_eq!(element(&pick("Kyoto", false), String::new()).text, "Kyoto");
        assert_eq!(element(&pick("Kyo", true), String::new()).text, "Kyo…");
        assert_eq!(element(&pick("Wait…", false), String::new()).text, "Wait…");
        assert_eq!(element(&pick("", false), String::new()).text, "Label");
    }

    #[test]
    fn every_chat_that_took_a_pick_is_remembered_not_only_the_last() {
        let mut takers = Takers::default();
        for chat in ["a", "b", "a"] {
            takers.add(chat.into());
        }
        assert_eq!(takers.chats(), ["a", "b"]);
    }

    #[test]
    fn an_address_names_the_host_design_and_revision_and_reads_back_the_same() {
        let address = url("h1", "0194b3a0-0000-7000-8000-000000000001", 8);
        assert_eq!(parse(&address), Some(("h1".into(), "0194b3a0-0000-7000-8000-000000000001".into(), 8)));
        assert_eq!(web::host(&address), HOST);
    }

    #[test]
    fn ids_with_awkward_characters_survive_the_round_trip() {
        let address = url("my host/1", "a@b/c%d é", 3);
        assert_eq!(parse(&address), Some(("my host/1".into(), "a@b/c%d é".into(), 3)));
    }

    #[test]
    fn a_page_address_is_not_a_designs() {
        for other in ["https://a.dev/", "zoes-design://Other/h/d@1", "zoes-design://Design/h", "zoes-design://Design/h/d@x", ""] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn a_chip_of_an_older_revision_is_dropped_and_other_chips_stay() {
        let page = web::Element { url: "https://a.dev/".into(), ..at("d1", 1) };
        let mut chips = vec![at("d1", 7), at("d1", 8), at("d2", 3), page.clone()];
        retire(&mut chips, "h1", "d1", 8);
        assert_eq!(chips, vec![at("d1", 8), at("d2", 3), page]);
    }
}
