//! A short-lived, local desktop request. Results carry paths, never frame bytes.
use crate::Outbox;
use futures::{channel::oneshot, future::Either};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub agent_id: String,
    pub tool: String,
    pub args: Value,
    pub deadline: u64,
}

impl Request {
    pub fn expired(&self) -> bool {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(true, |d| d.as_millis() >= u128::from(self.deadline))
    }
}

/// The name of the request that stops the one sharing its id. It gets no answer of its own.
pub const CANCEL: &str = "browser_cancel";

/// The one answer a request is owed. pocketd keeps the chat's next request back until it comes, so work dropped
/// partway still answers.
pub struct Reply {
    out: Outbox,
    id: Option<String>,
}

impl Reply {
    pub fn send(mut self, result: Result<Value, String>) {
        if let Some(id) = self.id.take() {
            self.out.browser_result(&id, result)
        }
    }

    /// Answers with what `work` comes to. Told to stop first, it drops the work and answers once `settled`: until then
    /// a step already handed to the page could still land under the chat's next request.
    pub async fn finish(self, work: impl Future<Output = Result<Value, String>>, stop: oneshot::Receiver<()>, settled: impl Future<Output = ()>) {
        // The stop is looked at first, so work due to go on at the same moment hands the page nothing more.
        let result = match futures::future::select(stop, Box::pin(work)).await {
            Either::Left(_) => None,
            Either::Right((result, _)) => Some(result),
        };
        match result {
            Some(result) => self.send(result),
            None => {
                settled.await;
                self.refuse("Browser request cancelled")
            }
        }
    }

    pub fn refuse(self, why: &str) {
        self.send(Err(why.into()))
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.out.browser_result(&id, Err("Browser control ended".into()))
        }
    }
}

impl Outbox {
    pub fn browser_reply(&self, request: &Request) -> Reply {
        Reply { out: self.clone(), id: Some(request.id.clone()) }
    }

    pub fn browser_result(&self, id: &str, reply: Result<Value, String>) {
        let result = match reply {
            Ok(value) => json!({"value":value}),
            Err(error) => json!({"error":error}),
        };
        let _ = self.0.send(json!({"type":"browser.result","id":id,"result":result}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt;

    #[test]
    fn a_stopped_request_answers_only_once_the_page_settles() {
        let (tx, rx) = std::sync::mpsc::channel();
        let out = Outbox::from(tx);
        let (stop, stopped) = oneshot::channel();
        let (settle, settled) = oneshot::channel::<()>();
        let reply = Reply { out, id: Some("1".into()) };
        let mut work = Box::pin(reply.finish(std::future::pending(), stopped, async {
            let _ = settled.await;
        }));
        assert!((&mut work).now_or_never().is_none());
        stop.send(()).unwrap();
        assert!((&mut work).now_or_never().is_none());
        assert!(rx.try_recv().is_err(), "answered while the page still had a step of it");
        settle.send(()).unwrap();
        assert!(work.now_or_never().is_some());
        assert_eq!(rx.try_recv().unwrap()["result"]["error"], "Browser request cancelled");
    }

    #[test]
    fn a_stop_wins_over_work_ready_to_go_on() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop, stopped) = oneshot::channel();
        let reply = Reply { out: Outbox::from(tx), id: Some("1".into()) };
        stop.send(()).unwrap();
        let work = async { panic!("went on after the stop") };
        assert!(reply.finish(work, stopped, async {}).now_or_never().is_some());
        assert_eq!(rx.try_recv().unwrap()["result"]["error"], "Browser request cancelled");
    }

    #[test]
    fn every_request_is_answered_once_even_when_its_work_is_dropped() {
        let (tx, rx) = std::sync::mpsc::channel();
        let out = Outbox::from(tx);
        let request = |id: &str| Request { id: id.into(), agent_id: "a".into(), tool: "browser_act".into(), args: json!({}), deadline: 0 };
        out.browser_reply(&request("done")).send(Ok(json!({"performed":"click"})));
        out.browser_reply(&request("refused")).refuse("Page closed");
        drop(out.browser_reply(&request("dropped")));
        let sent: Vec<_> = rx.try_iter().map(|m| (m["id"].clone(), m["result"].clone())).collect();
        assert_eq!(
            sent,
            [
                (json!("done"), json!({"value":{"performed":"click"}})),
                (json!("refused"), json!({"error":"Page closed"})),
                (json!("dropped"), json!({"error":"Browser control ended"})),
            ]
        );
    }
}
