use crate::desktop::Desktop;
use crate::modals::host_finder::Opener;
use gpui_kit::*;
use std::time::{Duration, Instant};

/// How long a row a change just made stays lit.
const FLASH: Duration = Duration::from_millis(1900);

/// The project row a change just made, lit for a while.
#[derive(Default)]
pub(crate) struct Flash(Option<(String, Instant)>);

impl Flash {
    fn light(&mut self, key: String, now: Instant) {
        self.0 = Some((key, now));
    }

    pub(crate) fn lit(&self, key: &str, now: Instant) -> bool {
        self.0.as_ref().is_some_and(|(k, at)| k == key && now.duration_since(*at) < FLASH)
    }
}

impl Desktop {
    /// Open folder on the machine the sidebar is filtered to, else This Mac: Finder's picker on This Mac, the host finder on a host.
    pub(crate) fn open_folder(&mut self, opener: Opener, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.new_form.update(cx, |f, cx| f.close_picker(cx));
        let host = match opener {
            Opener::NewSession => self.draft_machine(cx).map(str::to_string),
            _ => self.filtered_machine().host().map(str::to_string),
        };
        if let Some(host) = host {
            return self.open_host_finder(host, None, opener, window, cx);
        }
        match opener {
            Opener::NewSession => self.pick_path(true, window, cx, |d, paths, window, cx| {
                if let Some(path) = paths.into_iter().next() {
                    d.pick_new_project(path.to_string_lossy().into_owned(), window, cx);
                }
            }),
            _ => self.add_local_project(window, cx),
        }
    }

    /// Keeps the folder `key` as a project, with the settings it had before or the defaults in the next colour.
    pub(crate) fn save_folder(&mut self, key: &str, cx: &mut Context<Self>) {
        let cfg = self.new_repo_config(key, cx);
        self.store.repos.entry(key.to_string()).or_insert(cfg);
        self.keep_project(key, cx);
    }

    /// Lights `key`, a project's row, then lets it go.
    pub(crate) fn flash(&mut self, key: String, cx: &mut Context<Self>) {
        self.aside.flashed.light(key, Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    /// A folder chosen from the sidebar: its row lights up and the page opens on it.
    pub(crate) fn open_chosen_folder(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        self.save_folder(&key, cx);
        self.flash(key.clone(), cx);
        self.new_place(key, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{FLASH, Flash};
    use std::time::Instant;

    #[test]
    fn a_flash_lights_one_key_for_a_while_and_the_next_takes_over() {
        let (now, mut f) = (Instant::now(), Flash::default());
        f.light("//devbox/code/api".into(), now);
        assert!(f.lit("//devbox/code/api", now) && !f.lit("//devbox/code/app", now));
        assert!(!f.lit("//devbox/code/api", now + FLASH));
        f.light("/me/app".into(), now);
        assert!(f.lit("/me/app", now) && !f.lit("//devbox/code/api", now));
    }
}
