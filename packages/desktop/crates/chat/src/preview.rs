use crate::{ToolCall, ToolKind, ToolStatus};

/// An HTML page a call left behind, to preview: the page `html_render` showed, or an HTML file the agent wrote or
/// edited. Only once the call went well, as before that there is no file to open.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    /// What the page is called: `html_render`'s title, or the file's name.
    pub title: String,
    pub path: String,
}

/// Whether `path` names an HTML file, by its extension.
pub fn is_html(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm")))
}

/// The page `call` left to preview, if any.
pub fn preview(call: &ToolCall) -> Option<Preview> {
    if call.status != ToolStatus::Ok {
        return None;
    }
    let (title, path) = match &call.kind {
        ToolKind::Page { title, path } => (title.as_str(), path.as_str()),
        ToolKind::Write { path, .. } | ToolKind::Edit { path, .. } if is_html(path) => ("", path.as_str()),
        _ => return None,
    };
    if path.is_empty() {
        return None;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let title = if title.trim().is_empty() { name } else { title };
    Some(Preview { title: title.to_string(), path: path.to_string() })
}

#[cfg(test)]
mod tests {
    use super::{Preview, is_html, preview};
    use crate::{ToolCall, ToolKind, ToolStatus};

    fn call(kind: ToolKind, status: ToolStatus) -> ToolCall {
        ToolCall { id: "c".into(), name: String::new(), kind, status, output: None, duration_ms: None, at: 0 }
    }

    fn write(path: &str) -> ToolKind {
        ToolKind::Write { path: path.into(), diff: None }
    }

    #[test]
    fn html_is_told_by_its_extension_in_any_case() {
        assert!(is_html("/r/site/index.html"));
        assert!(is_html("page.HTM"));
        assert!(is_html("C:\\out\\Report.Html"));
        assert!(!is_html("/r/notes.md"));
        assert!(!is_html("/r/html"));
        assert!(!is_html("/r/.html"), "a dotfile named html is no page");
        assert!(!is_html("/r/page.html.bak"));
    }

    #[test]
    fn a_page_html_render_showed_previews_under_its_title() {
        let shown = call(ToolKind::Page { title: "Q3 sales".into(), path: "/s/pages/q3.html".into() }, ToolStatus::Ok);
        assert_eq!(preview(&shown), Some(Preview { title: "Q3 sales".into(), path: "/s/pages/q3.html".into() }));
    }

    #[test]
    fn an_html_file_written_or_edited_previews_under_its_name() {
        let expected = Some(Preview { title: "build-only-you.html".into(), path: "/r/build-only-you.html".into() });
        assert_eq!(preview(&call(write("/r/build-only-you.html"), ToolStatus::Ok)), expected);
        let edited = ToolKind::Edit { path: "/r/build-only-you.html".into(), diff: None };
        assert_eq!(preview(&call(edited, ToolStatus::Ok)), expected);
    }

    #[test]
    fn nothing_previews_before_the_call_went_well_or_without_a_page() {
        assert_eq!(preview(&call(write("/r/a.html"), ToolStatus::Running)), None);
        assert_eq!(preview(&call(write("/r/a.html"), ToolStatus::Failed)), None);
        assert_eq!(preview(&call(write("/r/a.css"), ToolStatus::Ok)), None);
        assert_eq!(preview(&call(ToolKind::Read { path: "/r/a.html".into() }, ToolStatus::Ok)), None, "reading a page leaves nothing new");
        assert_eq!(preview(&call(ToolKind::Page { title: "Kept nowhere".into(), path: String::new() }, ToolStatus::Ok)), None);
    }

    #[test]
    fn a_page_without_a_title_goes_by_its_file_name() {
        let untitled = call(ToolKind::Page { title: " ".into(), path: "/s/pages/3fa1c2.html".into() }, ToolStatus::Ok);
        assert_eq!(preview(&untitled).map(|p| p.title), Some("3fa1c2.html".into()));
    }
}
