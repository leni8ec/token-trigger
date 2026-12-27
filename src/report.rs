use crate::usage::UsageWindow;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenCounters {
    pub input: u64,
    pub cached_input: u64,
    pub uncached_input: u64,
    pub output: u64,
    pub total: u64,
}

impl TokenCounters {
    pub fn new(input: u64, cached_input: u64, output: u64) -> Self {
        let cached = cached_input.min(input);
        Self {
            input,
            cached_input: cached,
            uncached_input: input.saturating_sub(cached),
            output,
            total: input.saturating_add(output),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReportError {
    pub class: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerReport {
    pub profile: String,
    pub provider: String,
    pub result: String,
    pub triggered_at: DateTime<Utc>,
    pub model: Option<String>,
    pub prompt: Option<String>,
    pub reply: Option<String>,
    pub tokens: Option<TokenCounters>,
    pub cost_usd: Option<f64>,
    pub duration_ms: Option<u64>,
    pub evidence: Option<String>,
    pub skip_reason: Option<String>,
    pub command: Option<Vec<String>>,
    pub window_before: Option<UsageWindow>,
    pub window_after: Option<UsageWindow>,
    pub confirmed: Option<bool>,
    pub error: Option<ReportError>,
}

impl TriggerReport {
    pub fn base(profile: &str, provider: &str) -> Self {
        Self {
            profile: profile.to_string(),
            provider: provider.to_string(),
            result: "failed".into(),
            triggered_at: Utc::now(),
            model: None,
            prompt: None,
            reply: None,
            tokens: None,
            cost_usd: None,
            duration_ms: None,
            evidence: None,
            skip_reason: None,
            command: None,
            window_before: None,
            window_after: None,
            confirmed: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ReportSummary {
    pub triggered: usize,
    pub skipped: usize,
    pub dry_run: usize,
    pub failed: usize,
    pub unconfirmed: usize,
}

impl ReportSummary {
    pub fn from_reports(reports: &[TriggerReport]) -> Self {
        let mut s = Self::default();
        for r in reports {
            match r.result.as_str() {
                "triggered" => s.triggered += 1,
                "skipped" => s.skipped += 1,
                "dry_run" => s.dry_run += 1,
                "unconfirmed" => s.unconfirmed += 1,
                _ => s.failed += 1,
            }
        }
        s
    }

    pub fn exit_code(&self, reports: &[TriggerReport]) -> i32 {
        if self.failed > 0 || self.unconfirmed > 0 {
            crate::error::EXIT_FAILURE
        } else if self.skipped > 0 {
            crate::error::EXIT_SKIPPED
        } else if self.triggered + self.dry_run + reports.len() == 0 {
            crate::error::EXIT_FAILURE
        } else {
            crate::error::EXIT_OK
        }
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.1} s", ms as f64 / 1000.0)
    }
}

pub fn render_trigger_human(report: &TriggerReport) -> String {
    match report.result.as_str() {
        "triggered" => {
            let mut out = String::new();
            out.push_str(&format!(
                "Triggered {} ({}).\n",
                report.profile, report.provider
            ));
            if let Some(reply) = &report.reply {
                out.push_str(&format!("\nReply   {}\n", reply.trim()));
            }
            if let Some(model) = &report.model {
                out.push_str(&format!("Model   {}\n", model));
            }
            if let Some(t) = &report.tokens {
                out.push_str(&format!(
                    "Tokens  input {} (cached {}, uncached {}) · output {} · total {}\n",
                    t.input, t.cached_input, t.uncached_input, t.output, t.total
                ));
            }
            if let Some(ms) = report.duration_ms {
                out.push_str(&format!("Time    {}\n", format_duration_ms(ms)));
            }
            if let Some(after) = &report.window_after {
                let status = if after.anchored { "active" } else { "idle" };
                let reset = after
                    .resets_at
                    .map(|r| format!(", resets at {}", r.to_rfc3339()))
                    .unwrap_or_default();
                out.push_str(&format!("Window  session: idle → {}{}\n", status, reset));
            }
            out
        }
        "skipped" => {
            let code = report.skip_reason.as_deref().unwrap_or("skipped");
            let reason = match code {
                "window_active" => "the session window is already active",
                "weekly_exhausted" => "the weekly limit is exhausted",
                "limit_reached" => "the provider reports the usage limit reached",
                "no_rolling_window" => "this plan has no rolling session window",
                "trigger_unsupported" => "triggering is not supported for this profile",
                "profile_disabled" => "profile is disabled",
                "profile_missing" => "profile no longer exists",
                other => other,
            };
            format!(
                "Skipped {} ({}): {}.\n",
                report.profile, report.provider, reason
            )
        }
        "dry_run" => {
            let cmd = report
                .command
                .as_ref()
                .map(|c| c.join(" "))
                .unwrap_or_default();
            format!(
                "Would trigger {} ({}):\n\n{}\n",
                report.profile, report.provider, cmd
            )
        }
        "unconfirmed" => {
            format!(
                "Unconfirmed {} ({}): the trigger completed but the session window did not appear active.\n",
                report.profile, report.provider
            )
        }
        _ => {
            let msg = report
                .error
                .as_ref()
                .map(|e| format!("{}: {}", e.class, e.message))
                .unwrap_or_else(|| "trigger failed".into());
            format!("Failed {} ({}): {}\n", report.profile, report.provider, msg)
        }
    }
}

pub fn render_summary(summary: &ReportSummary) -> String {
    format!(
        "Summary  {} triggered · {} skipped · {} dry run · {} failed · {} unconfirmed",
        summary.triggered, summary.skipped, summary.dry_run, summary.failed, summary.unconfirmed
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_normalize_cached() {
        let c = TokenCounters::new(11850, 6270, 8);
        assert_eq!(c.uncached_input, 5580);
        assert_eq!(c.total, 11858);
        let capped = TokenCounters::new(10, 99, 1);
        assert_eq!(capped.cached_input, 10);
        assert_eq!(capped.uncached_input, 0);
    }
}
