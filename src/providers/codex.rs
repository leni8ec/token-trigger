use crate::config::Profile;
use crate::error::{AppError, AppResult};
use crate::providers::common::{truncate_reply, TempWorkspace, TriggerEvidence, TriggerPlan};
use crate::providers::{resolve_model, ProviderMeta};
use crate::report::TokenCounters;
use crate::runner::{run, RunSpec};
use crate::usage::{UsageSnapshot, UsageWindow};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const CODEX_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const CODEX_TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
const CODEX_USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
const WEEKLY_MIN_SECONDS: u64 = 2 * 24 * 60 * 60;

#[derive(Debug, Clone)]
pub struct CodexAuth {
    pub auth_dir: PathBuf,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub account_id: Option<String>,
    raw: Value,
}

pub fn auth_path(auth_dir: &Path) -> PathBuf {
    auth_dir.join("auth.json")
}

pub fn check_auth(auth_dir: &Path) -> Result<(), String> {
    load_auth(auth_dir).map(|_| ()).map_err(|e| e.message)
}

pub fn load_auth(auth_dir: &Path) -> AppResult<CodexAuth> {
    let path = auth_path(auth_dir);
    if !path.is_file() {
        return Err(AppError::runtime(
            "auth_missing",
            format!(
                "Codex login not found at {}; run `tt auth login <profile>` or `CODEX_HOME={} codex login`",
                path.display(),
                auth_dir.display()
            ),
        ));
    }
    let text = fs::read_to_string(&path).map_err(|e| {
        AppError::runtime(
            "auth_error",
            format!("could not read {}: {e}", path.display()),
        )
    })?;
    let raw: Value = serde_json::from_str(&text).map_err(|e| {
        AppError::runtime(
            "auth_error",
            format!("invalid auth file {}: {e}", path.display()),
        )
    })?;
    let tokens = raw.get("tokens").and_then(|t| t.as_object()).ok_or_else(|| {
        AppError::runtime(
            "auth_unsupported",
            format!(
                "{} has no ChatGPT OAuth tokens (API-key logins have no subscription usage windows)",
                path.display()
            ),
        )
    })?;
    let access = tokens
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if access.is_empty() {
        return Err(AppError::runtime(
            "auth_error",
            format!("{} has no access_token", path.display()),
        ));
    }
    Ok(CodexAuth {
        auth_dir: auth_dir.to_path_buf(),
        access_token: access,
        refresh_token: tokens
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        account_id: tokens
            .get("account_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        raw,
    })
}

fn persist_refreshed(
    auth: &mut CodexAuth,
    access: String,
    refresh: Option<String>,
    id_token: Option<String>,
) -> AppResult<()> {
    auth.access_token = access;
    if let Some(r) = refresh {
        auth.refresh_token = Some(r);
    }
    if let Some(obj) = auth.raw.as_object_mut() {
        let tokens = obj.entry("tokens").or_insert_with(|| json!({}));
        if let Some(tokens) = tokens.as_object_mut() {
            tokens.insert("access_token".into(), json!(auth.access_token));
            if let Some(r) = &auth.refresh_token {
                tokens.insert("refresh_token".into(), json!(r));
            }
            if let Some(id) = id_token {
                tokens.insert("id_token".into(), json!(id));
            }
        }
        obj.insert("last_refresh".into(), json!(Utc::now().to_rfc3339()));
    }
    let path = auth_path(&auth.auth_dir);
    let text = serde_json::to_string_pretty(&auth.raw)?;
    crate::paths::write_atomic_file(&path, text.as_bytes(), true).map_err(|e| {
        AppError::runtime(
            "auth_error",
            format!("could not update {}: {e}", path.display()),
        )
    })?;
    Ok(())
}

fn refresh_auth(auth: &mut CodexAuth) -> AppResult<()> {
    let lock_name = crate::paths::auth_lock_name("codex", &auth.auth_dir);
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
            "access token expired and no refresh_token is available; run `tt auth login <profile>`",
        ));
    };
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let body = json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh,
        "client_id": CODEX_CLIENT_ID,
    });
    let response = agent
        .post(CODEX_TOKEN_URL)
        .set("Content-Type", "application/json")
        .send_json(body);
    let resp = match response {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => {
            return Err(AppError::runtime(
                "auth_expired",
                format!(
                    "Codex token refresh was rejected (HTTP {code}); run `tt auth login <profile>`"
                ),
            ));
        }
        Err(e) => {
            return Err(AppError::runtime(
                "network",
                format!("Codex token refresh failed: {e}"),
            ));
        }
    };
    let value: Value = resp.into_json().map_err(|e| {
        AppError::runtime("auth_error", format!("invalid token refresh response: {e}"))
    })?;
    let access = value
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if access.is_empty() {
        return Err(AppError::runtime(
            "auth_error",
            "token refresh returned no access_token",
        ));
    }
    let refresh = value
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let id_token = value
        .get("id_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    persist_refreshed(&mut working, access, refresh, id_token)?;
    *auth = working;
    Ok(())
}

fn http_get_usage(auth: &mut CodexAuth) -> AppResult<Value> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    for attempt in 0..2 {
        let mut req = agent
            .get(CODEX_USAGE_URL)
            .set("Authorization", &format!("Bearer {}", auth.access_token))
            .set("Accept", "application/json")
            .set("User-Agent", "token-trigger/0.1.0");
        if let Some(account_id) = &auth.account_id {
            if !account_id.is_empty() {
                req = req.set("ChatGPT-Account-Id", account_id);
            }
        }
        match req.call() {
            Ok(resp) => {
                let text = resp.into_string().map_err(|e| {
                    AppError::runtime("network", format!("could not read usage response: {e}"))
                })?;
                return serde_json::from_str(&text).map_err(|e| {
                    AppError::runtime(
                        "schema_changed",
                        format!("unexpected Codex usage response: {e}"),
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
                        "Codex usage endpoint is rate limited".to_string()
                    } else {
                        format!("Codex usage endpoint is rate limited; retry after {retry} seconds")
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
                    format!("Codex usage endpoint returned HTTP {code}"),
                ));
            }
            Err(e) => {
                return Err(AppError::runtime(
                    "network",
                    format!("Codex usage request failed: {e}"),
                ));
            }
        }
    }
    Err(AppError::runtime(
        "auth_expired",
        "Codex authentication failed",
    ))
}

fn parse_unix_or_iso(v: &Value) -> Option<DateTime<Utc>> {
    if let Some(n) = v.as_i64() {
        return DateTime::<Utc>::from_timestamp(n, 0);
    }
    if let Some(s) = v.as_str() {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            return Some(dt.with_timezone(&Utc));
        }
    }
    None
}

fn window_from_parts(
    kind: &str,
    window_seconds: u64,
    used_percent: f64,
    reset_after_seconds: Option<u64>,
    resets_at_raw: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    limit_reached: bool,
) -> UsageWindow {
    let mut anchored = false;
    if window_seconds > 0 {
        if let Some(rem) = reset_after_seconds {
            anchored = rem < window_seconds;
        } else if let Some(reset) = resets_at_raw {
            // Idle windows report a full-length placeholder reset time that slides forward;
            // an anchored window has strictly less than its full length remaining. Allow
            // only a tiny tolerance for clock/request skew so a freshly started window
            // (seconds old) is still recognized as anchored.
            let remaining = (reset - now).num_seconds();
            anchored = remaining <= (window_seconds as i64) - 2;
        }
    }
    UsageWindow {
        kind: kind.to_string(),
        window_seconds,
        used_percent,
        resets_at: if anchored { resets_at_raw } else { None },
        anchored,
        limit_reached: limit_reached || used_percent >= 100.0,
    }
}

fn normalize_codex_window(
    w: &Value,
    now: DateTime<Utc>,
    fallback_limit: bool,
) -> Option<UsageWindow> {
    let obj = w.as_object()?;
    let used = obj
        .get("used_percent")
        .or_else(|| obj.get("usedPercent"))
        .and_then(|v| v.as_f64())?;
    let seconds = obj
        .get("limit_window_seconds")
        .or_else(|| obj.get("windowDurationMins"))
        .and_then(|v| v.as_u64())
        .map(|v| {
            if obj.contains_key("limit_window_seconds") {
                v
            } else {
                v * 60
            }
        })?;
    let reset_after = obj
        .get("reset_after_seconds")
        .or_else(|| obj.get("resetsInSeconds"))
        .and_then(|v| v.as_u64());
    let resets_at_raw = obj
        .get("reset_at")
        .or_else(|| obj.get("resetsAt"))
        .and_then(parse_unix_or_iso);
    let kind = if seconds >= WEEKLY_MIN_SECONDS {
        "weekly"
    } else {
        "session"
    };
    let limit_reached = obj
        .get("limit_reached")
        .or_else(|| obj.get("limitReached"))
        .and_then(|v| v.as_bool())
        .unwrap_or(fallback_limit);
    Some(window_from_parts(
        kind,
        seconds,
        used,
        reset_after,
        resets_at_raw,
        now,
        limit_reached,
    ))
}

fn build_snapshot(
    plan: Option<String>,
    limit_reached: bool,
    mut windows: Vec<UsageWindow>,
    now: DateTime<Utc>,
) -> UsageSnapshot {
    let mut session = None;
    let mut weekly = None;
    for w in windows.drain(..) {
        if w.kind == "weekly" {
            weekly = Some(w);
        } else {
            session = Some(w);
        }
    }
    UsageSnapshot {
        provider: "codex".into(),
        plan,
        fetched_at: now,
        limit_reached,
        session,
        weekly,
        monthly: None,
        scoped: vec![],
    }
}

pub fn normalize_http_usage(value: &Value, now: DateTime<Utc>) -> AppResult<UsageSnapshot> {
    let obj = value.as_object().ok_or_else(|| {
        AppError::runtime("schema_changed", "Codex usage response is not an object")
    })?;
    let plan = obj
        .get("plan_type")
        .or_else(|| obj.get("planType"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let rl = obj
        .get("rate_limit")
        .or_else(|| obj.get("rateLimit"))
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::runtime(
                "schema_changed",
                "Codex usage response has no rate_limit object",
            )
        })?;
    let limit_reached = rl
        .get("limit_reached")
        .or_else(|| rl.get("limitReached"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut windows = Vec::new();
    for key in ["primary_window", "secondary_window", "primary", "secondary"] {
        if let Some(w) = rl.get(key) {
            if !w.is_null() {
                if let Some(win) = normalize_codex_window(w, now, limit_reached) {
                    windows.push(win);
                }
            }
        }
    }
    if windows.is_empty()
        && !rl.contains_key("primary_window")
        && !rl.contains_key("secondary_window")
        && !rl.contains_key("primary")
        && !rl.contains_key("secondary")
    {
        return Err(AppError::runtime(
            "schema_changed",
            "Codex usage response has no windows",
        ));
    }
    Ok(build_snapshot(plan, limit_reached, windows, now))
}

fn find_rate_limit_object(v: &Value) -> Option<&Value> {
    if let Some(obj) = v.as_object() {
        if obj.contains_key("primary")
            || obj.contains_key("secondary")
            || obj.contains_key("primary_window")
        {
            if obj.get("primary").map(|x| x.is_object()).unwrap_or(false)
                || obj.get("secondary").map(|x| x.is_object()).unwrap_or(false)
                || obj
                    .get("primary_window")
                    .map(|x| x.is_object())
                    .unwrap_or(false)
            {
                return Some(v);
            }
        }
        for key in ["rateLimits", "rate_limits", "rateLimit", "rate_limit"] {
            if let Some(found) = obj.get(key).and_then(find_rate_limit_object) {
                return Some(found);
            }
        }
        for val in obj.values() {
            if let Some(found) = find_rate_limit_object(val) {
                return Some(found);
            }
        }
    }
    None
}

pub fn normalize_app_server_usage(result: &Value, now: DateTime<Utc>) -> AppResult<UsageSnapshot> {
    let rl = find_rate_limit_object(result).ok_or_else(|| {
        AppError::runtime(
            "schema_changed",
            "Codex app-server response has no rate limits",
        )
    })?;
    let plan = result
        .get("planType")
        .or_else(|| result.get("plan_type"))
        .or_else(|| rl.get("planType"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let limit_reached = rl
        .get("limitReached")
        .or_else(|| rl.get("limit_reached"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut windows = Vec::new();
    for key in ["primary", "secondary", "primary_window", "secondary_window"] {
        if let Some(w) = rl.get(key) {
            if !w.is_null() {
                if let Some(win) = normalize_codex_window(w, now, limit_reached) {
                    windows.push(win);
                }
            }
        }
    }
    if windows.is_empty() {
        return Err(AppError::runtime(
            "schema_changed",
            "Codex app-server response has no windows",
        ));
    }
    Ok(build_snapshot(plan, limit_reached, windows, now))
}

fn try_app_server_usage(program: &str, auth_dir: &Path) -> AppResult<UsageSnapshot> {
    let (resolved_program, prefix_args) = crate::runner::resolve_invocation(program);
    let mut child = Command::new(&resolved_program)
        .args(&prefix_args)
        .arg("app-server")
        .env("CODEX_HOME", auth_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            AppError::runtime("cli_unavailable", format!("could not start {program}: {e}"))
        })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| AppError::runtime("cli_failed", "no stdin"))?;
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {"clientInfo": {"name": "token-trigger", "version": env!("CARGO_PKG_VERSION")}}
    });
    let initialized = json!({"jsonrpc": "2.0", "method": "initialized"});
    let read =
        json!({"jsonrpc": "2.0", "id": 2, "method": "account/rateLimits/read", "params": {}});
    let _ = writeln!(stdin, "{init}");
    let _ = writeln!(stdin, "{initialized}");
    let _ = writeln!(stdin, "{read}");
    let _ = stdin.flush();

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::runtime("cli_failed", "no stdout"))?;
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut result_value: Option<Value> = None;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match rx.recv_timeout(remaining) {
            Ok(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if v.get("id").and_then(|i| i.as_i64()) == Some(2) {
                    if let Some(err) = v.get("error") {
                        let _ = child.kill();
                        return Err(AppError::runtime(
                            "app_server_error",
                            format!("Codex app-server error: {err}"),
                        ));
                    }
                    result_value = v.get("result").cloned();
                    break;
                }
                if v.get("id").and_then(|i| i.as_i64()) == Some(1) && v.get("error").is_some() {
                    let _ = child.kill();
                    return Err(AppError::runtime(
                        "app_server_error",
                        "Codex app-server initialize failed",
                    ));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let result = result_value
        .ok_or_else(|| AppError::runtime("app_server_unavailable", "no app-server response"))?;
    normalize_app_server_usage(&result, Utc::now())
}

/// Read Codex usage: app-server first, then the HTTP usage endpoint as fallback.
pub fn read_usage(auth_dir: &Path, program: Option<&str>) -> AppResult<UsageSnapshot> {
    let program_name = program.unwrap_or("codex");
    if let Ok(snapshot) = try_app_server_usage(program_name, auth_dir) {
        return Ok(snapshot);
    }
    let mut auth = load_auth(auth_dir)?;
    let value = http_get_usage(&mut auth)?;
    normalize_http_usage(&value, Utc::now())
}

fn help_lists_flag(help: &str, flag: &str) -> bool {
    let prefix = format!("{flag}=");
    help.split(|c: char| c.is_whitespace() || matches!(c, ',' | '[' | ']' | '(' | ')' | ':' | '.'))
        .any(|token| token == flag || token.starts_with(&prefix))
}

pub fn missing_required_flags(help: &str) -> Vec<&'static str> {
    ["--json", "--skip-git-repo-check", "-C", "-m"]
        .into_iter()
        .filter(|flag| !help_lists_flag(help, flag))
        .collect()
}

pub fn prepare_trigger(
    profile_name: &str,
    profile: &Profile,
    config: &crate::config::Config,
    meta: &ProviderMeta,
    help_text: Option<&str>,
) -> AppResult<TriggerPlan> {
    let resolved = resolve_model(profile, config)?;
    let prompt = profile
        .prompt
        .clone()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ".".to_string());
    let workspace = TempWorkspace::create()?;
    let instructions_path = workspace.path.join("instructions.txt");
    // Keep the workspace alive until the plan is dropped; the caller moves the path and cleans up.
    fs::write(&instructions_path, ".")
        .map_err(|e| AppError::runtime("io", format!("could not write instructions file: {e}")))?;
    let cwd = workspace.into_path();

    let program = profile
        .cli_path
        .clone()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "codex".to_string());

    let mut args: Vec<String> = vec!["exec".into()];
    let help = help_text.ok_or_else(|| {
        AppError::runtime(
            "cli_unavailable",
            "could not read `codex exec --help`, so supported flags could not be verified",
        )
    })?;
    let supported = |flag: &str| -> bool { help_lists_flag(help, flag) };
    for flag in [
        "--ephemeral",
        "--json",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "--ignore-rules",
    ] {
        if supported(flag) {
            args.push(flag.into());
        }
    }
    if supported("--sandbox") {
        args.push("--sandbox".into());
        args.push("read-only".into());
    }
    if supported("--disable") {
        args.push("--disable".into());
        args.push("hooks".into());
    }
    if supported("--no-read-memories") {
        args.push("--no-read-memories".into());
    }
    args.push("-C".into());
    args.push(cwd.to_string_lossy().to_string());

    args.push("-m".into());
    args.push(resolved.model.clone());
    if supported("--effort") {
        args.push("--effort".into());
        args.push(resolved.effort.clone());
    } else {
        args.push("-c".into());
        args.push(format!("model_reasoning_effort={}", resolved.effort));
    }
    let instr = instructions_path.to_string_lossy().replace('\\', "/");
    args.push("-c".into());
    args.push(format!("model_instructions_file=\"{instr}\""));

    if let Some(extra) = &profile.extra_args {
        args.extend(extra.iter().cloned());
    }
    args.push(prompt.clone());

    let _ = (profile_name, meta);
    let timeout_secs = config.defaults.trigger_timeout_secs();
    Ok(TriggerPlan {
        program,
        args,
        env: vec![("CODEX_HOME".into(), profile.auth_dir.clone())],
        cwd,
        timeout_secs,
        model: resolved.model,
        effort: resolved.effort,
        prompt,
    })
}

pub fn probe_help(program: &str, auth_dir: &str) -> Option<String> {
    let mut spec = RunSpec::new(program);
    spec.args = vec!["exec".into(), "--help".into()];
    spec.env = vec![("CODEX_HOME".into(), auth_dir.to_string())];
    spec.timeout = Duration::from_secs(5);
    let out = run(&spec).ok()?;
    if out.success {
        Some(out.stdout_lossy())
    } else {
        None
    }
}

pub fn parse_trigger_output(stdout: &str) -> Option<TriggerEvidence> {
    let mut usage: Option<(u64, u64, u64)> = None;
    let mut reply: Option<String> = None;
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ty {
            "turn.completed" => {
                let u = v.get("usage").and_then(|u| u.as_object())?;
                let input = u.get("input_tokens").and_then(|x| x.as_u64())?;
                let cached = u.get("cached_input_tokens").and_then(|x| x.as_u64())?;
                let output = u.get("output_tokens").and_then(|x| x.as_u64())?;
                usage = Some((input, cached, output));
            }
            "item.completed" => {
                if let Some(item) = v.get("item") {
                    let item_type = item.get("type").and_then(|t| t.as_str()).unwrap_or("");
                    if item_type == "agent_message" || item_type == "assistant_message" {
                        if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                            reply = Some(text.to_string());
                        }
                    }
                }
            }
            "agent_message" => {
                if let Some(text) = v.get("text").and_then(|t| t.as_str()) {
                    reply = Some(text.to_string());
                }
            }
            _ => {}
        }
    }
    let (input, cached, output) = usage?;
    let reply = reply.map(|r| truncate_reply(&r));
    Some(TriggerEvidence {
        reply,
        model: None,
        tokens: TokenCounters::new(input, cached, output),
        evidence: "turn.completed".into(),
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
                "codex exec failed ({}): {}",
                out.status_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "terminated".into()),
                crate::runner::truncate_tail(&out.tail(600), 600)
            ),
        ));
    }
    let evidence = parse_trigger_output(&out.stdout_lossy()).ok_or_else(|| {
        AppError::runtime(
            "trigger_unproven",
            format!(
                "codex exec started no completed turn, so no window was started: {}",
                crate::runner::truncate_tail(&out.tail(400), 400)
            ),
        )
    })?;
    let mut ev = evidence;
    ev.model = Some(plan.model.clone());
    Ok((ev, duration_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_idle_http_window() {
        let now = DateTime::parse_from_rfc3339("2026-12-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "plan_type": "plus",
            "rate_limit": {
                "allowed": true,
                "limit_reached": false,
                "primary_window": {
                    "used_percent": 0.0,
                    "limit_window_seconds": 18000,
                    "reset_after_seconds": 18000,
                    "reset_at": now.timestamp() + 18000
                },
                "secondary_window": {
                    "used_percent": 41.0,
                    "limit_window_seconds": 604800,
                    "reset_after_seconds": 100000,
                    "reset_at": now.timestamp() + 100000
                }
            }
        });
        let snap = normalize_http_usage(&payload, now).unwrap();
        let session = snap.session.unwrap();
        assert!(!session.anchored);
        assert!(session.resets_at.is_none());
        let weekly = snap.weekly.unwrap();
        assert!(weekly.anchored);
        assert_eq!(snap.plan.as_deref(), Some("plus"));
    }

    #[test]
    fn parses_active_http_window_and_classifies_by_length() {
        let now = DateTime::parse_from_rfc3339("2026-12-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "plan_type": "pro",
            "rate_limit": {
                "limit_reached": false,
                "primary_window": { "used_percent": 34.0, "limit_window_seconds": 604800, "reset_after_seconds": 50000, "reset_at": now.timestamp() + 50000 },
                "secondary_window": { "used_percent": 12.0, "limit_window_seconds": 18000, "reset_after_seconds": 9000, "reset_at": now.timestamp() + 9000 }
            }
        });
        let snap = normalize_http_usage(&payload, now).unwrap();
        let session = snap.session.unwrap();
        assert_eq!(session.window_seconds, 18000);
        assert!(session.anchored);
        assert_eq!(session.used_percent, 12.0);
        let weekly = snap.weekly.unwrap();
        assert_eq!(weekly.window_seconds, 604800);
    }

    #[test]
    fn freshly_anchored_window_vs_idle_placeholder() {
        let now = DateTime::parse_from_rfc3339("2026-12-28T01:31:11Z")
            .unwrap()
            .with_timezone(&Utc);
        // Window started ~12 seconds ago: resets_at is now + 17988 seconds. Must be anchored.
        let fresh = window_from_parts(
            "session",
            18000,
            0.0,
            None,
            Some(now + chrono::Duration::seconds(17988)),
            now,
            false,
        );
        assert!(fresh.anchored);
        assert!(fresh.resets_at.is_some());
        // Idle placeholder: resets_at is exactly now + 18000 seconds. Must stay idle.
        let idle = window_from_parts(
            "session",
            18000,
            0.0,
            None,
            Some(now + chrono::Duration::seconds(18000)),
            now,
            false,
        );
        assert!(!idle.anchored);
        assert!(idle.resets_at.is_none());
    }

    #[test]
    fn trigger_plan_skips_saved_memories_when_cli_supports_it() {
        let profile = Profile {
            provider: "codex".into(),
            auth_dir: "C:\\Users\\test\\.codex-profile".into(),
            enabled: true,
            experimental: false,
            model: None,
            effort: None,
            prompt: None,
            cli_path: None,
            extra_args: None,
        };
        let config = crate::config::Config::default();
        let help_with_memories = "Usage: codex exec [OPTIONS] [PROMPT]
  --ephemeral
  --json
  --skip-git-repo-check
  --ignore-user-config
  --ignore-rules
  --sandbox <SANDBOX_MODE>
  --disable <FEATURE>
  --effort <LEVEL>
  --no-read-memories
";
        let plan = prepare_trigger(
            "my-profile",
            &profile,
            &config,
            &crate::providers::CODEX_META,
            Some(help_with_memories),
        )
        .unwrap();
        assert!(plan.args.iter().any(|a| a == "--no-read-memories"));
        let cwd = plan.cwd.clone();
        drop(plan);
        crate::providers::common::remove_temp_workspace(&cwd);

        let help_without_memories = "Usage: codex exec [OPTIONS] [PROMPT]
  --ephemeral
  --json
  --skip-git-repo-check
  --ignore-user-config
  --ignore-rules
  --sandbox <SANDBOX_MODE>
  --disable <FEATURE>
  --effort <LEVEL>
";
        let plan = prepare_trigger(
            "my-profile",
            &profile,
            &config,
            &crate::providers::CODEX_META,
            Some(help_without_memories),
        )
        .unwrap();
        assert!(!plan.args.iter().any(|a| a == "--no-read-memories"));
        let cwd = plan.cwd.clone();
        drop(plan);
        crate::providers::common::remove_temp_workspace(&cwd);
    }

    #[test]
    fn parses_turn_completed_and_reply() {
        let out = r#"{"type":"thread.started","thread_id":"t"}
{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}
{"type":"turn.completed","usage":{"input_tokens":11850,"cached_input_tokens":6270,"output_tokens":8}}"#;
        let ev = parse_trigger_output(out).unwrap();
        assert_eq!(ev.tokens.input, 11850);
        assert_eq!(ev.tokens.cached_input, 6270);
        assert_eq!(ev.tokens.uncached_input, 5580);
        assert_eq!(ev.tokens.output, 8);
        assert_eq!(ev.reply.as_deref(), Some("ok"));
        assert_eq!(ev.evidence, "turn.completed");
    }

    #[test]
    fn missing_turn_completed_is_not_success() {
        let out = r#"{"type":"thread.started","thread_id":"t"}"#;
        assert!(parse_trigger_output(out).is_none());
    }

    #[test]
    fn turn_completed_without_usage_counters_is_not_success() {
        let out = r#"{"type":"turn.completed"}
{"type":"turn.completed","usage":{"input_tokens":10}}"#;
        assert!(parse_trigger_output(out).is_none());
    }

    #[test]
    fn normalizes_app_server_camel_case() {
        let now = DateTime::parse_from_rfc3339("2026-12-27T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "rateLimits": {
                "planType": "plus",
                "limitReached": false,
                "primary": {
                    "usedPercent": 10.0,
                    "windowDurationMins": 300,
                    "resetsAt": now.timestamp() + 9000
                },
                "secondary": {
                    "usedPercent": 20.0,
                    "windowDurationMins": 10080,
                    "resetsAt": now.timestamp() + 200000
                }
            }
        });
        let snap = normalize_app_server_usage(&payload, now).unwrap();
        let s = snap.session.unwrap();
        assert_eq!(s.window_seconds, 18000);
        assert!(s.anchored);
        assert_eq!(snap.weekly.unwrap().window_seconds, 604800);
    }
}
