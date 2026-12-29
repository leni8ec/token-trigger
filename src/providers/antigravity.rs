use crate::config::Profile;
use crate::error::{AppError, AppResult};
use crate::providers::common::{truncate_reply, TempWorkspace, TriggerEvidence, TriggerPlan};
use crate::providers::resolve_model;
use crate::report::TokenCounters;
use crate::runner::{run, RunSpec};
use crate::usage::{ScopedWindow, UsageSnapshot, UsageWindow};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ROLLING_SECONDS: u64 = 18000;
const WEEKLY_SECONDS: u64 = 604800;

pub const ANTIGRAVITY_DEFAULT_PROMPT: &str = "Reply with exactly: ok. Do not use any tools.";

pub fn default_data_dir() -> Option<PathBuf> {
    let home = crate::paths::home_dir()?;
    let dir = home.join(".gemini").join("antigravity-cli");
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

fn cli_program(cli_path: Option<&str>) -> String {
    cli_path
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or("agy")
        .to_string()
}

pub fn check_auth(auth_dir: &Path, cli_path: Option<&str>) -> Result<(), String> {
    if !auth_dir.is_dir() {
        return Err(format!(
            "Google Antigravity config folder not found at {}; run `agy login`",
            auth_dir.display()
        ));
    }
    let program = cli_program(cli_path);
    let mut spec = RunSpec::new(program.clone());
    spec.args = vec!["login".into(), "--status".into()];
    spec.timeout = Duration::from_secs(5);
    match run(&spec) {
        Ok(out) if out.success => Ok(()),
        Ok(out) => Err(format!(
            "Google Antigravity is not signed in ({}); run `agy login`",
            crate::runner::redact_secrets(&out.tail(200))
                .trim()
                .to_string()
        )),
        Err(e) => Err(format!("could not run {program}: {}", e.message)),
    }
}

fn field_str<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(s) = obj.get(*key).and_then(|v| v.as_str()) {
            if !s.trim().is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn field_f64(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<f64> {
    for key in keys {
        match obj.get(*key) {
            Some(Value::Number(n)) => {
                if let Some(f) = n.as_f64() {
                    return Some(f);
                }
            }
            Some(Value::String(s)) => {
                if let Ok(f) = s.trim().parse::<f64>() {
                    return Some(f);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_reset_time(v: Option<&Value>) -> Option<DateTime<Utc>> {
    match v? {
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                return None;
            }
            if let Ok(d) = DateTime::parse_from_rfc3339(s) {
                return Some(d.with_timezone(&Utc));
            }
            if let Ok(d) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
                return Some(d.and_utc());
            }
            None
        }
        Value::Number(n) => {
            let value = n.as_i64()?;
            if value <= 0 {
                return None;
            }
            if value > 1_000_000_000_000 {
                Utc.timestamp_millis_opt(value).single()
            } else {
                Utc.timestamp_opt(value, 0).single()
            }
        }
        Value::Object(obj) => {
            if let Some(seconds) = obj.get("seconds").and_then(|x| x.as_i64()) {
                if seconds <= 0 {
                    return None;
                }
                let nanos = obj
                    .get("nanos")
                    .and_then(|x| x.as_i64())
                    .unwrap_or(0)
                    .max(0) as u32;
                return Utc.timestamp_opt(seconds, nanos).single();
            }
            None
        }
        _ => None,
    }
}

fn find_groups(value: &Value) -> Option<&Vec<Value>> {
    if let Some(obj) = value.as_object() {
        for key in ["groups", "quota_groups", "quotaGroups"] {
            if let Some(arr) = obj.get(key).and_then(|v| v.as_array()) {
                return Some(arr);
            }
        }
        for child in obj.values() {
            if let Some(found) = find_groups(child) {
                return Some(found);
            }
        }
    } else if let Some(arr) = value.as_array() {
        for child in arr {
            if let Some(found) = find_groups(child) {
                return Some(found);
            }
        }
    }
    None
}

fn classify_bucket(
    group_label: &str,
    bucket: &serde_json::Map<String, Value>,
) -> Option<(&'static str, u64)> {
    let mut labels: Vec<String> = Vec::new();
    for key in [
        "refresh_window_label",
        "refreshWindowLabel",
        "bucket_id",
        "bucketId",
        "display_name",
        "displayName",
        "window",
        "id",
        "description",
        "name",
    ] {
        if let Some(s) = bucket.get(key).and_then(|v| v.as_str()) {
            labels.push(s.to_string());
        }
    }
    labels.push(group_label.to_string());
    let label = labels.join(" ").to_lowercase();
    if label.contains("week")
        || label.contains("7d")
        || label.contains("7-day")
        || label.contains("7 day")
    {
        return Some(("weekly", WEEKLY_SECONDS));
    }
    if label.contains("5h")
        || label.contains("5-hour")
        || label.contains("5 hour")
        || label.contains("five hour")
        || label.contains("five-hour")
        || label.contains("five_hour")
    {
        return Some(("session", ROLLING_SECONDS));
    }
    None
}

fn parse_bucket(
    group_label: &str,
    bucket: &Value,
    now: DateTime<Utc>,
) -> Option<(&'static str, UsageWindow)> {
    let obj = bucket.as_object()?;
    let (kind, seconds) = classify_bucket(group_label, obj)?;
    let fraction = field_f64(obj, &["remaining_fraction", "remainingFraction"])?;
    let fraction = fraction.clamp(0.0, 1.0);
    let used_percent = if fraction <= 0.0 {
        100.0
    } else if fraction >= 1.0 - 1e-9 {
        0.0
    } else {
        ((1.0 - fraction) * 100.0).clamp(0.0, 100.0)
    };
    let parsed_reset = parse_reset_time(obj.get("reset_time").or_else(|| obj.get("resetTime")));
    let anchored = if used_percent > 0.0 {
        true
    } else if let Some(reset) = parsed_reset {
        let remaining = (reset - now).num_seconds();
        remaining > 0 && remaining <= seconds as i64 - 2
    } else {
        false
    };
    Some((
        kind,
        UsageWindow {
            kind: kind.to_string(),
            window_seconds: seconds,
            used_percent,
            resets_at: if anchored { parsed_reset } else { None },
            anchored,
            limit_reached: used_percent >= 100.0,
        },
    ))
}

fn recognized_group(
    group: &Value,
    now: DateTime<Utc>,
) -> Option<(String, Option<UsageWindow>, Option<UsageWindow>)> {
    let obj = group.as_object()?;
    let group_label = field_str(
        obj,
        &[
            "display_name",
            "displayName",
            "id",
            "name",
            "label",
            "group",
        ],
    )
    .unwrap_or("default");
    let buckets = obj.get("buckets")?.as_array()?;
    let mut session = None;
    let mut weekly = None;
    for bucket in buckets {
        if let Some((kind, window)) = parse_bucket(group_label, bucket, now) {
            match kind {
                "session" if session.is_none() => session = Some(window),
                "weekly" if weekly.is_none() => weekly = Some(window),
                _ => {}
            }
        }
    }
    if session.is_none() && weekly.is_none() {
        None
    } else {
        Some((group_label.to_string(), session, weekly))
    }
}

fn check_envelope_error(value: &Value) -> Option<String> {
    if let Some(obj) = value.as_object() {
        if obj.get("success").and_then(|v| v.as_bool()) == Some(false)
            || obj.get("ok").and_then(|v| v.as_bool()) == Some(false)
        {
            return Some(
                obj.get("error")
                    .or_else(|| obj.get("message"))
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "request failed".into()),
            );
        }
        if let Some(status) = obj.get("status").and_then(|v| v.as_str()) {
            let s = status.to_ascii_lowercase();
            if ["error", "failed", "failure", "denied"].contains(&s.as_str()) {
                return Some(
                    obj.get("error")
                        .or_else(|| obj.get("message"))
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| format!("status {status}")),
                );
            }
        }
        if let Some(err) = obj.get("error") {
            if err.is_object() || err.is_string() {
                return Some(err.to_string());
            }
        }
        for child in obj.values() {
            if let Some(found) = check_envelope_error(child) {
                return Some(found);
            }
        }
    } else if let Some(arr) = value.as_array() {
        for child in arr {
            if let Some(found) = check_envelope_error(child) {
                return Some(found);
            }
        }
    }
    None
}

pub fn normalize_usage(value: &Value, now: DateTime<Utc>) -> AppResult<UsageSnapshot> {
    let groups = find_groups(value).ok_or_else(|| {
        if let Some(err) = check_envelope_error(value) {
            AppError::runtime(
                "usage_http",
                format!("Google Antigravity usage failed: {err}"),
            )
        } else {
            AppError::runtime(
                "schema_changed",
                "Google Antigravity usage response has no quota groups",
            )
        }
    })?;
    let parsed: Vec<(String, Option<UsageWindow>, Option<UsageWindow>)> = groups
        .iter()
        .filter_map(|g| recognized_group(g, now))
        .collect();
    if parsed.is_empty() {
        return Err(AppError::runtime(
            "schema_changed",
            "Google Antigravity usage response has no recognized quota buckets",
        ));
    }
    let primary_idx = parsed
        .iter()
        .position(|(label, s, w)| {
            label.to_ascii_lowercase().contains("gemini") && (s.is_some() || w.is_some())
        })
        .unwrap_or(0);
    let (_, session, weekly) = parsed[primary_idx].clone();
    let mut scoped = Vec::new();
    for (idx, (label, s, w)) in parsed.iter().enumerate() {
        if idx == primary_idx {
            continue;
        }
        if let Some(sess) = s {
            scoped.push(ScopedWindow {
                label: format!("{label}: 5h"),
                window: sess.clone(),
            });
        }
        if let Some(week) = w {
            scoped.push(ScopedWindow {
                label: format!("{label}: weekly"),
                window: week.clone(),
            });
        }
    }
    let limit_reached = session.as_ref().map(|w| w.limit_reached).unwrap_or(false)
        || weekly.as_ref().map(|w| w.limit_reached).unwrap_or(false);
    Ok(UsageSnapshot {
        provider: "antigravity".into(),
        plan: None,
        fetched_at: now,
        limit_reached,
        session,
        weekly,
        monthly: None,
        scoped,
    })
}

pub fn read_usage(auth_dir: &Path, cli_path: Option<&str>) -> AppResult<UsageSnapshot> {
    let _ = auth_dir;
    let program = cli_program(cli_path);
    let mut spec = RunSpec::new(program.clone());
    spec.args = vec!["usage".into(), "--json".into()];
    spec.timeout = Duration::from_secs(10);
    let out = run(&spec).map_err(|e| {
        AppError::runtime(
            "cli_unavailable",
            format!("could not run {program} usage --json: {}", e.message),
        )
    })?;
    if out.timed_out {
        return Err(AppError::runtime(
            "network",
            "Google Antigravity usage command timed out",
        ));
    }
    if !out.success {
        let tail = out.tail(400);
        let lower = tail.to_ascii_lowercase();
        if lower.contains("sign in")
            || lower.contains("signed in")
            || lower.contains("login")
            || lower.contains("authenticate")
            || lower.contains("not signed")
        {
            return Err(AppError::runtime(
                "auth_missing",
                "Google Antigravity is not signed in; run `agy login`",
            ));
        }
        return Err(AppError::runtime(
            "usage_http",
            format!(
                "Google Antigravity usage failed ({}): {}",
                out.status_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "terminated".into()),
                crate::runner::redact_secrets(&tail)
            ),
        ));
    }
    let text = out.stdout_lossy();
    let value: Value = serde_json::from_str(text.trim()).map_err(|_| {
        AppError::runtime(
            "schema_changed",
            "Google Antigravity usage output was not valid JSON",
        )
    })?;
    normalize_usage(&value, Utc::now())
}

pub fn prepare_trigger(
    profile: &Profile,
    config: &crate::config::Config,
) -> AppResult<TriggerPlan> {
    let resolved = resolve_model(profile, config)?;
    let prompt = profile
        .prompt
        .clone()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ANTIGRAVITY_DEFAULT_PROMPT.to_string());
    let workspace = TempWorkspace::create()?;
    let cwd = workspace.into_path();
    let timeout_secs = config.defaults.trigger_timeout_secs();
    let program = cli_program(profile.cli_path.as_deref());

    let mut args: Vec<String> = vec![
        "--print".into(),
        prompt.clone(),
        "--mode".into(),
        "plan".into(),
        "--model".into(),
        resolved.model.clone(),
        "--output-format".into(),
        "json".into(),
        "--print-timeout".into(),
        format!("{timeout_secs}s"),
        "--disable-slash-commands".into(),
    ];
    if !resolved.effort.trim().is_empty() && resolved.effort != "-" && resolved.effort != "auto" {
        args.push("--effort".into());
        args.push(resolved.effort.clone());
    }
    if let Some(extra) = &profile.extra_args {
        args.extend(extra.iter().cloned());
    }

    Ok(TriggerPlan {
        program,
        args,
        env: Vec::new(),
        cwd,
        timeout_secs,
        model: resolved.model,
        effort: resolved.effort,
        prompt,
    })
}

fn number_at(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(n) = obj.get(*key).and_then(|v| v.as_u64()) {
            return Some(n);
        }
    }
    None
}

fn find_usage_object<'a>(value: &'a Value) -> Option<&'a serde_json::Map<String, Value>> {
    let input_keys = [
        "input_tokens",
        "inputTokens",
        "prompt_tokens",
        "promptTokens",
        "total_input_tokens",
        "totalInputTokens",
    ];
    let output_keys = [
        "output_tokens",
        "outputTokens",
        "completion_tokens",
        "completionTokens",
        "total_output_tokens",
        "totalOutputTokens",
    ];
    if let Some(obj) = value.as_object() {
        if number_at(obj, &input_keys).is_some() && number_at(obj, &output_keys).is_some() {
            return Some(obj);
        }
        for key in [
            "usage",
            "token_usage",
            "tokenUsage",
            "usageMetadata",
            "usage_metadata",
        ] {
            if let Some(child) = obj.get(key) {
                if let Some(found) = find_usage_object(child) {
                    return Some(found);
                }
            }
        }
        for child in obj.values() {
            if let Some(found) = find_usage_object(child) {
                return Some(found);
            }
        }
    } else if let Some(arr) = value.as_array() {
        for child in arr {
            if let Some(found) = find_usage_object(child) {
                return Some(found);
            }
        }
    }
    None
}

fn text_from_content(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Array(arr) => {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|item| match item {
                    Value::String(s) => Some(s.clone()),
                    Value::Object(obj) => {
                        field_str(obj, &["text", "content"]).map(|s| s.to_string())
                    }
                    _ => None,
                })
                .filter(|s| !s.trim().is_empty())
                .collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join(""))
            }
        }
        Value::Object(obj) => {
            for key in ["text", "response", "result", "content"] {
                if let Some(child) = obj.get(key) {
                    if let Some(text) = text_from_content(child) {
                        return Some(text);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn find_reply(value: &Value) -> Option<String> {
    if let Some(obj) = value.as_object() {
        for key in [
            "response",
            "result",
            "text",
            "content",
            "message",
            "output",
            "reply",
            "final_response",
            "answer",
        ] {
            if let Some(child) = obj.get(key) {
                if let Some(text) = text_from_content(child) {
                    if !text.trim().is_empty() {
                        return Some(text);
                    }
                }
            }
        }
        for child in obj.values() {
            if let Some(found) = find_reply(child) {
                return Some(found);
            }
        }
    } else if let Some(arr) = value.as_array() {
        for child in arr {
            if let Some(found) = find_reply(child) {
                return Some(found);
            }
        }
    }
    None
}

fn parse_trigger_value(value: &Value) -> AppResult<TriggerEvidence> {
    if let Some(err) = check_envelope_error(value) {
        return Err(AppError::runtime("trigger_failed", err));
    }
    let usage = find_usage_object(value).ok_or_else(|| {
        AppError::runtime(
            "trigger_unproven",
            "Google Antigravity produced no usage counters, so no window was started",
        )
    })?;
    let input_keys = [
        "input_tokens",
        "inputTokens",
        "prompt_tokens",
        "promptTokens",
        "total_input_tokens",
        "totalInputTokens",
    ];
    let output_keys = [
        "output_tokens",
        "outputTokens",
        "completion_tokens",
        "completionTokens",
        "total_output_tokens",
        "totalOutputTokens",
    ];
    let input_raw = number_at(usage, &input_keys).ok_or_else(|| {
        AppError::runtime(
            "trigger_unproven",
            "Google Antigravity usage object has no input token count",
        )
    })?;
    let output_raw = number_at(usage, &output_keys).ok_or_else(|| {
        AppError::runtime(
            "trigger_unproven",
            "Google Antigravity usage object has no output token count",
        )
    })?;
    let cache_read = number_at(
        usage,
        &[
            "cached_tokens",
            "cachedTokens",
            "cache_read_input_tokens",
            "cacheReadInputTokens",
            "cache_read_tokens",
            "cacheReadTokens",
            "total_cached_tokens",
            "totalCachedTokens",
        ],
    )
    .or_else(|| {
        [
            "input_tokens_details",
            "inputTokensDetails",
            "prompt_tokens_details",
            "promptTokensDetails",
        ]
        .iter()
        .filter_map(|k| usage.get(*k).and_then(|v| v.as_object()))
        .filter_map(|details| number_at(details, &["cached_tokens", "cachedTokens"]))
        .next()
    })
    .unwrap_or(0);
    let cache_write = number_at(
        usage,
        &[
            "cache_creation_input_tokens",
            "cacheCreationInputTokens",
            "cache_creation_tokens",
            "cacheCreationTokens",
        ],
    )
    .unwrap_or(0);
    let thinking = number_at(
        usage,
        &[
            "thinking_tokens",
            "thinkingTokens",
            "thinking_output_tokens",
            "thinkingOutputTokens",
            "reasoning_tokens",
            "reasoningTokens",
        ],
    )
    .unwrap_or(0);
    let anthropic_style = cache_write > 0
        || usage.get("cache_creation_input_tokens").is_some()
        || usage.get("cacheCreationInputTokens").is_some();
    let (cached, uncached_input, input_total) = if anthropic_style {
        let uncached = input_raw.saturating_add(cache_write);
        let total = uncached.saturating_add(cache_read);
        (cache_read, uncached, total)
    } else {
        let cached = cache_read.min(input_raw);
        let uncached = input_raw.saturating_sub(cached);
        (cached, uncached, input_raw)
    };
    let output = output_raw.saturating_add(thinking);
    let tokens = TokenCounters {
        input: input_total,
        cached_input: cached,
        uncached_input,
        output,
        total: input_total.saturating_add(output),
    };
    Ok(TriggerEvidence {
        reply: find_reply(value).as_deref().map(truncate_reply),
        model: None,
        tokens,
        evidence: "antigravity_json".into(),
    })
}

pub fn parse_trigger_output(stdout: &str) -> AppResult<TriggerEvidence> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Err(AppError::runtime(
            "trigger_unproven",
            "Google Antigravity produced no output",
        ));
    }
    let mut last_value: Option<Value> = None;
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(line) {
            last_value = Some(v);
        }
    }
    if let Some(v) = last_value {
        return parse_trigger_value(&v);
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return parse_trigger_value(&v);
    }
    Err(AppError::runtime(
        "trigger_unproven",
        "Google Antigravity output was not valid JSON",
    ))
}

pub fn execute_trigger(plan: &TriggerPlan) -> AppResult<(TriggerEvidence, u64)> {
    let mut spec = RunSpec::new(plan.program.clone());
    spec.args = plan.args.clone();
    spec.env = plan.env.clone();
    spec.clear_env = true;
    spec.cwd = Some(plan.cwd.clone());
    spec.timeout = Duration::from_secs(plan.timeout_secs.max(1));
    let started = Instant::now();
    let out = run(&spec)?;
    let duration_ms = started.elapsed().as_millis() as u64;
    if out.timed_out {
        return Err(AppError::runtime(
            "trigger_timeout",
            format!("trigger timed out after {} seconds", plan.timeout_secs),
        ));
    }
    if !out.success {
        return Err(AppError::runtime(
            "trigger_failed",
            format!(
                "antigravity failed ({}): {}",
                out.status_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "terminated".into()),
                crate::runner::truncate_tail(&crate::runner::redact_secrets(&out.tail(600)), 600)
            ),
        ));
    }
    let ev = parse_trigger_output(&out.stdout_lossy())?;
    Ok((ev, duration_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-29T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn normalizes_camel_case_proto_json_with_primary_gemini_group() {
        let payload = json!({
            "status": "SUCCESS",
            "command": {
                "data": {
                    "groups": [
                        {
                            "displayName": "Claude and GPT models",
                            "buckets": [
                                {"bucketId": "3p-5h", "remainingFraction": 0.9, "resetTime": "2026-12-29T11:00:00Z"}
                            ]
                        },
                        {
                            "displayName": "Gemini models",
                            "buckets": [
                                {"bucketId": "gemini-5h", "refreshWindowLabel": "5-hour", "remainingFraction": 0.85, "resetTime": "2026-12-29T12:00:00Z"},
                                {"bucketId": "gemini-weekly", "refreshWindowLabel": "Weekly", "remainingFraction": 0.5, "resetTime": "2027-01-02T10:00:00Z"}
                            ]
                        }
                    ]
                }
            }
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        let session = snap.session.unwrap();
        assert!(session.anchored);
        assert_eq!(session.kind, "session");
        assert!((session.used_percent - 15.0).abs() < 1e-6);
        let weekly = snap.weekly.unwrap();
        assert!((weekly.used_percent - 50.0).abs() < 1e-6);
        assert_eq!(weekly.window_seconds, 604800);
        assert!(!snap.scoped.is_empty());
        assert!(!snap.limit_reached);
    }

    #[test]
    fn normalizes_snake_case_idle_placeholder_as_idle() {
        let payload = json!({
            "command_result": {
                "data": {
                    "groups": [
                        {
                            "display_name": "Gemini",
                            "buckets": [
                                {"id": "5h", "window": "5h", "remaining_fraction": 1.0, "reset_time": "2026-12-29T15:00:00Z"},
                                {"id": "weekly", "remaining_fraction": 1.0, "reset_time": "2027-01-05T10:00:00Z"}
                            ]
                        }
                    ]
                }
            }
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        let session = snap.session.unwrap();
        assert!(!session.anchored);
        assert_eq!(session.used_percent, 0.0);
        assert!(session.resets_at.is_none());
        assert!(!snap.weekly.unwrap().anchored);
    }

    #[test]
    fn zero_percent_with_short_reset_is_anchored() {
        let payload = json!({
            "groups": [{
                "display_name": "Gemini",
                "buckets": [
                    {"bucket_id": "5h", "remaining_fraction": 1.0, "reset_time": "2026-12-29T12:00:00Z"}
                ]
            }]
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        let session = snap.session.unwrap();
        assert!(session.anchored);
        assert!(session.resets_at.is_some());
    }

    #[test]
    fn exhausted_bucket_marks_limit_reached() {
        let payload = json!({
            "groups": [{
                "display_name": "Gemini",
                "buckets": [
                    {"bucket_id": "5h", "remaining_fraction": 0.0, "reset_time": "2026-12-29T12:00:00Z"},
                    {"bucket_id": "weekly", "remaining_fraction": 0.0, "reset_time": "2027-01-02T10:00:00Z"}
                ]
            }]
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        assert_eq!(snap.session.unwrap().used_percent, 100.0);
        assert!(snap.limit_reached);
        assert!(snap.weekly.unwrap().limit_reached);
    }

    #[test]
    fn missing_groups_is_schema_error() {
        let err = normalize_usage(&json!({"status": "SUCCESS"}), now()).unwrap_err();
        assert_eq!(err.class, "schema_changed");
    }

    #[test]
    fn parses_json_trigger_usage_and_reply() {
        let out = json!({
            "status": "SUCCESS",
            "response": "ok",
            "usage": {
                "input_tokens": 100,
                "cached_tokens": 60,
                "output_tokens": 5,
                "thinking_output_tokens": 2
            }
        })
        .to_string();
        let ev = parse_trigger_output(&out).unwrap();
        assert_eq!(ev.reply.as_deref(), Some("ok"));
        assert_eq!(ev.tokens.input, 100);
        assert_eq!(ev.tokens.cached_input, 60);
        assert_eq!(ev.tokens.uncached_input, 40);
        assert_eq!(ev.tokens.output, 7);
        assert_eq!(ev.tokens.total, 107);
        assert_eq!(ev.evidence, "antigravity_json");
    }

    #[test]
    fn trigger_without_usage_is_unproven() {
        let err = parse_trigger_output(&json!({"status": "SUCCESS", "response": "ok"}).to_string())
            .unwrap_err();
        assert_eq!(err.class, "trigger_unproven");
    }

    #[test]
    fn prepare_trigger_builds_minimal_print_command() {
        let profile = Profile {
            provider: "antigravity".into(),
            auth_dir: "/tmp/agy".into(),
            enabled: true,
            experimental: true,
            model: None,
            effort: None,
            prompt: None,
            cli_path: None,
            extra_args: None,
        };
        let plan = prepare_trigger(&profile, &crate::config::Config::default()).unwrap();
        assert_eq!(plan.program, "agy");
        assert!(plan.args.contains(&"--print".to_string()));
        assert!(plan.args.contains(&"json".to_string()));
        assert!(plan.args.contains(&"--mode".to_string()));
        let _ = TempWorkspace::create();
        crate::providers::common::remove_temp_workspace(&plan.cwd);
    }
}
