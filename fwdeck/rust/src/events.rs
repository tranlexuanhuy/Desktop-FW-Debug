//! Fan out log lines to every open page, with a short history for reloads.

use crate::util::now;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Mutex;

const HISTORY: usize = 500;

#[derive(Default)]
struct Inner {
    clients: Vec<SyncSender<String>>,
    history: HashMap<String, VecDeque<(f64, String)>>,
}

#[derive(Default)]
pub struct Events {
    inner: Mutex<Inner>,
}

impl Events {
    pub fn publish(&self, channel: &str, text: &str, kind: &str) {
        let time = now();
        let event = json!({"channel": channel, "kind": kind, "text": text, "time": time}).to_string();
        let mut inner = self.inner.lock().unwrap();
        if kind == "line" {
            let lines = inner.history.entry(channel.to_string()).or_default();
            lines.push_back((time, event.clone()));
            if lines.len() > HISTORY {
                lines.pop_front();
            }
        }
        // A slow page loses lines; a closed one is forgotten.
        inner.clients.retain(|c| !matches!(c.try_send(event.clone()), Err(TrySendError::Disconnected(_))));
    }

    /// Returns the stored history (oldest first) and a feed of new events.
    pub fn subscribe(&self) -> (Vec<String>, Receiver<String>) {
        let (sender, receiver) = sync_channel(5000);
        let mut inner = self.inner.lock().unwrap();
        let mut backlog: Vec<(f64, String)> = inner.history.values().flatten().cloned().collect();
        backlog.sort_by(|a, b| a.0.total_cmp(&b.0));
        inner.clients.push(sender);
        (backlog.into_iter().map(|e| e.1).collect(), receiver)
    }

    #[cfg(test)]
    pub fn lines(&self, channel: &str) -> Vec<String> {
        self.inner.lock().unwrap().history.get(channel).map(|l| l.iter().map(|e| e.1.clone()).collect()).unwrap_or_default()
    }
}
