use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use theme::*;

use agents::setup::IgnoredFile;

/// The ignored files on offer and which of them go along. Only the ones pocketd marks default and env files start
/// ticked, so build output stays behind.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picks {
    pub files: Vec<IgnoredFile>,
    on: HashSet<String>,
}

impl Picks {
    pub fn new(files: Vec<IgnoredFile>) -> Self {
        let on = files.iter().filter(|f| f.default || env_file(&f.path)).map(|f| f.path.clone()).collect();
        Self { files, on }
    }

    pub fn on(&self, path: &str) -> bool {
        self.on.contains(path)
    }

    pub fn toggle(&mut self, path: &str) {
        if !self.on.remove(path) {
            self.on.insert(path.to_string());
        }
    }

    /// Ticks every file, or unticks them all when every one is already ticked.
    pub fn toggle_all(&mut self) {
        if self.on.len() == self.files.len() {
            self.on.clear();
        } else {
            self.on = self.files.iter().map(|f| f.path.clone()).collect();
        }
    }

    pub fn chosen(&self) -> Vec<String> {
        self.files.iter().filter(|f| self.on(&f.path)).map(|f| f.path.clone()).collect()
    }
}

fn env_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == ".env" || name.starts_with(".env.") || name == ".envrc" || name == ".dev.vars"
}

const ROW: f32 = 34.;

fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1 << 20 => format!("{:.1} KB", b as f64 / 1024.),
        b => format!("{:.1} MB", b as f64 / (1 << 20) as f64),
    }
}

/// The "Copy ignored files" field: a tick per file, a count, and All/None. `on` gets the path ticked, or `None` for All/None.
pub(crate) fn field<V: 'static>(picks: &Picks, on: impl Fn(&mut V, Option<String>, &mut Context<V>) + 'static, cx: &mut Context<V>) -> Div {
    let on = std::rc::Rc::new(on);
    let ticked = picks.chosen().len();
    let all = {
        let on = on.clone();
        div()
            .id("ignored-all")
            .cursor_pointer()
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_2)
            .hover(|s| s.text_color(TEXT))
            .child(if ticked == picks.files.len() { "None" } else { "All" })
            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| on(v, None, cx)))
    };
    let rows = picks.files.iter().enumerate().map(|(i, f)| {
        let on = on.clone();
        let path = f.path.clone();
        div()
            .id(("ignored-file", i))
            .h(px(ROW))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_1))
            .when(i > 0, |d| d.border_t(px(0.5)).border_color(SEPARATOR))
            .child(ui::checkbox(picks.on(&f.path)))
            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.5)).child(f.path.clone()))
            .child(div().text_size(px(12.)).text_color(TEXT_4).child(size(f.size)))
            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| on(v, Some(path.clone()), cx)))
    });
    div()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().flex_1().child(ui::field_label("Copy ignored files")))
                .child(div().text_size(px(12.)).text_color(TEXT_4).child(format!("{ticked} of {}", picks.files.len())))
                .child(div().text_size(px(12.)).child(all)),
        )
        .child(div().id("ignored-files").min_h_0().max_h(px(ROW * 6.5)).rounded(px(10.)).border_1().border_color(SEPARATOR).overflow_y_scroll().children(rows))
        .child(
            div()
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child("Copied after the code lands. Folders git ignores whole, like node_modules and target, stay behind."),
        )
}

#[cfg(test)]
mod tests {
    use super::{IgnoredFile, Picks};

    fn picks(paths: &[&str]) -> Picks {
        Picks::new(paths.iter().map(|p| IgnoredFile { path: p.to_string(), size: 1, default: false }).collect())
    }

    #[test]
    fn only_env_files_start_ticked() {
        let p = picks(&[".env", ".env.local", "api/.envrc", "worker/.dev.vars", ".environment", "output/run.log", "node_modules.txt"]);
        assert_eq!(p.chosen(), [".env", ".env.local", "api/.envrc", "worker/.dev.vars"]);
    }

    #[test]
    fn files_pocketd_marks_default_start_ticked() {
        let p = Picks::new(vec![
            IgnoredFile { path: "config/dev.json".into(), size: 2, default: true },
            IgnoredFile { path: "notes.local".into(), size: 3, default: false },
        ]);
        assert_eq!(p.chosen(), ["config/dev.json"]);
    }

    #[test]
    fn a_file_goes_once_ticked_and_stays_once_unticked() {
        let mut p = picks(&["a", "b"]);
        p.toggle("b");
        assert_eq!(p.chosen(), ["b"]);
        p.toggle("b");
        assert!(p.chosen().is_empty());
    }

    #[test]
    fn all_ticks_every_file_and_none_unticks_them_once_all_are_ticked() {
        let mut p = picks(&[".env", "a", "b"]);
        p.toggle_all();
        assert_eq!(p.chosen(), [".env", "a", "b"]);
        p.toggle_all();
        assert!(p.chosen().is_empty());
    }
}
