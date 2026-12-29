use crate::config::Profile;
use crate::error::{AppError, AppResult};
use crate::paths::{home_dir, normalize_path};
use crate::providers::common::{truncate_reply, TempWorkspace, TriggerEvidence, TriggerPlan};
use crate::providers::resolve_model;
use crate::report::TokenCounters;
use crate::runner::{run, RunSpec};
use crate::usage::{UsageSnapshot, UsageWindow};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const OPENCODE_USAGE_URL: &str = "https://opencode.ai/zen/go/v1/usage";
const ROLLING_SECONDS: u64 = 18000;
const WEEKLY_SECONDS: u64 = 604800;
const MONTHLY_SECONDS: u64 = 30 * 24 * 60 * 60;

pub const OPENCODE_DEFAULT_PROMPT: &str = "Reply with exactly: ok. Do not use any tools.";

pub fn has_store(dir: &Path) -> bool {
    dir.join("opencode.db").is_file() || dir.join("auth.json").is_file()
}

/// Candidate OpenCode data directories, most specific first.
pub fn candidate_data_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let add = |dirs: &mut Vec<PathBuf>, p: PathBuf| {
        let p = normalize_path(&p);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        add(&mut dirs, PathBuf::from(xdg).join("opencode"));
    }
    if let Some(home) = home_dir() {
        add(
            &mut dirs,
            home.join(".local").join("share").join("opencode"),
        );
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        add(&mut dirs, PathBuf::from(local).join("opencode"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        add(&mut dirs, PathBuf::from(appdata).join("opencode"));
    }
    if let Some(home) = home_dir() {
        add(
            &mut dirs,
            home.join("Library")
                .join("Application Support")
                .join("opencode"),
        );
    }
    dirs
}

pub fn default_data_dir() -> Option<PathBuf> {
    candidate_data_dirs().into_iter().find(|d| has_store(d))
}

fn extract_credential(value: &Value, now_ms: i64) -> Option<String> {
    match value {
        Value::Array(items) => items.iter().find_map(|v| extract_credential(v, now_ms)),
        Value::Object(map) => {
            if map.get("type").and_then(|v| v.as_str()) == Some("oauth") {
                if let Some(expires) = map.get("expires").and_then(|v| v.as_f64()) {
                    if (expires as i64) <= now_ms {
                        return None;
                    }
                }
                return map
                    .get("access")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
            }
            for key in ["key", "apiKey", "access", "token"] {
                if let Some(s) = map
                    .get(key)
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Some(s.to_string());
                }
            }
            None
        }
        _ => None,
    }
}

fn db_credentials(auth_dir: &Path, now_ms: i64) -> Vec<String> {
    let db_path = auth_dir.join("opencode.db");
    if !db_path.is_file() {
        return Vec::new();
    }
    let Ok(conn) = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "select value from credential where integration_id = ?1 and coalesce(active, 1) = 1 order by (active is 1) desc limit 1",
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for id in ["opencode-go", "opencode"] {
        let value: Result<String, _> = stmt.query_row(params![id], |row| row.get(0));
        let Ok(raw) = value else { continue };
        let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if let Some(cred) = extract_credential(&parsed, now_ms) {
            out.push(cred);
        }
    }
    out
}

fn auth_file_credentials(auth_dir: &Path, now_ms: i64) -> Vec<String> {
    let path = auth_dir.join("auth.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(store) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(obj) = store.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for id in ["opencode-go", "opencode"] {
        if let Some(v) = obj.get(id) {
            if let Some(cred) = extract_credential(v, now_ms) {
                out.push(cred);
            }
        }
    }
    out
}

/// Credential candidates in priority order: database, then legacy auth.json.
/// Only the profile's own data directory is used; ambient provider env keys are not read.
pub fn credential_candidates(auth_dir: &Path) -> Vec<String> {
    let now_ms = Utc::now().timestamp_millis();
    let mut out: Vec<String> = Vec::new();
    out.extend(db_credentials(auth_dir, now_ms));
    out.extend(auth_file_credentials(auth_dir, now_ms));
    let mut seen = BTreeSet::new();
    out.retain(|k| seen.insert(k.clone()));
    out
}

pub fn check_auth(auth_dir: &Path) -> Result<(), String> {
    if credential_candidates(auth_dir).is_empty() {
        return Err(format!(
            "OpenCode Go credential not found in {} (opencode.db/auth.json); run `opencode auth login`",
            auth_dir.display()
        ));
    }
    Ok(())
}

fn parse_window(
    v: Option<&Value>,
    kind: &str,
    seconds: u64,
    now: DateTime<Utc>,
) -> Option<UsageWindow> {
    let obj = v?.as_object()?;
    let percent = obj.get("percent").and_then(|x| x.as_f64())?;
    let resets_at = obj
        .get("resetsAt")
        .and_then(|x| x.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc));
    // Idle OpenCode Go windows report a full-length placeholder reset that slides forward
    // on every read. Treat zero-percent windows as idle unless the reset is closer than the
    // full window length (allowing 2 seconds for clock/request skew).
    let anchored = if percent > 0.0 {
        true
    } else if let Some(reset) = resets_at {
        let remaining = (reset - now).num_seconds();
        remaining > 0 && remaining <= seconds as i64 - 2
    } else {
        false
    };
    Some(UsageWindow {
        kind: kind.to_string(),
        window_seconds: seconds,
        used_percent: percent,
        resets_at: if anchored { resets_at } else { None },
        anchored,
        limit_reached: percent >= 100.0,
    })
}

pub fn normalize_usage(value: &Value, now: DateTime<Utc>) -> AppResult<UsageSnapshot> {
    let usage = value
        .get("usage")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::runtime(
                "schema_changed",
                "OpenCode usage response has no usage object",
            )
        })?;
    let session = parse_window(usage.get("rolling"), "session", ROLLING_SECONDS, now);
    let weekly = parse_window(usage.get("weekly"), "weekly", WEEKLY_SECONDS, now);
    let monthly = parse_window(usage.get("monthly"), "monthly", MONTHLY_SECONDS, now);
    if session.is_none() && weekly.is_none() && monthly.is_none() {
        return Err(AppError::runtime(
            "schema_changed",
            "OpenCode usage response has no recognized windows",
        ));
    }
    let limit_reached = [session.as_ref(), weekly.as_ref(), monthly.as_ref()]
        .into_iter()
        .flatten()
        .any(|w| w.limit_reached);
    Ok(UsageSnapshot {
        provider: "opencode".into(),
        plan: None,
        fetched_at: now,
        limit_reached,
        session,
        weekly,
        monthly,
        scoped: vec![],
    })
}

pub fn read_usage(auth_dir: &Path) -> AppResult<UsageSnapshot> {
    let keys = credential_candidates(auth_dir);
    if keys.is_empty() {
        return Err(AppError::runtime(
            "auth_missing",
            format!(
                "OpenCode Go credential not found in {} (opencode.db/auth.json); run `opencode auth login`",
                auth_dir.display()
            ),
        ));
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let mut unentitled = false;
    for key in keys {
        match agent
            .get(OPENCODE_USAGE_URL)
            .set("Authorization", &format!("Bearer {key}"))
            .set("Accept", "application/json")
            .call()
        {
            Ok(resp) => {
                let value: Value = resp.into_json().map_err(|e| {
                    AppError::runtime(
                        "schema_changed",
                        format!("unexpected OpenCode usage response: {e}"),
                    )
                })?;
                return normalize_usage(&value, Utc::now());
            }
            Err(ureq::Error::Status(401, _)) => continue,
            Err(ureq::Error::Status(403, resp)) => {
                let is_entitlement = resp
                    .into_json::<Value>()
                    .ok()
                    .and_then(|v| {
                        v.get("error")
                            .and_then(|e| e.get("type"))
                            .and_then(|t| t.as_str())
                            .map(|t| t == "EntitlementError")
                    })
                    .unwrap_or(false);
                if is_entitlement {
                    unentitled = true;
                    continue;
                }
                return Err(AppError::runtime(
                    "usage_http",
                    "OpenCode usage endpoint returned HTTP 403",
                ));
            }
            Err(ureq::Error::Status(429, _)) => {
                return Err(AppError::runtime(
                    "rate_limited",
                    "OpenCode usage endpoint is rate limited",
                ));
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(AppError::runtime(
                    "usage_http",
                    format!("OpenCode usage endpoint returned HTTP {code}"),
                ));
            }
            Err(e) => {
                return Err(AppError::runtime(
                    "network",
                    format!("OpenCode usage request failed: {e}"),
                ));
            }
        }
    }
    if unentitled {
        Err(AppError::runtime(
            "subscription_required",
            "OpenCode credentials are valid but the account has no Go subscription",
        ))
    } else {
        Err(AppError::runtime(
            "auth_expired",
            "OpenCode credentials were rejected; run `opencode auth login`",
        ))
    }
}

pub fn prepare_trigger(
    profile: &Profile,
    config: &crate::config::Config,
) -> AppResult<TriggerPlan> {
    let resolved = resolve_model(profile, config)?;
    let auth_path = PathBuf::from(&profile.auth_dir);
    if auth_path.file_name().and_then(|n| n.to_str()) != Some("opencode") {
        return Err(AppError::usage(format!(
            "OpenCode Go profile auth_dir must be an OpenCode data folder named 'opencode' (got {}); pass --auth-dir pointing at the OpenCode data directory",
            profile.auth_dir
        )));
    }
    let prompt = profile
        .prompt
        .clone()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| OPENCODE_DEFAULT_PROMPT.to_string());
    let workspace = TempWorkspace::create()?;
    let cwd = workspace.into_path();

    let program = profile
        .cli_path
        .clone()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "opencode".to_string());

    let mut args: Vec<String> = vec![
        "run".into(),
        "--standalone".into(),
        "--model".into(),
        resolved.model.clone(),
        "--format".into(),
        "json".into(),
        "--title".into(),
        "token-trigger".into(),
        "--archived".into(),
    ];
    if let Some(extra) = &profile.extra_args {
        args.extend(extra.iter().cloned());
    }
    args.push(prompt.clone());

    let mut env: Vec<(String, String)> = Vec::new();
    for key in [
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
        "OPENCODE_CONFIG_CONTENT",
    ] {
        if let Ok(v) = std::env::var(key) {
            env.push((key.to_string(), v));
        }
    }
    // Point the CLI at the profile's data directory (`.../opencode`).
    if let Some(parent) = auth_path.parent() {
        env.retain(|(k, _)| k != "XDG_DATA_HOME");
        env.push(("XDG_DATA_HOME".into(), parent.to_string_lossy().to_string()));
    }

    Ok(TriggerPlan {
        program,
        args,
        env,
        cwd,
        timeout_secs: config.defaults.trigger_timeout_secs(),
        model: resolved.model,
        effort: resolved.effort,
        prompt,
    })
}

fn add_u64(target: &mut u64, value: Option<&Value>) {
    if let Some(n) = value.and_then(|v| v.as_u64()) {
        *target = target.saturating_add(n);
    }
}

pub fn parse_trigger_output(stdout: &str) -> AppResult<TriggerEvidence> {
    let mut reply: Option<String> = None;
    let mut input_uncached: u64 = 0;
    let mut cache_read: u64 = 0;
    let mut cache_write: u64 = 0;
    let mut output: u64 = 0;
    let mut reasoning: u64 = 0;
    let mut steps: usize = 0;
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let outer_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let part = v.get("part").unwrap_or(&v);
        let part_type = part.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if outer_type == "error" || part_type == "error" {
            let msg = v
                .get("error")
                .or_else(|| part.get("error"))
                .map(|e| e.to_string())
                .unwrap_or_else(|| "opencode reported an error".into());
            return Err(AppError::runtime("trigger_failed", msg));
        }
        if outer_type == "text" || part_type == "text" {
            if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                reply = Some(text.to_string());
            }
        }
        if outer_type == "step_finish" || part_type == "step-finish" {
            let tokens = part
                .get("tokens")
                .and_then(|t| t.as_object())
                .ok_or_else(|| {
                    AppError::runtime(
                        "trigger_unproven",
                        "opencode step_finish event carries no token counters",
                    )
                })?;
            if tokens.get("input").and_then(|x| x.as_u64()).is_none()
                || tokens.get("output").and_then(|x| x.as_u64()).is_none()
            {
                return Err(AppError::runtime(
                    "trigger_unproven",
                    "opencode step_finish token counters are incomplete",
                ));
            }
            steps += 1;
            add_u64(&mut input_uncached, tokens.get("input"));
            add_u64(&mut output, tokens.get("output"));
            add_u64(&mut reasoning, tokens.get("reasoning"));
            if let Some(cache) = tokens.get("cache") {
                add_u64(&mut cache_read, cache.get("read"));
                add_u64(&mut cache_write, cache.get("write"));
            }
        }
    }
    if steps == 0 {
        return Err(AppError::runtime(
            "trigger_unproven",
            "opencode produced no step_finish event, so no window was started",
        ));
    }
    let uncached_input = input_uncached.saturating_add(cache_write);
    let input_total = uncached_input.saturating_add(cache_read);
    let output_total = output.saturating_add(reasoning);
    let tokens = TokenCounters {
        input: input_total,
        cached_input: cache_read,
        uncached_input,
        output: output_total,
        total: input_total.saturating_add(output_total),
    };
    Ok(TriggerEvidence {
        reply: reply.as_deref().map(truncate_reply),
        model: None,
        tokens,
        evidence: "step_finish".into(),
    })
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
                "opencode failed ({}): {}",
                out.status_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "terminated".into()),
                crate::runner::truncate_tail(&out.tail(600), 600)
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

    #[test]
    fn normalizes_usage_with_three_windows() {
        let now = DateTime::parse_from_rfc3339("2026-12-28T18:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "usage": {
                "rolling": {"status": "ok", "percent": 1, "resetsAt": "2026-12-28T19:06:57.000Z"},
                "weekly": {"status": "ok", "percent": 4, "resetsAt": "2027-01-04T00:00:00.000Z"},
                "monthly": {"status": "ok", "percent": 86, "resetsAt": "2027-01-16T13:43:09.000Z"}
            }
        });
        let snap = normalize_usage(&payload, now).unwrap();
        let session = snap.session.unwrap();
        assert!(session.anchored);
        assert_eq!(session.used_percent, 1.0);
        assert_eq!(snap.weekly.unwrap().window_seconds, WEEKLY_SECONDS);
        let monthly = snap.monthly.unwrap();
        assert_eq!(monthly.kind, "monthly");
        assert_eq!(monthly.used_percent, 86.0);
    }

    #[test]
    fn zero_percent_without_reset_is_idle() {
        let now = Utc::now();
        let payload = json!({
            "usage": {
                "rolling": {"status": "ok", "percent": 0},
                "weekly": {"status": "ok", "percent": 0},
                "monthly": {"status": "ok", "percent": 0}
            }
        });
        let snap = normalize_usage(&payload, now).unwrap();
        assert!(!snap.session.unwrap().anchored);
    }

    #[test]
    fn zero_percent_with_full_length_placeholder_reset_is_idle() {
        let now = DateTime::parse_from_rfc3339("2026-12-29T10:17:45.906Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "usage": {
                "rolling": {"status": "ok", "percent": 0, "resetsAt": "2026-12-29T15:17:45.853Z"},
                "weekly": {"status": "ok", "percent": 70, "resetsAt": "2026-12-29T10:17:45.900Z"}
            }
        });
        let snap = normalize_usage(&payload, now).unwrap();
        let session = snap.session.unwrap();
        assert!(!session.anchored);
        assert!(session.resets_at.is_none());
    }

    #[test]
    fn zero_percent_with_short_reset_is_anchored() {
        let now = DateTime::parse_from_rfc3339("2026-12-29T10:17:45.906Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "usage": {
                "rolling": {"status": "ok", "percent": 0, "resetsAt": "2026-12-29T14:00:00.000Z"}
            }
        });
        let snap = normalize_usage(&payload, now).unwrap();
        let session = snap.session.unwrap();
        assert!(session.anchored);
        assert!(session.resets_at.is_some());
    }

    #[test]
    fn parses_step_finish_tokens_and_text() {
        let out = r#"{"type":"step_start","part":{"type":"step-start"}}
{"type":"text","part":{"type":"text","text":"ok"}}
{"type":"step_finish","part":{"type":"step-finish","reason":"stop","tokens":{"input":10526,"output":3,"reasoning":63,"cache":{"read":1792,"write":0}}}}"#;
        let ev = parse_trigger_output(out).unwrap();
        assert_eq!(ev.reply.as_deref(), Some("ok"));
        assert_eq!(ev.tokens.cached_input, 1792);
        assert_eq!(ev.tokens.uncached_input, 10526);
        assert_eq!(ev.tokens.input, 12318);
        assert_eq!(ev.tokens.output, 66);
        assert_eq!(ev.tokens.total, 12384);
        assert_eq!(ev.evidence, "step_finish");
    }

    #[test]
    fn missing_step_finish_is_failure() {
        let out = r#"{"type":"step_start","part":{"type":"step-start"}}"#;
        assert!(parse_trigger_output(out).is_err());
    }

    #[test]
    fn step_finish_without_tokens_is_failure() {
        let out = r#"{"type":"step_finish","part":{"type":"step-finish","reason":"stop"}}
{"type":"step_finish","part":{"type":"step-finish","tokens":{"input":10}}}"#;
        let err = parse_trigger_output(out).unwrap_err();
        assert_eq!(err.class, "trigger_unproven");
    }

    #[test]
    fn rejects_opencode_auth_dir_not_named_opencode() {
        let profile = Profile {
            provider: "opencode".into(),
            auth_dir: "C:\\data\\other".into(),
            enabled: true,
            experimental: false,
            model: None,
            effort: None,
            prompt: None,
            cli_path: None,
            extra_args: None,
        };
        let err = prepare_trigger(&profile, &crate::config::Config::default()).unwrap_err();
        assert_eq!(err.class, "usage");
    }

    #[test]
    fn credential_extraction_handles_oauth_and_api_keys() {
        let now = 1_000_000;
        assert_eq!(
            extract_credential(
                &json!({"type":"oauth","access":"abc","expires": now + 1000}),
                now
            )
            .as_deref(),
            Some("abc")
        );
        assert_eq!(
            extract_credential(
                &json!({"type":"oauth","access":"abc","expires": now - 1000}),
                now
            ),
            None
        );
        assert_eq!(
            extract_credential(&json!({"apiKey":"k1"}), now).as_deref(),
            Some("k1")
        );
    }
}
