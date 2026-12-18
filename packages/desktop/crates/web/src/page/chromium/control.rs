//! Only the session's private page attaches an in-process DevTools observer.
//! There is no debugging listener and no agent-supplied script or method name.
use super::super::control::{InFlight, Navigation, jumps_within, origin};
use super::Page;
use cef::*;
use futures::{FutureExt, channel::oneshot, select};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    os::raw::c_int,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

type Response = Result<Value, String>;
type Replies = Rc<RefCell<HashMap<i32, (oneshot::Sender<Response>, Arc<()>)>>>;

#[derive(Default)]
pub(super) struct Control {
    origin: RefCell<Option<String>>,
    registration: RefCell<Option<Registration>>,
    serial: Cell<i32>,
    replies: Replies,
    console: RefCell<VecDeque<Value>>,
    pub(super) navigation: Navigation,
    in_flight: InFlight,
}

impl Control {
    pub(super) fn allows(&self, url: &str) -> bool {
        self.origin.borrow().as_ref().is_none_or(|initial| origin(url).as_ref() == Some(initial))
    }
    pub(super) fn reset_observer(&self) {
        self.registration.take();
        self.replies.borrow_mut().clear();
    }
    pub(super) fn log(&self, level: LogSeverity, message: &str, line: i32) {
        if self.origin.borrow().is_none() {
            return;
        }
        let level = if level == LogSeverity::ERROR {
            "error"
        } else if level == LogSeverity::WARNING {
            "warning"
        } else {
            "info"
        };
        let mut log = self.console.borrow_mut();
        if log.len() >= 50 {
            log.pop_front();
        }
        log.push_back(json!({"level":level,"line":line,"message":message.chars().take(500).collect::<String>()}));
    }
}

wrap_dev_tools_message_observer! {
    struct Observer { replies: Replies, }
    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: c_int, success: c_int, result: Option<&[u8]>) {
            let Some((tx, _settled)) = self.replies.borrow_mut().remove(&message_id) else { return };
            let raw = result.unwrap_or(b"{}");
            let response = if success == 0 {
                Err("Chromium rejected the browser command".into())
            } else if raw.len() > 24 << 20 {
                Err("Browser result too large".into())
            } else {
                serde_json::from_slice(raw).map_err(|_| "Invalid Chromium reply".to_string())
            };
            let _ = tx.send(response);
        }
    }
}

impl Page {
    /// Call on a fresh private blank tab before its first navigation.
    pub fn start_control(&self, url: &str) -> Result<(), String> {
        let control = &self.shared.control;
        if self.context.is_none() || control.origin.borrow().is_some() || self.url().is_some_and(|s| !s.is_empty() && s != "about:blank") {
            return Err("Browser control requires a new private tab".into());
        }
        let initial = origin(url).ok_or("Use an HTTP or HTTPS URL without credentials")?;
        control.origin.replace(Some(initial));
        self.set_downloads(false);
        self.navigate(url);
        Ok(())
    }

    pub(in crate::page) fn navigate(&self, url: &str) {
        self.opening().ask(self.url().is_some_and(|from| jumps_within(&from, url)));
        self.load(url);
    }

    pub(in crate::page) fn opening(&self) -> &Navigation {
        &self.shared.control.navigation
    }

    pub(in crate::page) fn in_flight(&self) -> &InFlight {
        &self.shared.control.in_flight
    }

    pub fn stop_control(&self) {
        self.remove_pointer();
        let c = &self.shared.control;
        c.origin.take();
        c.reset_observer();
        c.console.borrow_mut().clear();
    }

    pub(in crate::page) fn control_active(&self) -> bool {
        self.shared.control.origin.borrow().is_some()
    }
    pub(in crate::page) fn page_loading(&self) -> bool {
        self.browser().is_loading() != 0
    }

    pub(in crate::page) fn same_origin(&self, url: &str) -> bool {
        self.shared.control.allows(url)
    }
    pub(in crate::page) async fn console_messages(&self) -> Response {
        Ok(json!({"messages":*self.shared.control.console.borrow()}))
    }

    pub fn control_visible(&self) -> bool {
        self.control_active() && self.shared.placed.get()
    }

    pub(in crate::page) fn check_control(&self) -> Result<(), String> {
        let c = &self.shared.control;
        if !self.control_visible() {
            return Err("Show the agent's browser tab first".into());
        }
        if !self.url().is_some_and(|s| c.allows(&s)) {
            return Err("The requested page isn't ready".into());
        }
        Ok(())
    }

    pub(in crate::page) async fn command(&self, method: &str, params: Value) -> Response {
        self.check_control()?;
        let host = self.host().ok_or("Closed browser")?;
        let c = &self.shared.control;
        if c.registration.borrow().is_none() {
            let mut observer = Observer::new(c.replies.clone());
            let registration = host.add_dev_tools_message_observer(Some(&mut observer)).ok_or("Cannot observe Chromium")?;
            c.registration.replace(Some(registration));
        }
        let id = c.serial.get().checked_add(1).ok_or("Reopen the browser")?;
        c.serial.set(id);
        let (tx, rx) = oneshot::channel();
        let raw = json!({"id":id,"method":method,"params":params}).to_string();
        c.replies.borrow_mut().insert(id, (tx, c.in_flight.start()));
        if host.send_dev_tools_message(Some(raw.as_bytes())) == 0 {
            c.replies.borrow_mut().remove(&id);
            return Err("Browser command was refused".into());
        }
        let result = select! {
            response = rx.fuse() => response.map_err(|_| "Browser control ended".to_string())?,
            _ = async_io::Timer::after(Duration::from_secs(5)).fuse() => {
                c.replies.borrow_mut().remove(&id);
                return Err("Chromium did not answer in time".into())
            }
        };
        self.check_control()?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_stays_on_the_initial_origin_of_this_tab() {
        let c = Control::default();
        c.origin.replace(origin("https://Example.org:443/start"));
        assert!(c.allows("https://example.org/next"));
        for url in [
            "http://example.org",
            "https://example.org:8443/",
            "https://example.org.evil.test",
            "file:///tmp/a",
            "javascript:alert(1)",
            "https://foo@example.org",
        ] {
            assert!(!c.allows(url), "{url}");
        }
    }
}
