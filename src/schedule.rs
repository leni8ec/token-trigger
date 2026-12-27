use crate::config::replace_file;
use crate::error::{AppError, AppResult};
use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const FIVE_HOURS_SECONDS: u64 = 5 * 60 * 60;
pub const FIVE_HOUR_BUFFER_SECONDS: u64 = 60;
pub const MIN_DURATION_SECONDS: u64 = 60;
pub const MAX_DURATION_SECONDS: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerKind {
    Once,
    Daily,
    Every,
}

impl TimerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TimerKind::Once => "once",
            TimerKind::Daily => "daily",
            TimerKind::Every => "every",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Timer {
    pub id: u64,
    pub profile: String,
    pub kind: TimerKind,
    pub spec: String,
    pub next_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_minute: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleStore {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
    #[serde(default)]
    pub timers: Vec<Timer>,
}

fn default_version() -> u32 {
    1
}
fn default_next_id() -> u64 {
    1
}

impl Default for ScheduleStore {
    fn default() -> Self {
        Self {
            version: 1,
            next_id: 1,
            timers: Vec::new(),
        }
    }
}

impl ScheduleStore {
    pub fn load(path: &Path) -> AppResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path).map_err(|e| {
            AppError::runtime("io", format!("could not read {}: {e}", path.display()))
        })?;
        let store: Self = serde_json::from_str(&text).map_err(|e| {
            AppError::runtime(
                "state",
                format!("invalid timer store {}: {e}", path.display()),
            )
        })?;
        Ok(store)
    }

    pub fn save(&self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text)?;
        replace_file(&tmp, path).map_err(|e| {
            AppError::runtime("io", format!("could not save {}: {e}", path.display()))
        })?;
        Ok(())
    }

    pub fn timer(&self, id: u64) -> Option<&Timer> {
        self.timers.iter().find(|t| t.id == id)
    }

    pub fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn remove_id(&mut self, id: u64) -> Option<Timer> {
        let pos = self.timers.iter().position(|t| t.id == id)?;
        Some(self.timers.remove(pos))
    }
}

/// Parse an absolute local wall-clock time (H:MM / HH:MM with `:`, `.`, `,` or `-`).
/// Returns minutes since local midnight.
pub fn parse_absolute(token: &str) -> Option<u32> {
    let seps: Vec<char> = token
        .chars()
        .filter(|c| matches!(c, ':' | '.' | ',' | '-'))
        .collect();
    if seps.len() != 1 {
        return None;
    }
    let sep = seps[0];
    let (h, m) = token.split_once(sep)?;
    if h.is_empty() || h.len() > 2 || !h.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if m.len() != 2 || !m.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hours: u32 = h.parse().ok()?;
    let minutes: u32 = m.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(hours * 60 + minutes)
}

/// Parse a relative duration: bare digits = minutes, or `<n><unit>` with units d/h/m.
/// Range: 1 minute to 24 hours inclusive.
pub fn parse_duration(token: &str) -> Result<u64, String> {
    let t = token.trim();
    if t.is_empty() {
        return Err("empty duration".into());
    }
    if t.chars().all(|c| c.is_ascii_digit()) {
        let mins: u64 = t
            .parse()
            .map_err(|_| format!("invalid duration '{token}'"))?;
        if mins == 0 || mins > 1440 {
            return Err(format!(
                "duration '{token}' must be between 1 and 1440 minutes (24 hours)"
            ));
        }
        return Ok(mins * 60);
    }
    let mut total: u64 = 0;
    let mut number = String::new();
    let mut unit_seen = false;
    for ch in t.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        let mult: u64 = match ch {
            'd' | 'D' => 86400,
            'h' | 'H' => 3600,
            'm' | 'M' => 60,
            _ => return Err(format!("invalid duration '{token}': unknown unit '{ch}'")),
        };
        if number.is_empty() {
            return Err(format!("invalid duration '{token}'"));
        }
        let n: u64 = number
            .parse()
            .map_err(|_| format!("invalid duration '{token}'"))?;
        if n == 0 {
            return Err(format!("invalid duration '{token}'"));
        }
        total = total
            .checked_add(
                n.checked_mul(mult)
                    .ok_or_else(|| format!("duration '{token}' is too large"))?,
            )
            .ok_or_else(|| format!("duration '{token}' is too large"))?;
        number.clear();
        unit_seen = true;
    }
    if !number.is_empty() || !unit_seen {
        return Err(format!("invalid duration '{token}'"));
    }
    if total < MIN_DURATION_SECONDS || total > MAX_DURATION_SECONDS {
        return Err(format!(
            "duration '{token}' must be between 1 minute and 24 hours"
        ));
    }
    Ok(total)
}

/// Heuristic deciding whether a token in the time section looks like a time rather than a profile.
pub fn looks_like_time(token: &str) -> bool {
    if parse_absolute(token).is_some() || parse_duration(token).is_ok() {
        return true;
    }
    if token.contains(':') || token.contains(',') || token.contains('.') {
        return true;
    }
    if token.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let mut chars = token.chars().peekable();
    if chars.peek().map(|c| c.is_ascii_digit()).unwrap_or(false)
        && token
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_alphabetic())
    {
        return true;
    }
    // digits-sep-digits pattern such as 25-00 or 6-99
    let mut parts = token.split('-');
    if let (Some(h), Some(m), None) = (parts.next(), parts.next(), parts.next()) {
        if !h.is_empty()
            && !m.is_empty()
            && h.chars().all(|c| c.is_ascii_digit())
            && m.chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

pub fn format_local_hhmm(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format("%H:%M").to_string()
}

pub fn next_daily_occurrence(at_minute: u32, now: DateTime<Local>) -> DateTime<Utc> {
    let hours = at_minute / 60;
    let minutes = at_minute % 60;
    let naive = now
        .date_naive()
        .and_hms_opt(hours, minutes, 0)
        .unwrap_or_else(|| now.naive_local());
    let mut candidate = Local
        .from_local_datetime(&naive)
        .earliest()
        .unwrap_or_else(|| now);
    if candidate <= now {
        let tomorrow = now.date_naive() + ChronoDuration::days(1);
        let naive_next: NaiveDateTime = tomorrow.and_hms_opt(hours, minutes, 0).unwrap_or(naive);
        candidate = Local
            .from_local_datetime(&naive_next)
            .earliest()
            .unwrap_or_else(|| now + ChronoDuration::days(1));
    }
    candidate.with_timezone(&Utc)
}

pub fn parse_relative_at(token: &str, now: DateTime<Utc>) -> AppResult<DateTime<Utc>> {
    let secs = parse_duration(token).map_err(AppError::usage)?;
    Ok(now + ChronoDuration::seconds(secs as i64))
}

pub fn effective_every_period(seconds: u64) -> u64 {
    if seconds == FIVE_HOURS_SECONDS {
        seconds + FIVE_HOUR_BUFFER_SECONDS
    } else {
        seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_absolute_variants() {
        assert_eq!(parse_absolute("6:00"), Some(360));
        assert_eq!(parse_absolute("06.00"), Some(360));
        assert_eq!(parse_absolute("6,30"), Some(390));
        assert_eq!(parse_absolute("13-45"), Some(825));
        assert_eq!(parse_absolute("23:59"), Some(1439));
        assert_eq!(parse_absolute("24:00"), None);
        assert_eq!(parse_absolute("6:5"), None);
        assert_eq!(parse_absolute("6:00:00"), None);
        assert_eq!(parse_absolute("codex-work"), None);
    }

    #[test]
    fn parses_relative_durations() {
        assert_eq!(parse_duration("30").unwrap(), 1800);
        assert_eq!(parse_duration("100").unwrap(), 6000);
        assert_eq!(parse_duration("30m").unwrap(), 1800);
        assert_eq!(parse_duration("5h").unwrap(), 18000);
        assert_eq!(parse_duration("1h30m").unwrap(), 5400);
        assert_eq!(parse_duration("1d").unwrap(), 86400);
        assert!(parse_duration("0").is_err());
        assert!(parse_duration("1441").is_err());
        assert!(parse_duration("2d").is_err());
        assert!(parse_duration("5x").is_err());
    }

    #[test]
    fn every_buffer_only_for_exact_five_hours() {
        assert_eq!(effective_every_period(18000), 18060);
        assert_eq!(effective_every_period(7200), 7200);
        assert_eq!(effective_every_period(1800), 1800);
    }

    #[test]
    fn classifies_time_and_profile_tokens() {
        assert!(looks_like_time("6.00"));
        assert!(looks_like_time("100"));
        assert!(looks_like_time("5h"));
        assert!(looks_like_time("25:00"));
        assert!(looks_like_time("6-99"));
        assert!(!looks_like_time("work"));
        assert!(!looks_like_time("codex-work"));
        assert!(!looks_like_time("personal"));
    }

    #[test]
    fn daily_next_occurrence_rolls_to_tomorrow() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 27, 12, 0, 0)
            .single()
            .unwrap();
        let today = next_daily_occurrence(14 * 60, now);
        assert_eq!(
            today.with_timezone(&Local).format("%H:%M").to_string(),
            "14:00"
        );
        assert_eq!(today.with_timezone(&Local).date_naive(), now.date_naive());
        let tomorrow = next_daily_occurrence(6 * 60, now);
        assert_eq!(
            tomorrow.with_timezone(&Local).date_naive(),
            now.date_naive() + ChronoDuration::days(1)
        );
    }
}
