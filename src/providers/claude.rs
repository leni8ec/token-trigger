use crate::config::Profile;
use crate::error::{AppError, AppResult};
use crate::providers::common::{truncate_reply, TempWorkspace, TriggerEvidence, TriggerPlan};
use crate::providers::resolve_model;
use crate::report::TokenCounters;
use crate::runner::{run, RunSpec};
use crate::usage::{ScopedWindow, UsageSnapshot, UsageWindow};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const CLAUDE_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const CLAUDE_TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const CLAUDE_OAUTH_BETA: &str = "oauth-2025-04-20";
const CLAUDE_API_VERSION: &str = "2023-06-01";
const CLAUDE_USER_AGENT: &str = "claude-cli/2.1.358 (external, cli)";
const CLAUDE_KEYCHAIN_SERVICE_BASE: &str = "Claude Code-credentials";
const FIVE_HOURS: u64 = 18000;
const WEEKLY: u64 = 604800;

#[derive(Debug, Clone)]
enum AuthSource {
    File(PathBuf),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Keychain {
        service: String,
        account: Option<String>,
    },
}

#[derive(Debug, Clone)]
struct ClaudeAuth {
    auth_dir: PathBuf,
    access_token: String,
    refresh_token: Option<String>,
    raw: Value,
    wrapped: bool,
    source: AuthSource,
}

pub fn credentials_path(auth_dir: &Path) -> PathBuf {
    auth_dir.join(".credentials.json")
}

fn default_claude_dir() -> Option<PathBuf> {
    crate::paths::home_dir().map(|home| home.join(".claude"))
}

fn keychain_service_name(auth_dir: &Path, default_dir: Option<&Path>) -> String {
    let normalized = |path: &Path| {
        path.to_string_lossy()
            .trim_end_matches(['/', '\\'])
            .to_string()
    };
    let is_default = default_dir
        .map(|dir| normalized(dir) == normalized(auth_dir))
        .unwrap_or(false);
    if is_default {
        return CLAUDE_KEYCHAIN_SERVICE_BASE.to_string();
    }
    let digest = Sha256::digest(auth_dir.to_string_lossy().as_bytes());
    let suffix: String = digest[..4].iter().map(|b| format!("{b:02x}")).collect();
    format!("{CLAUDE_KEYCHAIN_SERVICE_BASE}-{suffix}")
}

fn keychain_service(auth_dir: &Path) -> String {
    let default = default_claude_dir();
    keychain_service_name(auth_dir, default.as_deref())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_keychain_account(output: &str) -> Option<String> {
    let marker = "\"acct\"<blob>=\"";
    let start = output.find(marker)? + marker.len();
    let rest = &output[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn keychain_read(service: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", service, "-w"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        None
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn keychain_account(service: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", service])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        parse_keychain_account(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        None
    }
}

fn keychain_write(service: &str, account: Option<&str>, blob: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let mut args: Vec<&str> = vec!["add-generic-password", "-U", "-s", service, "-w", blob];
        if let Some(account) = account.filter(|value| !value.is_empty()) {
            args.push("-a");
            args.push(account);
        }
        let output = std::process::Command::new("/usr/bin/security")
            .args(&args)
            .output()
            .map_err(|e| format!("could not run /usr/bin/security: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "security add-generic-password failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, account, blob);
        Err("macOS Keychain is not available on this platform".to_string())
    }
}

pub fn check_auth(auth_dir: &Path) -> Result<(), String> {
    load_auth(auth_dir).map(|_| ()).map_err(|e| e.message)
}

fn parse_auth_text(
    auth_dir: &Path,
    text: &str,
    source: AuthSource,
    origin: &str,
) -> AppResult<ClaudeAuth> {
    let raw: Value = serde_json::from_str(text).map_err(|e| {
        AppError::runtime("auth_error", format!("invalid credentials from {origin}: {e}"))
    })?;
    let (wrapper, wrapped) = match raw.get("claudeAiOauth").and_then(|v| v.as_object()) {
        Some(_) => (
            raw.get("claudeAiOauth").cloned().unwrap_or(Value::Null),
            true,
        ),
        None => (raw.clone(), false),
    };
    let access = wrapper
        .get("accessToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if access.is_empty() {
        return Err(AppError::runtime(
            "auth_error",
            format!("{origin} has no claudeAiOauth.accessToken"),
        ));
    }
    Ok(ClaudeAuth {
        auth_dir: auth_dir.to_path_buf(),
        access_token: access,
        refresh_token: wrapper
            .get("refreshToken")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        raw,
        wrapped,
        source,
    })
}

fn load_auth(auth_dir: &Path) -> AppResult<ClaudeAuth> {
    #[cfg(target_os = "macos")]
    {
        let service = keychain_service(auth_dir);
        if let Some(blob) = keychain_read(&service) {
            let account = keychain_account(&service);
            return parse_auth_text(
                auth_dir,
                &blob,
                AuthSource::Keychain {
                    service: service.clone(),
                    account,
                },
                &format!("macOS Keychain item `{service}`"),
            );
        }
    }
    let path = credentials_path(auth_dir);
    if !path.is_file() {
        let missing = if cfg!(target_os = "macos") {
            format!(
                "Claude Code credentials not found in macOS Keychain (`{}`) or at {}; run `tt auth login <profile>` or `CLAUDE_CONFIG_DIR={} claude auth login`",
                keychain_service(auth_dir),
                path.display(),
                auth_dir.display()
            )
        } else {
            format!(
                "Claude Code credentials not found at {}; run `tt auth login <profile>` or `CLAUDE_CONFIG_DIR={} claude auth login`",
                path.display(),
                auth_dir.display()
            )
        };
        return Err(AppError::runtime("auth_missing", missing));
    }
    let text = fs::read_to_string(&path).map_err(|e| {
        AppError::runtime(
            "auth_error",
            format!("could not read {}: {e}", path.display()),
        )
    })?;
    let origin = path.display().to_string();
    parse_auth_text(auth_dir, &text, AuthSource::File(path), &origin)
}

fn persist_auth(
    auth: &mut ClaudeAuth,
    access: String,
    refresh: Option<String>,
    expires_in: Option<i64>,
) -> AppResult<()> {
    auth.access_token = access.clone();
    if let Some(r) = refresh {
        auth.refresh_token = Some(r.clone());
    }
    let expires_at = expires_in.map(|secs| Utc::now().timestamp_millis() + secs * 1000);

    if auth.wrapped {
        if let Some(obj) = auth
            .raw
            .get_mut("claudeAiOauth")
            .and_then(|v| v.as_object_mut())
        {
            obj.insert("accessToken".into(), json!(access));
            if let Some(r) = &auth.refresh_token {
                obj.insert("refreshToken".into(), json!(r));
            }
            if let Some(e) = expires_at {
                obj.insert("expiresAt".into(), json!(e));
            }
        }
    } else if let Some(obj) = auth.raw.as_object_mut() {
        obj.insert("accessToken".into(), json!(access));
        if let Some(r) = &auth.refresh_token {
            obj.insert("refreshToken".into(), json!(r));
        }
        if let Some(e) = expires_at {
            obj.insert("expiresAt".into(), json!(e));
        }
    }
    match auth.source.clone() {
        AuthSource::File(path) => {
            let text = serde_json::to_string_pretty(&auth.raw)?;
            crate::paths::write_atomic_file(&path, text.as_bytes(), true).map_err(|e| {
                AppError::runtime(
                    "auth_error",
                    format!("could not update {}: {e}", path.display()),
                )
            })?;
        }
        AuthSource::Keychain { service, account } => {
            let text = serde_json::to_string(&auth.raw)?;
            keychain_write(&service, account.as_deref(), &text).map_err(|e| {
                AppError::runtime(
                    "auth_error",
                    format!("could not update macOS Keychain item `{service}`: {e}"),
                )
            })?;
        }
    }
    Ok(())
}

fn refresh_auth(auth: &mut ClaudeAuth) -> AppResult<()> {
    let lock_name = crate::paths::auth_lock_name("claude", &auth.auth_dir);
    let _lock = crate::paths::acquire_lock(&lock_name)?;
    // Another process may have refreshed while we waited for the lock.
    let mut working = load_auth(&auth.auth_dir)?;
    if working.access_token != auth.access_token {
        *auth = working;
        return Ok(());
    }
    let Some(refresh) = working
        .refresh_token
        .clone()
        .or_else(|| auth.refresh_token.clone())
    else {
        return Err(AppError::runtime(
            "auth_expired",
            "Claude access token expired and no refreshToken is available; run `tt auth login <profile>`",
        ));
    };
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let body = json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh,
        "client_id": CLAUDE_CLIENT_ID,
    });
    let response = agent
        .post(CLAUDE_TOKEN_URL)
        .set("Content-Type", "application/json")
        .send_json(body);
    let resp = match response {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => {
            return Err(AppError::runtime(
                "auth_expired",
                format!("Claude token refresh was rejected (HTTP {code}); run `tt auth login <profile>`"),
            ));
        }
        Err(e) => {
            return Err(AppError::runtime(
                "network",
                format!("Claude token refresh failed: {e}"),
            ));
        }
    };
    let value: Value = resp
        .into_json()
        .map_err(|e| AppError::runtime("auth_error", format!("invalid refresh response: {e}")))?;
    let access = value
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if access.is_empty() {
        return Err(AppError::runtime(
            "auth_error",
            "Claude token refresh returned no access_token",
        ));
    }
    let refresh = value
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let expires_in = value.get("expires_in").and_then(|v| v.as_i64());
    persist_auth(&mut working, access, refresh, expires_in)?;
    *auth = working;
    Ok(())
}

fn http_get_usage(auth: &mut ClaudeAuth) -> AppResult<Value> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    for attempt in 0..2 {
        match agent
            .get(CLAUDE_USAGE_URL)
            .set("Authorization", &format!("Bearer {}", auth.access_token))
            .set("Accept", "application/json")
            .set("anthropic-beta", CLAUDE_OAUTH_BETA)
            .set("anthropic-version", CLAUDE_API_VERSION)
            .set("User-Agent", CLAUDE_USER_AGENT)
            .call()
        {
            Ok(resp) => {
                let text = resp.into_string().map_err(|e| {
                    AppError::runtime(
                        "network",
                        format!("could not read Claude usage response: {e}"),
                    )
                })?;
                return serde_json::from_str(&text).map_err(|e| {
                    AppError::runtime(
                        "schema_changed",
                        format!("unexpected Claude usage response: {e}"),
                    )
                });
            }
            Err(ureq::Error::Status(401, _)) if attempt == 0 => {
                refresh_auth(auth)?;
            }
            Err(ureq::Error::Status(429, resp)) => {
                let retry = resp.header("Retry-After").unwrap_or("").to_string();
                return Err(AppError::runtime(
                    "rate_limited",
                    if retry.is_empty() {
                        "Claude usage endpoint returned HTTP 429 (rate limited or subscription access disabled)".to_string()
                    } else {
                        format!(
                            "Claude usage endpoint is rate limited; retry after {retry} seconds"
                        )
                    },
                ));
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(AppError::runtime(
                    if code == 401 {
                        "auth_expired"
                    } else {
                        "usage_http"
                    },
                    format!("Claude usage endpoint returned HTTP {code}"),
                ));
            }
            Err(e) => {
                return Err(AppError::runtime(
                    "network",
                    format!("Claude usage request failed: {e}"),
                ));
            }
        }
    }
    Err(AppError::runtime(
        "auth_expired",
        "Claude authentication failed",
    ))
}

fn parse_time(v: &Value) -> Option<DateTime<Utc>> {
    if let Some(s) = v.as_str() {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            return Some(dt.with_timezone(&Utc));
        }
    }
    if let Some(n) = v.as_i64() {
        return DateTime::<Utc>::from_timestamp(n, 0);
    }
    None
}

fn parse_window(
    v: Option<&Value>,
    kind: &str,
    seconds: u64,
    now: DateTime<Utc>,
) -> Option<UsageWindow> {
    let obj = v?.as_object()?;
    let util = obj.get("utilization").and_then(|x| x.as_f64())?;
    let resets = obj.get("resets_at").and_then(parse_time);
    let anchored = util > 0.0 || resets.map(|r| r > now).unwrap_or(false);
    Some(UsageWindow {
        kind: kind.to_string(),
        window_seconds: seconds,
        used_percent: util,
        resets_at: if anchored { resets } else { None },
        anchored,
        limit_reached: util >= 100.0,
    })
}

pub fn normalize_usage(value: &Value, now: DateTime<Utc>) -> AppResult<UsageSnapshot> {
    let obj = value.as_object().ok_or_else(|| {
        AppError::runtime("schema_changed", "Claude usage response is not an object")
    })?;
    let session = parse_window(obj.get("five_hour"), "session", FIVE_HOURS, now);
    let weekly = parse_window(obj.get("seven_day"), "weekly", WEEKLY, now);
    let mut scoped = Vec::new();
    for (key, val) in obj {
        if key.starts_with("five_hour_") {
            if let Some(mut w) = parse_window(Some(val), key, FIVE_HOURS, now) {
                w.kind = key.clone();
                scoped.push(ScopedWindow {
                    label: key.clone(),
                    window: w,
                });
            }
        } else if key.starts_with("seven_day_") {
            if let Some(mut w) = parse_window(Some(val), key, WEEKLY, now) {
                w.kind = key.clone();
                scoped.push(ScopedWindow {
                    label: key.clone(),
                    window: w,
                });
            }
        }
    }
    let limit_reached = [session.as_ref(), weekly.as_ref()]
        .into_iter()
        .flatten()
        .any(|w| w.limit_reached || w.used_percent >= 100.0);
    Ok(UsageSnapshot {
        provider: "claude".into(),
        plan: obj
            .get("plan")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        fetched_at: now,
        limit_reached,
        session,
        weekly,
        monthly: None,
        scoped,
    })
}

pub fn read_usage(auth_dir: &Path) -> AppResult<UsageSnapshot> {
    let mut auth = load_auth(auth_dir)?;
    let value = http_get_usage(&mut auth)?;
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
        .unwrap_or_else(|| ".".to_string());
    let workspace = TempWorkspace::create()?;
    let cwd = workspace.into_path();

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
        "--effort".into(),
        resolved.effort.clone(),
        "--settings".into(),
        "{\"disableAllHooks\":true,\"promptSuggestionEnabled\":false}".into(),
    ];
    if let Some(extra) = &profile.extra_args {
        args.extend(extra.iter().cloned());
    }

    Ok(TriggerPlan {
        program,
        args,
        env: vec![
            ("CLAUDE_CONFIG_DIR".into(), profile.auth_dir.clone()),
            ("CLAUDE_CODE_DISABLE_CLAUDE_MDS".into(), "1".into()),
            ("CLAUDE_CODE_SKIP_PROMPT_HISTORY".into(), "1".into()),
        ],
        cwd,
        timeout_secs: config.defaults.trigger_timeout_secs(),
        model: resolved.model,
        effort: resolved.effort,
        prompt,
    })
}

pub fn parse_trigger_output(stdout: &str) -> AppResult<TriggerEvidence> {
    let mut owned: Option<Value> = None;
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(line) {
            if v.get("type").and_then(|t| t.as_str()) == Some("result") {
                owned = Some(v);
            }
        }
    }
    let v = owned.ok_or_else(|| {
        AppError::runtime(
            "trigger_unproven",
            "claude produced no result event, so no window was started",
        )
    })?;
    if v.get("is_error").and_then(|x| x.as_bool()).unwrap_or(false) {
        let msg = v
            .get("result")
            .or_else(|| v.get("error"))
            .map(|x| x.to_string())
            .unwrap_or_else(|| "claude result reported an error".into());
        return Err(AppError::runtime("trigger_failed", msg));
    }
    let usage = v
        .get("usage")
        .ok_or_else(|| AppError::runtime("trigger_unproven", "claude result event has no usage"))?;
    let input_tokens = usage
        .get("input_tokens")
        .and_then(|x| x.as_u64())
        .ok_or_else(|| {
            AppError::runtime(
                "trigger_unproven",
                "claude result event usage has no input_tokens",
            )
        })?;
    let cache_read = usage
        .get("cache_read_input_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let cache_write = usage
        .get("cache_creation_input_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .and_then(|x| x.as_u64())
        .ok_or_else(|| {
            AppError::runtime(
                "trigger_unproven",
                "claude result event usage has no output_tokens",
            )
        })?;
    let uncached = input_tokens.saturating_add(cache_write);
    let input_total = uncached.saturating_add(cache_read);
    let tokens = TokenCounters {
        input: input_total,
        cached_input: cache_read,
        uncached_input: uncached,
        output,
        total: input_total.saturating_add(output),
    };
    let reply = v.get("result").and_then(|x| x.as_str()).map(truncate_reply);
    Ok(TriggerEvidence {
        reply,
        model: None,
        tokens,
        evidence: "result".into(),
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
                "claude failed ({}): {}",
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

    #[test]
    fn keychain_service_uses_base_for_default_and_hashes_custom_dir() {
        let default = Path::new("/Users/me/.claude");
        assert_eq!(
            keychain_service_name(default, Some(default)),
            "Claude Code-credentials"
        );
        assert_eq!(
            keychain_service_name(Path::new("/Users/me/.claude/"), Some(default)),
            "Claude Code-credentials"
        );
        assert_eq!(
            keychain_service_name(Path::new("/Users/me/.claude-work"), Some(default)),
            "Claude Code-credentials-1e91dd84"
        );
        assert_ne!(
            keychain_service_name(Path::new("/Users/me/.claude-personal"), Some(default)),
            "Claude Code-credentials-1e91dd84"
        );
    }

    #[test]
    fn parses_keychain_account_attribute() {
        let output = "keychain: \"/Users/me/Library/Keychains/login.keychain-db\"\nclass: \"genp\"\nattribute: \"acct\"<blob>=\"user@example.com\"\n";
        assert_eq!(
            parse_keychain_account(output).as_deref(),
            Some("user@example.com")
        );
        assert_eq!(parse_keychain_account("no account here"), None);
    }

    #[test]
    fn normalizes_five_hour_and_weekly() {
        let now = DateTime::parse_from_rfc3339("2026-12-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "five_hour": {"utilization": 18.0, "resets_at": "2026-12-27T16:10:00Z"},
            "seven_day": {"utilization": 60.0, "resets_at": "2026-12-29T18:00:00Z"},
            "seven_day_opus": {"utilization": 5.0, "resets_at": "2026-12-29T18:00:00Z"}
        });
        let snap = normalize_usage(&payload, now).unwrap();
        let s = snap.session.unwrap();
        assert!(s.anchored);
        assert_eq!(s.window_seconds, 18000);
        assert_eq!(s.used_percent, 18.0);
        assert_eq!(snap.weekly.unwrap().window_seconds, 604800);
        assert_eq!(snap.scoped.len(), 1);
        assert_eq!(snap.scoped[0].label, "seven_day_opus");
    }

    #[test]
    fn missing_five_hour_is_no_rolling_window() {
        let now = Utc::now();
        let payload = json!({
            "five_hour": null,
            "seven_day": {"utilization": 40.0, "resets_at": "2026-12-29T18:00:00Z"}
        });
        let snap = normalize_usage(&payload, now).unwrap();
        assert!(snap.session.is_none());
        assert!(snap.weekly.is_some());
    }

    #[test]
    fn idle_five_hour_is_not_anchored() {
        let now = DateTime::parse_from_rfc3339("2026-12-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({"five_hour": {"utilization": 0.0, "resets_at": null}});
        let snap = normalize_usage(&payload, now).unwrap();
        let s = snap.session.unwrap();
        assert!(!s.anchored);
        assert!(s.resets_at.is_none());
    }

    #[test]
    fn parses_result_usage_semantics() {
        let out = r#"{"type":"system","subtype":"init"}
{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{"input_tokens":10,"cache_read_input_tokens":100,"cache_creation_input_tokens":20,"output_tokens":5}}"#;
        let ev = parse_trigger_output(out).unwrap();
        assert_eq!(ev.tokens.cached_input, 100);
        assert_eq!(ev.tokens.uncached_input, 30);
        assert_eq!(ev.tokens.input, 130);
        assert_eq!(ev.tokens.output, 5);
        assert_eq!(ev.tokens.total, 135);
        assert_eq!(ev.reply.as_deref(), Some("ok"));
        assert_eq!(ev.evidence, "result");
    }

    #[test]
    fn error_result_is_failure() {
        let out = r#"{"type":"result","is_error":true,"result":"Invalid API key"}"#;
        let err = parse_trigger_output(out).unwrap_err();
        assert_eq!(err.class, "trigger_failed");
    }
}
