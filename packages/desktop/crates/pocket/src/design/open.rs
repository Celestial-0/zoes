use super::page::scratch_file;
use crate::desktop::Desktop;
use agents::design::Design as Record;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::Arc;

/// The document last opened in the preview, which Export writes out as it is.
pub(crate) struct Opened {
    pub(crate) id: String,
    pub(crate) rev: i64,
    pub(crate) title: String,
    pub(crate) bytes: Arc<Vec<u8>>,
}

/// A file name for a design's export: its title, kept to what any file system takes.
pub(super) fn export_name(title: &str) -> String {
    let stem: String =
        title.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '-' } else { c }).collect();
    let stem = stem.trim().trim_matches('.');
    format!("{}.html", if stem.is_empty() { "design" } else { stem })
}

impl Desktop {
    /// A document came for a design the page asked to open.
    pub(super) fn design_document(&mut self, record: Record, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        let opening = design.read(cx).opening.as_deref() == Some(record.id.as_str());
        let opened = Opened { id: record.id.clone(), rev: record.content_rev, title: record.title.clone(), bytes: Arc::new(bytes) };
        if !opening {
            return;
        }
        design.update(cx, |d, _| d.opening = None);
        let (path, bytes) = (scratch_file(&opened.id, opened.rev), opened.bytes.clone());
        let title = opened.title.clone();
        design.update(cx, |d, _| d.opened = Some(opened));
        cx.spawn_in(window, async move |this, cx| {
            let target = path.clone();
            let written = cx
                .background_spawn(async move {
                    std::fs::create_dir_all(target.parent().unwrap_or(&target))?;
                    std::fs::write(&target, bytes.as_slice())
                })
                .await;
            this.update_in(cx, |d, window, cx| match written {
                Ok(()) => d.preview_design(title, path, window, cx),
                Err(e) => d.browsers.design.update(cx, |p, cx| p.said(format!("Couldn't open the design: {e}"), cx)),
            })
            .ok();
        })
        .detach();
    }

    fn export_design(&mut self, opened: &Opened, cx: &mut Context<Self>) {
        let directory = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&directory, Some(&export_name(&opened.title)));
        let (bytes, title, rev) = (opened.bytes.clone(), opened.title.clone(), opened.rev);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let to: PathBuf = path.clone();
            let saved = cx.background_spawn(async move { std::fs::write(to, bytes.as_slice()) }).await;
            this.update(cx, |this, cx| {
                let said = match saved {
                    Ok(()) => format!("Exported {title} (revision {rev}) to {}", path.display()),
                    Err(e) => format!("Couldn't export {title}: {e}"),
                };
                this.browsers.design.update(cx, |d, cx| d.said(said, cx));
            })
            .ok();
        })
        .detach();
    }

    /// Exports the design the preview shows, as it was when it opened.
    pub(crate) fn export_previewed_design(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = self.browsers.design.update(cx, |d, _| d.opened.take()) else { return };
        self.export_design(&opened, cx);
        self.browsers.design.update(cx, |d, _| d.opened = Some(opened));
    }
}

#[cfg(test)]
mod tests {
    use super::export_name;

    #[test]
    fn an_export_is_named_after_the_title_with_what_a_file_system_refuses_replaced() {
        assert_eq!(export_name("Orbit · Portfolio/overview"), "Orbit · Portfolio-overview.html");
        assert_eq!(export_name("a:b*c"), "a-b-c.html");
    }

    #[test]
    fn an_export_without_a_usable_title_is_called_design() {
        assert_eq!(export_name(""), "design.html");
        assert_eq!(export_name(" .. "), "design.html");
    }
}
