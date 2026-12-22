//! Simplified Chinese, by the English each phrase replaces. Product names and technical tokens (Zoes, Git, GitHub, PR,
//! SSH, PATH, ⌘ keys) stay as written.

mod app;
mod inbox_board;
mod settings;
mod settings_pages;
mod workspace;

pub(crate) fn phrases() -> impl Iterator<Item = (&'static str, &'static str)> {
    [app::PHRASES, inbox_board::PHRASES, settings::PHRASES, settings_pages::PHRASES, workspace::PHRASES].into_iter().flatten().copied()
}
