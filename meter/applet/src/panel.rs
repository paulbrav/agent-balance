//! Derive display values afresh. No account pooling and no contact with providers.
use crate::snapshot::{
    Account, Plan, Provider, Route, Routing, STALE_AFTER, Scope, Snapshot, Source, State, Status,
    Window,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Normal,
    Attention,
    Unavailable,
}

pub struct Panel {
    pub signal: Signal,
    pub summary: String,
    pub accounts: Vec<AccountView>,
}

pub struct AccountView {
    pub title: String,
    pub plan: &'static str,
    pub problem: Option<&'static str>,
    pub windows: Vec<Limit>,
    pub routing: String,
    cooling: bool,
}

pub struct Limit {
    pub label: String,
    pub value: String,
    pub detail: String,
    pub fraction: Option<f32>,
}

fn duration(s: u64) -> String {
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => {
            let (h, m) = (s / 3600, s / 60 % 60);
            if m == 0 {
                format!("{h}h")
            } else {
                format!("{h}h {m}m")
            }
        }
        _ => {
            let (d, h) = (s / 86400, s / 3600 % 24);
            if h == 0 {
                format!("{d}d")
            } else {
                format!("{d}d {h}h")
            }
        }
    }
}

// Keep the 90-second freshness threshold visible instead of rounding both
// sides of it to the same minute.
fn age_label(age: u64) -> String {
    if age < 120 {
        format!("{age}s")
    } else {
        duration(age)
    }
}

fn percent(n: f64) -> String {
    if n == 0. {
        "0%".into()
    } else if n < 1. {
        "<1%".into()
    } else if n > 99. && n < 100. {
        ">99%".into()
    } else if n.fract() == 0. {
        format!("{n:.0}%")
    } else {
        format!("{n:.1}%")
    }
}

fn scope(s: Scope) -> &'static str {
    match s {
        Scope::All => "All",
        Scope::Opus => "Opus",
        Scope::Sonnet => "Sonnet",
        Scope::Gpt => "GPT",
        Scope::Gemini => "Gemini",
    }
}

impl Window {
    fn display(&self, now: u64, available: bool) -> Limit {
        // Do not round distinct window lengths to the same label.
        let span = if self.duration_s.is_multiple_of(3600) {
            duration(self.duration_s)
        } else if self.duration_s.is_multiple_of(60) {
            format!("{}m", self.duration_s / 60)
        } else {
            format!("{}s", self.duration_s)
        };
        let label = format!("{} · {span}", scope(self.scope));
        let empty = |value: &str, detail: &str| Limit {
            label: label.clone(),
            value: value.into(),
            detail: detail.into(),
            fraction: None,
        };
        if self.state == State::Conflict {
            return empty("Conflict", "Measurements disagree");
        }
        if self.reset_at.is_some_and(|t| t <= now) {
            return empty("Unknown", "Reset passed");
        }
        let (Some(n), Some(seen)) = (self.remaining_pct, self.observed_at) else {
            return empty("Unknown", "No measurement");
        };
        let age = now - seen;
        let fresh = available && self.state == State::Fresh && age <= STALE_AFTER;
        let freshness = if fresh { "Fresh" } else { "Stale" };
        let reset = self.reset_at.map_or_else(
            || "Reset unknown".into(),
            |t| format!("Resets in {}", duration(t - now)),
        );
        Limit {
            label,
            value: if fresh {
                percent(n)
            } else {
                format!("Last {}", percent(n))
            },
            detail: format!("{freshness} {} · {reset}", age_label(age)),
            fraction: fresh.then(|| {
                if n == 0. {
                    0.
                } else {
                    ((n / 100.) as f32).max(f32::MIN_POSITIVE)
                }
            }),
        }
    }
}

impl Route {
    fn display(&self, now: u64, connected: bool) -> (String, bool) {
        let model = scope(self.scope);
        if connected && self.observed_at.is_some_and(|t| now - t <= STALE_AFTER) {
            match (&self.state, self.until) {
                (Routing::Ready, None) => return (format!("{model} ready"), false),
                (Routing::Cooldown, Some(t)) if t > now => {
                    return (format!("{model} cooldown {}", duration(t - now)), true);
                }
                _ => {}
            }
        }
        (format!("{model} unknown"), false)
    }
}

impl Account {
    fn display(&self, now: u64, connected: bool) -> AccountView {
        let provider = match self.provider {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
            Provider::Antigravity => "Antigravity",
        };
        let plan = match self.plan {
            Plan::Standard => "Standard",
            Plan::Large => "Large",
            Plan::Unknown => "Plan unknown",
        };
        let problem = match self.status {
            Status::Ok => None,
            Status::AuthFailed => Some("Authentication failed"),
            Status::RateLimited => Some("Status check rate limited"),
            Status::Offline => Some("Provider offline"),
            Status::Conflict => Some("Conflicting reports"),
            Status::Unknown => Some("Capacity unknown"),
        };
        let windows = self
            .windows
            .iter()
            .map(|w| w.display(now, connected && self.status == Status::Ok))
            .collect();
        let mut routes = Vec::new();
        let mut cooling = false;
        for route in &self.routing {
            let (label, blocked) = route.display(now, connected);
            cooling |= blocked;
            routes.push(label);
        }
        let routing = if routes.is_empty() {
            "Unknown".into()
        } else {
            routes.join(" · ")
        };
        AccountView {
            title: format!("{provider} · {}", self.label),
            plan,
            problem,
            windows,
            routing,
            cooling,
        }
    }
}

impl Panel {
    pub fn render(snapshot: Option<Snapshot>, now: u64) -> Self {
        let Some(s) = snapshot.filter(|s| s.generated_at <= now) else {
            return Self {
                signal: Signal::Unavailable,
                summary: "Snapshot unavailable".into(),
                accounts: vec![],
            };
        };
        let age = now - s.generated_at;
        let connected = s.source == Source::Connected;
        let summary = match s.source {
            Source::Offline => "Offline · Last known values".into(),
            Source::Unknown => "Source unknown".into(),
            Source::Connected if s.accounts.is_empty() => "No accounts reported".into(),
            Source::Connected if age > STALE_AFTER => format!("Stale · {} ago", age_label(age)),
            Source::Connected if age == 0 => "Updated now".into(),
            Source::Connected => format!("Updated {} ago", age_label(age)),
        };
        let accounts: Vec<_> = s
            .accounts
            .iter()
            .map(|a| a.display(now, connected))
            .collect();
        let signal = if !connected || accounts.is_empty() || age > STALE_AFTER {
            Signal::Unavailable
        } else if accounts.iter().any(|a| {
            a.problem.is_some()
                || a.windows.is_empty()
                || a.windows.iter().any(|w| w.fraction.is_none_or(|f| f <= 0.))
                || a.cooling
        }) {
            Signal::Attention
        } else {
            Signal::Normal
        };
        Self {
            signal,
            summary,
            accounts,
        }
    }
}
