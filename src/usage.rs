use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageWindow {
    pub kind: String,
    pub window_seconds: u64,
    pub used_percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
    pub anchored: bool,
    pub limit_reached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScopedWindow {
    pub label: String,
    #[serde(flatten)]
    pub window: UsageWindow,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageSnapshot {
    pub provider: String,
    pub plan: Option<String>,
    pub fetched_at: DateTime<Utc>,
    pub limit_reached: bool,
    pub session: Option<UsageWindow>,
    pub weekly: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly: Option<UsageWindow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scoped: Vec<ScopedWindow>,
}

impl UsageSnapshot {
    pub fn session_percent(&self) -> Option<f64> {
        self.session.as_ref().map(|w| w.used_percent)
    }

    pub fn weekly_percent(&self) -> Option<f64> {
        self.weekly.as_ref().map(|w| w.used_percent)
    }
}
