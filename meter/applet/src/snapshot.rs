//! The only data input is a private, bounded Meter v1 file or a built-in example.
use rustix::fs::{Mode, OFlags};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const LIMIT: u64 = 1 << 20;
const MAX_ROWS: usize = 128;
const LAST_SECOND: u64 = 253_402_300_799;
pub const STALE_AFTER: u64 = 90;

pub const HEALTHY: &[u8] = include_bytes!("../../fixtures/healthy.json");
pub const MIXED: &[u8] = include_bytes!("../../fixtures/mixed.json");
pub const OFFLINE: &[u8] = include_bytes!("../../fixtures/offline.json");

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Connected,
    Offline,
    Unknown,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Plan {
    Standard,
    Large,
    Unknown,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    AuthFailed,
    RateLimited,
    Offline,
    Unknown,
    Conflict,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    All,
    Opus,
    Sonnet,
    Gpt,
    Gemini,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Fresh,
    Stale,
    Unknown,
    Conflict,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Routing {
    Ready,
    Cooldown,
    Unknown,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    schema: u8,
    pub generated_at: u64,
    stale_after_s: u64,
    pub source: Source,
    pub accounts: Vec<Account>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub label: String,
    pub provider: Provider,
    pub plan: Plan,
    pub status: Status,
    pub windows: Vec<Window>,
    pub routing: Vec<Route>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub scope: Scope,
    pub duration_s: u64,
    pub remaining_pct: Option<f64>,
    pub reset_at: Option<u64>,
    pub observed_at: Option<u64>,
    pub state: State,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub scope: Scope,
    pub state: Routing,
    pub until: Option<u64>,
    pub observed_at: Option<u64>,
}

impl Account {
    fn accepts(&self, scope: Scope) -> bool {
        match scope {
            Scope::All => true,
            Scope::Opus | Scope::Sonnet => self.provider != Provider::Codex,
            Scope::Gpt => self.provider == Provider::Codex,
            Scope::Gemini => self.provider == Provider::Antigravity,
        }
    }

    fn valid(&self, index: usize, generated: u64) -> bool {
        if self.label != format!("Account {index:02}")
            || self.windows.len() > MAX_ROWS
            || self.routing.len() > MAX_ROWS
        {
            return false;
        }
        let mut windows = HashSet::new();
        let mut routes = HashSet::new();
        for window in &self.windows {
            if !self.accepts(window.scope)
                || !windows.insert((window.scope, window.duration_s))
                || !(1..=31 * 86_400).contains(&window.duration_s)
                || window
                    .remaining_pct
                    .is_some_and(|n| !(0.0..=100.0).contains(&n))
                || window
                    .observed_at
                    .is_some_and(|t| !(1..=generated).contains(&t))
                || window.reset_at.is_some_and(|t| {
                    t <= generated
                        || t > LAST_SECOND
                        || window
                            .observed_at
                            .is_none_or(|seen| t > seen + window.duration_s)
                })
            {
                return false;
            }
            match window.state {
                State::Fresh | State::Stale
                    if window.remaining_pct.is_none() || window.observed_at.is_none() =>
                {
                    return false;
                }
                State::Unknown | State::Conflict if window.remaining_pct.is_some() => return false,
                _ => {}
            }
        }
        self.routing.iter().all(|route| {
            self.accepts(route.scope)
                && routes.insert(route.scope)
                && route
                    .observed_at
                    .is_none_or(|t| (1..=generated).contains(&t))
                && match route.state {
                    Routing::Cooldown => route
                        .until
                        .is_some_and(|t| generated < t && t <= LAST_SECOND),
                    Routing::Ready | Routing::Unknown => route.until.is_none(),
                }
        })
    }
}

pub fn parse(bytes: &[u8]) -> Option<Snapshot> {
    if bytes.len() > LIMIT as usize {
        return None;
    }
    let s: Snapshot = serde_json::from_slice(bytes).ok()?;
    if s.schema != 1
        || s.stale_after_s != STALE_AFTER
        || !(1..=LAST_SECOND).contains(&s.generated_at)
        || s.accounts.len() > MAX_ROWS
        || !s
            .accounts
            .iter()
            .enumerate()
            .all(|(i, a)| a.valid(i + 1, s.generated_at))
    {
        return None;
    }
    Some(s)
}

pub fn read(path: &Path) -> Option<Snapshot> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(rustix::fs::open(path, flags, Mode::empty()).ok()?);
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.len() > LIMIT
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    parse(&bytes)
}
