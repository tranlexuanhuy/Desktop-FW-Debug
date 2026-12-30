//! Auto-reply rules: when a serial line matches, send a reply to the device.

use crate::util::{err, io, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

const MIN_GAP: f64 = 0.5; // seconds between two replies of one rule on one port
const BURST: usize = 5; // this many replies ...
const WINDOW: f64 = 10.0; // ... within this many seconds means the rule is looping

fn yes() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Rule {
    pub pattern: String,
    pub reply: String,
    #[serde(default)]
    pub regex: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Default)]
struct State {
    rules: Vec<(Rule, Option<Regex>)>,
    sent: HashMap<(String, usize), VecDeque<f64>>,
}

pub struct AutoReply {
    path: PathBuf,
    state: Mutex<State>,
}

fn compile(rule: Rule) -> Result<(Rule, Option<Regex>)> {
    if rule.pattern.is_empty() {
        return err("The text to look for cannot be empty");
    }
    let regex = if rule.regex {
        Some(Regex::new(&rule.pattern).map_err(|e| format!("Regex sai: {} ({e})", rule.pattern))?)
    } else {
        None
    };
    Ok((rule, regex))
}

impl AutoReply {
    pub fn load(path: PathBuf) -> Self {
        let saved: Vec<Rule> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let rules = saved.into_iter().filter_map(|r| compile(r).ok()).collect();
        AutoReply { path, state: Mutex::new(State { rules, ..Default::default() }) }
    }

    pub fn rules(&self) -> Vec<Rule> {
        self.state.lock().unwrap().rules.iter().map(|r| r.0.clone()).collect()
    }

    fn write(&self, state: &State) -> Result<()> {
        let rules: Vec<&Rule> = state.rules.iter().map(|r| &r.0).collect();
        io(std::fs::write(&self.path, serde_json::to_vec_pretty(&rules).map_err(|e| e.to_string())?))
    }

    pub fn save(&self, rules: Vec<Rule>) -> Result<()> {
        let compiled = rules.into_iter().map(compile).collect::<Result<Vec<_>>>()?;
        let mut state = self.state.lock().unwrap();
        state.rules = compiled;
        state.sent.clear();
        self.write(&state)
    }

    /// Returns (replies, notices) for one received line.
    pub fn check(&self, port: &str, line: &str, now: f64) -> (Vec<String>, Vec<String>) {
        let (mut replies, mut notices) = (Vec::new(), Vec::new());
        let mut guard = self.state.lock().unwrap();
        let state = &mut *guard;
        for (index, (rule, regex)) in state.rules.iter_mut().enumerate() {
            let found = match regex {
                Some(r) => r.is_match(line),
                None => line.contains(&rule.pattern),
            };
            if !rule.enabled || !found {
                continue;
            }
            let times = state.sent.entry((port.to_string(), index)).or_default();
            while times.front().is_some_and(|t| now - t > WINDOW) {
                times.pop_front();
            }
            if times.back().is_some_and(|t| now - t < MIN_GAP) {
                continue;
            }
            if times.len() >= BURST {
                rule.enabled = false;
                notices.push(format!("Turned off rule “{}” because it kept repeating", rule.pattern));
                continue;
            }
            times.push_back(now);
            replies.push(rule.reply.clone());
        }
        if !notices.is_empty() {
            let _ = self.write(state);
        }
        (replies, notices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    fn rule(pattern: &str, regex: bool) -> Rule {
        Rule { pattern: pattern.into(), reply: "admin".into(), regex, enabled: true }
    }

    #[test]
    fn replies_on_match_and_disables_looping_rule() {
        let t = TempDir::new();
        let replies = AutoReply::load(t.0.join("r.json"));
        replies.save(vec![rule("login:", false)]).unwrap();
        assert_eq!(replies.check("p", "hello", 0.5).0.len(), 0);
        for second in 1..=5 {
            assert_eq!(replies.check("p", "login:", second as f64).0, ["admin"]);
        }
        let (sent, notices) = replies.check("p", "login:", 7.0);
        assert!(sent.is_empty() && !notices.is_empty() && !replies.rules()[0].enabled);
    }

    #[test]
    fn bad_regex_is_rejected() {
        let t = TempDir::new();
        assert!(AutoReply::load(t.0.join("r.json")).save(vec![rule("(", true)]).is_err());
    }
}
