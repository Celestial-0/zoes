use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use theme::*;

/// A file git ignores that can go along with a project to another machine.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ignored {
    pub path: String,
    pub size: u64,
}

/// The ignored files on offer and which of them are left behind; every file goes unless unticked.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picks {
    pub files: Vec<Ignored>,
    off: HashSet<String>,
}

impl Picks {
    pub fn new(files: Vec<Ignored>) -> Self {
        Self { files, off: HashSet::new() }
    }

    pub fn on(&self, path: &str) -> bool {
        !self.off.contains(path)
    }

    pub fn toggle(&mut self, path: &str) {
        if !self.off.remove(path) {
            self.off.insert(path.to_string());
        }
    }

    /// Ticks every file, or unticks them all when every one is already ticked.
    pub fn toggle_all(&mut self) {
        if self.off.is_empty() {
            self.off = self.files.iter().map(|f| f.path.clone()).collect();
        } else {
            self.off.clear();
        }
    }

    pub fn chosen(&self) -> Vec<String> {
        self.files.iter().filter(|f| self.on(&f.path)).map(|f| f.path.clone()).collect()
    }
}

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
            .h(px(34.))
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
        .child(div().rounded(px(10.)).border_1().border_color(SEPARATOR).overflow_hidden().children(rows))
        .child(
            div()
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child("Copied after the code lands. Folders git ignores whole, like node_modules and target, stay behind."),
        )
}

#[cfg(test)]
mod tests {
    use super::{Ignored, Picks};

    fn picks() -> Picks {
        Picks::new(["a", "b", "c"].iter().map(|p| Ignored { path: p.to_string(), size: 1 }).collect())
    }

    #[test]
    fn every_ignored_file_goes_until_it_is_unticked() {
        let mut p = picks();
        assert_eq!(p.chosen(), ["a", "b", "c"]);
        p.toggle("b");
        assert_eq!(p.chosen(), ["a", "c"]);
        p.toggle("b");
        assert_eq!(p.chosen(), ["a", "b", "c"]);
    }

    #[test]
    fn all_ticks_every_file_and_none_unticks_them_once_all_are_ticked() {
        let mut p = picks();
        p.toggle_all();
        assert!(p.chosen().is_empty());
        p.toggle("a");
        p.toggle_all();
        assert_eq!(p.chosen(), ["a", "b", "c"]);
    }
}
