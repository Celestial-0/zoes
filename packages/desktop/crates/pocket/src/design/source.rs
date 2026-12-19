//! The source the pane shows: the document's text with long data URIs shortened for reading, never for saving.

/// A data URI body longer than this many characters is shortened in the view.
const KEEP: usize = 80;

/// `html` with each data URI's payload past [`KEEP`] characters replaced by a marker that says how much was left out.
pub(crate) fn abbreviated(html: &str) -> String {
    let mut out = String::with_capacity(html.len().min(64 * 1024));
    let mut rest = html;
    while let Some(i) = rest.find("data:") {
        let body = i + "data:".len();
        let end = rest[body..].find(|c: char| matches!(c, '"' | '\'' | ')' | '<' | '>') || c.is_whitespace()).map_or(rest.len(), |n| body + n);
        let payload = &rest[body..end];
        let comma = payload.find(',').map_or(0, |c| c + 1);
        let data = &payload[comma..];
        if data.chars().count() > KEEP {
            let kept: String = data.chars().take(KEEP).collect();
            let omitted = data.len() - kept.len();
            out.push_str(&rest[..body + comma]);
            out.push_str(&kept);
            out.push_str(&format!("[… {omitted} more bytes of this data URI are not shown here; Export has them]"));
        } else {
            out.push_str(&rest[..end]);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Whether [`abbreviated`] left something out.
pub(crate) fn shortened(html: &str, shown: &str) -> bool {
    html.len() != shown.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_without_long_data_uris_is_shown_as_it_is() {
        let html = "<img src=\"data:image/png;base64,iVBOR\"><p>data: not a uri</p>";
        assert_eq!(abbreviated(html), html);
        assert!(!shortened(html, &abbreviated(html)));
    }

    #[test]
    fn a_long_payload_is_cut_with_a_marker_naming_what_is_left_out() {
        let payload = "A".repeat(5000);
        let html = format!("<img src=\"data:image/png;base64,{payload}\" alt=\"x\">");
        let shown = abbreviated(&html);
        assert!(shown.starts_with("<img src=\"data:image/png;base64,AAAA"));
        assert!(shown.contains("[… 4920 more bytes of this data URI are not shown here; Export has them]"));
        assert!(shown.ends_with("\" alt=\"x\">"));
        assert!(shown.len() < 400 && shortened(&html, &shown));
    }

    #[test]
    fn a_css_url_in_a_stylesheet_ends_at_its_bracket() {
        let html = format!("a{{background:url(data:image/svg+xml;base64,{})}}b{{color:red}}", "Q".repeat(300));
        let shown = abbreviated(&html);
        assert!(shown.ends_with(")}b{color:red}"), "{shown}");
        assert!(shown.contains("more bytes"));
    }

    #[test]
    fn several_uris_are_each_cut_and_multibyte_text_is_not_split() {
        let long = "é".repeat(200);
        let html = format!("<a href=\"data:text/plain,{long}\">日本</a><b href='data:text/plain,{long}'>");
        let shown = abbreviated(&html);
        assert_eq!(shown.matches("more bytes").count(), 2);
        assert!(shown.contains("日本"));
    }
}
