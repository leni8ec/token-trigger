use crate::config::Profile;
use crate::error::{AppError, AppResult};
use crate::providers::common::{TempWorkspace, TriggerEvidence, TriggerPlan};
use crate::providers::{claude, resolve_model};
use crate::usage::{UsageSnapshot, UsageWindow};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ZAI_USAGE_URL: &str = "https://api.z.ai/api/monitor/usage/quota/limit";
const ZAI_ANTHROPIC_BASE_URL: &str = "https://api.z.ai/api/anthropic";
const ROLLING_SECONDS: u64 = 18000;
const WEEKLY_SECONDS: u64 = 604800;
const MONTHLY_SECONDS: u64 = 30 * 24 * 60 * 60;

pub const ZAI_DEFAULT_PROMPT: &str = "Reply with exactly: ok. Do not use any tools.";

pub fn key_path(auth_dir: &Path) -> PathBuf {
    auth_dir.join("api_key")
}

pub fn load_api_key(auth_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(key_path(auth_dir)).ok()?;
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let key = line
        .strip_prefix("Bearer ")
        .or_else(|| line.strip_prefix("bearer "))
        .unwrap_or(line)
        .trim()
        .trim_matches('"')
        .trim();
    if key.is_empty() {
        None
    } else {
        Some(key.to_string())
    }
}

pub fn check_auth(auth_dir: &Path) -> Result<(), String> {
    if load_api_key(auth_dir).is_none() {
        return Err(format!(
            "Z.ai API key not found at {}; create that file with your Z.ai API key (experimental provider, one key per profile folder)",
            key_path(auth_dir).display()
        ));
    }
    Ok(())
}

fn parse_reset_time(v: Option<&Value>) -> Option<DateTime<Utc>> {
    match v? {
        Value::String(s) => DateTime::parse_from_rfc3339(s.trim())
            .ok()
            .map(|d| d.with_timezone(&Utc)),
        Value::Number(n) => {
            let raw = n.as_i64()?;
            if raw <= 0 {
                return None;
            }
            let ms = if raw > 100_000_000_000 {
                raw
            } else {
                raw.saturating_mul(1000)
            };
            Utc.timestamp_millis_opt(ms).single()
        }
        _ => None,
    }
}

fn parse_percent(obj: &serde_json::Map<String, Value>) -> Option<f64> {
    if let Some(p) = obj.get("percentage").and_then(|v| v.as_f64()) {
        return Some(p.clamp(0.0, 100.0));
    }
    let usage = obj
        .get("usage")
        .and_then(|v| v.as_f64())
        .filter(|v| *v > 0.0)?;
    if let Some(current) = obj.get("currentValue").and_then(|v| v.as_f64()) {
        return Some((current / usage * 100.0).clamp(0.0, 100.0));
    }
    if let Some(remaining) = obj.get("remaining").and_then(|v| v.as_f64()) {
        return Some(((usage - remaining) / usage * 100.0).clamp(0.0, 100.0));
    }
    None
}

fn build_window(
    obj: &serde_json::Map<String, Value>,
    kind: &str,
    seconds: u64,
    now: DateTime<Utc>,
) -> Option<UsageWindow> {
    let used_percent = parse_percent(obj)?;
    let parsed_reset = parse_reset_time(
        obj.get("nextResetTime")
            .or_else(|| obj.get("next_reset_time")),
    );
    let anchored = if used_percent > 0.0 {
        true
    } else if let Some(reset) = parsed_reset {
        let remaining = (reset - now).num_seconds();
        remaining > 0 && remaining <= seconds as i64 - 2
    } else {
        false
    };
    Some(UsageWindow {
        kind: kind.to_string(),
        window_seconds: seconds,
        used_percent,
        resets_at: if anchored { parsed_reset } else { None },
        anchored,
        limit_reached: used_percent >= 100.0,
    })
}

pub fn normalize_usage(value: &Value, now: DateTime<Utc>) -> AppResult<UsageSnapshot> {
    let data = value.get("data").unwrap_or(value);
    let data_obj = data.as_object().ok_or_else(|| {
        AppError::runtime("schema_changed", "Z.ai usage response has no data object")
    })?;
    if let Some(success) = value.get("success").and_then(|v| v.as_bool()) {
        if !success {
            let msg = value
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("request failed");
            return Err(AppError::runtime(
                "usage_http",
                format!("Z.ai usage request failed: {msg}"),
            ));
        }
    }
    let limits = data_obj
        .get("limits")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            AppError::runtime("schema_changed", "Z.ai usage response has no limits array")
        })?;
    let mut session: Option<UsageWindow> = None;
    let mut weekly: Option<UsageWindow> = None;
    let mut monthly: Option<UsageWindow> = None;
    for entry in limits {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let limit_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let unit = obj.get("unit").and_then(|v| v.as_u64());
        let number = obj.get("number").and_then(|v| v.as_u64());
        match limit_type {
            "TOKENS_LIMIT" | "CREDIT_LIMIT" => {
                if unit == Some(3) && number == Some(5) {
                    if session.is_none() {
                        session = build_window(obj, "session", ROLLING_SECONDS, now);
                    }
                } else if unit == Some(6) {
                    if weekly.is_none() {
                        weekly = build_window(obj, "weekly", WEEKLY_SECONDS, now);
                    }
                }
            }
            "TIME_LIMIT" if unit == Some(5) && number == Some(1) => {
                if monthly.is_none() {
                    monthly = build_window(obj, "monthly", MONTHLY_SECONDS, now);
                }
            }
            _ => {}
        }
    }
    if session.is_none() && weekly.is_none() && monthly.is_none() {
        return Err(AppError::runtime(
            "schema_changed",
            "Z.ai usage response has no recognized quota windows",
        ));
    }
    let plan = data_obj
        .get("level")
        .or_else(|| data_obj.get("planName"))
        .or_else(|| data_obj.get("plan"))
        .or_else(|| data_obj.get("plan_type"))
        .or_else(|| data_obj.get("packageName"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let limit_reached = session.as_ref().map(|w| w.limit_reached).unwrap_or(false)
        || weekly.as_ref().map(|w| w.limit_reached).unwrap_or(false);
    Ok(UsageSnapshot {
        provider: "zai".into(),
        plan,
        fetched_at: now,
        limit_reached,
        session,
        weekly,
        monthly,
        scoped: Vec::new(),
    })
}

pub fn read_usage(auth_dir: &Path) -> AppResult<UsageSnapshot> {
    let key = load_api_key(auth_dir).ok_or_else(|| {
        AppError::runtime(
            "auth_missing",
            format!(
                "Z.ai API key not found at {}; create that file with your Z.ai API key (experimental provider, one key per profile folder)",
                key_path(auth_dir).display()
            ),
        )
    })?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let auth = if key.starts_with("Bearer ") {
        key
    } else {
        format!("Bearer {key}")
    };
    let resp = match agent
        .get(ZAI_USAGE_URL)
        .set("Authorization", &auth)
        .set("Accept", "application/json")
        .call()
    {
        Ok(resp) => resp,
        Err(ureq::Error::Status(401, _)) | Err(ureq::Error::Status(403, _)) => {
            return Err(AppError::runtime(
                "auth_expired",
                format!(
                    "Z.ai API key was rejected; replace the key in {}",
                    key_path(auth_dir).display()
                ),
            ));
        }
        Err(ureq::Error::Status(429, _)) => {
            return Err(AppError::runtime(
                "rate_limited",
                "Z.ai usage endpoint is rate limited",
            ));
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(AppError::runtime(
                "usage_http",
                format!("Z.ai usage endpoint returned HTTP {code}"),
            ));
        }
        Err(e) => {
            return Err(AppError::runtime(
                "network",
                format!("Z.ai usage request failed: {e}"),
            ));
        }
    };
    let value: Value = resp.into_json().map_err(|e| {
        AppError::runtime(
            "schema_changed",
            format!("unexpected Z.ai usage response: {e}"),
        )
    })?;
    if let Some(success) = value.get("success").and_then(|v| v.as_bool()) {
        if !success {
            let msg = value
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("request failed");
            let lower = msg.to_ascii_lowercase();
            if lower.contains("coding plan")
                || lower.contains("coding_plan")
                || msg.contains("订阅")
            {
                return Err(AppError::runtime(
                    "subscription_required",
                    format!("Z.ai account has no GLM Coding Plan: {msg}"),
                ));
            }
            return Err(AppError::runtime(
                "usage_http",
                format!("Z.ai usage request failed: {msg}"),
            ));
        }
    }
    normalize_usage(&value, Utc::now())
}

pub fn prepare_trigger(
    profile: &Profile,
    config: &crate::config::Config,
) -> AppResult<TriggerPlan> {
    let resolved = resolve_model(profile, config)?;
    let auth_dir = PathBuf::from(&profile.auth_dir);
    let key = load_api_key(&auth_dir).ok_or_else(|| {
        AppError::runtime(
            "auth_missing",
            format!(
                "Z.ai API key not found at {}; create that file with your Z.ai API key",
                key_path(&auth_dir).display()
            ),
        )
    })?;
    let prompt = profile
        .prompt
        .clone()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ZAI_DEFAULT_PROMPT.to_string());
    let workspace = TempWorkspace::create()?;
    let cwd = workspace.into_path();
    let config_dir = cwd.join("claude-config");
    fs::create_dir_all(&config_dir).map_err(|e| {
        AppError::runtime(
            "io",
            format!("could not create {}: {e}", config_dir.display()),
        )
    })?;
    let program = profile
        .cli_path
        .clone()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "claude".to_string());

    let mut args: Vec<String> = vec![
        "-p".into(),
        prompt.clone(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
        "--no-session-persistence".into(),
        "--strict-mcp-config".into(),
        "--tools".into(),
        String::new(),
        "--model".into(),
        resolved.model.clone(),
        "--settings".into(),
        "{\"disableAllHooks\":true,\"promptSuggestionEnabled\":false}".into(),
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
        env: vec![
            (
                "CLAUDE_CONFIG_DIR".into(),
                config_dir.to_string_lossy().to_string(),
            ),
            ("ANTHROPIC_BASE_URL".into(), ZAI_ANTHROPIC_BASE_URL.into()),
            ("ANTHROPIC_AUTH_TOKEN".into(), key),
            ("CLAUDE_CODE_DISABLE_CLAUDE_MDS".into(), "1".into()),
            ("CLAUDE_CODE_SKIP_PROMPT_HISTORY".into(), "1".into()),
            (
                "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(),
                "1".into(),
            ),
        ],
        cwd,
        timeout_secs: config.defaults.trigger_timeout_secs(),
        model: resolved.model,
        effort: resolved.effort,
        prompt,
    })
}

pub fn execute_trigger(plan: &TriggerPlan) -> AppResult<(TriggerEvidence, u64)> {
    claude::execute_trigger(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::TokenCounters;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-29T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn normalizes_five_hour_weekly_and_mcp_windows() {
        let payload = json!({
            "code": 200,
            "success": true,
            "data": {
                "level": "pro",
                "limits": [
                    {
                        "type": "TIME_LIMIT",
                        "unit": 5,
                        "number": 1,
                        "percentage": 10,
                        "nextResetTime": 1796083200000_i64
                    },
                    {
                        "type": "TOKENS_LIMIT",
                        "unit": 3,
                        "number": 5,
                        "percentage": 8,
                        "nextResetTime": 1796032800000_i64
                    },
                    {
                        "type": "TOKENS_LIMIT",
                        "unit": 6,
                        "percentage": 70,
                        "nextResetTime": 1796419200000_i64
                    }
                ]
            }
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        assert_eq!(snap.provider, "zai");
        assert_eq!(snap.plan.as_deref(), Some("pro"));
        let session = snap.session.unwrap();
        assert_eq!(session.kind, "session");
        assert_eq!(session.window_seconds, ROLLING_SECONDS);
        assert_eq!(session.used_percent, 8.0);
        assert!(session.anchored);
        let weekly = snap.weekly.unwrap();
        assert_eq!(weekly.window_seconds, WEEKLY_SECONDS);
        assert_eq!(weekly.used_percent, 70.0);
        let monthly = snap.monthly.unwrap();
        assert_eq!(monthly.used_percent, 10.0);
        assert!(!snap.limit_reached);
    }

    #[test]
    fn zero_percent_full_length_placeholder_is_idle() {
        let payload = json!({
            "success": true,
            "data": {
                "limits": [
                    {
                        "type": "TOKENS_LIMIT",
                        "unit": 3,
                        "number": 5,
                        "percentage": 0,
                        "nextResetTime": 1796041800000_i64
                    }
                ]
            }
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        let session = snap.session.unwrap();
        assert!(!session.anchored);
        assert!(session.resets_at.is_none());
    }

    #[test]
    fn exhausted_weekly_window_sets_limit_reached() {
        let payload = json!({
            "success": true,
            "data": {
                "limits": [
                    {
                        "type": "TOKENS_LIMIT",
                        "unit": 6,
                        "percentage": 100,
                        "nextResetTime": 1796419200000_i64
                    }
                ]
            }
        });
        let snap = normalize_usage(&payload, now()).unwrap();
        assert!(snap.weekly.unwrap().limit_reached);
        assert!(snap.limit_reached);
    }

    #[test]
    fn missing_limits_is_schema_error() {
        let err = normalize_usage(&json!({"success": true, "data": {}}), now()).unwrap_err();
        assert_eq!(err.class, "schema_changed");
    }

    #[test]
    fn api_key_file_is_trimmed_and_bearer_stripped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("api_key"), "  Bearer abc.def\n").unwrap();
        assert_eq!(load_api_key(dir.path()).as_deref(), Some("abc.def"));
        assert!(check_auth(dir.path()).is_ok());
    }

    #[test]
    fn prepare_trigger_uses_zai_endpoint_and_isolated_claude_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("api_key"), "zai-test-key").unwrap();
        let profile = Profile {
            provider: "zai".into(),
            auth_dir: dir.path().to_string_lossy().to_string(),
            enabled: true,
            experimental: true,
            model: Some("glm-5.3-flash".into()),
            effort: None,
            prompt: None,
            cli_path: None,
            extra_args: None,
        };
        let plan = prepare_trigger(&profile, &crate::config::Config::default()).unwrap();
        assert_eq!(plan.program, "claude");
        assert!(plan
            .env
            .iter()
            .any(|(k, v)| k == "ANTHROPIC_BASE_URL" && v == ZAI_ANTHROPIC_BASE_URL));
        assert!(plan
            .env
            .iter()
            .any(|(k, v)| k == "ANTHROPIC_AUTH_TOKEN" && v == "zai-test-key"));
        let cfg_dir = plan
            .env
            .iter()
            .find(|(k, _)| k == "CLAUDE_CONFIG_DIR")
            .map(|(_, v)| v.clone())
            .unwrap();
        assert!(cfg_dir.starts_with(&plan.cwd.to_string_lossy().to_string()));
        assert!(!plan.args.contains(&"--effort".to_string()));
        crate::providers::common::remove_temp_workspace(&plan.cwd);
    }

    #[test]
    fn claude_stream_json_result_is_valid_trigger_proof() {
        let out = r#"{"type":"system","subtype":"init"}
{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{"input_tokens":10,"cache_read_input_tokens":2,"cache_creation_input_tokens":1,"output_tokens":3}}"#;
        let ev = claude::parse_trigger_output(out).unwrap();
        assert_eq!(ev.reply.as_deref(), Some("ok"));
        assert_eq!(
            ev.tokens,
            TokenCounters {
                input: 13,
                cached_input: 2,
                uncached_input: 11,
                output: 3,
                total: 16,
            }
        );
    }
}
