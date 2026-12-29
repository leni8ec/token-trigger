use crate::config::{load_config, Config, Profile, ProviderOverride};
use crate::error::{AppError, AppResult, EXIT_FAILURE, EXIT_OK};
use crate::guard::{evaluate, Eligibility};
use crate::paths::{
    absolute_string, ensure_dir, expand_path, normalize_path, write_atomic_file, Paths,
};
use crate::providers::{all_meta, find_meta, resolve_model, ProviderMeta};
use crate::providers::{antigravity, claude, codex, opencode, zai};
use crate::report::{
    render_summary, render_trigger_human, ReportError, ReportSummary, TriggerReport,
};
use crate::runner::{redact_secrets, run, RunSpec};
use crate::scanner::scan_into;
use crate::schedule::{
    effective_every_period, format_local_hhmm, looks_like_time, next_daily_occurrence,
    parse_absolute, parse_duration, ScheduleStore, Timer, TimerKind,
};
use crate::scheduler::default_backend;
use crate::usage::{UsageSnapshot, UsageWindow};
use chrono::{DateTime, Duration as ChronoDuration, Local, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

pub struct Ctx {
    pub paths: Paths,
    pub json: bool,
    pub verbose: bool,
}

impl Ctx {
    pub fn new(paths: Paths, json: bool, verbose: bool) -> Self {
        Self {
            paths,
            json,
            verbose,
        }
    }

    pub fn print_json(&self, value: &Value) {
        match serde_json::to_string(value) {
            Ok(s) => println!("{s}"),
            Err(_) => println!("{}", value),
        }
    }
}

pub fn titled_screen(description: &str, body: &str) {
    println!("\n🎰 token-trigger\n\n{description}\n\n\n{body}");
}

pub fn human_brand_title() -> &'static str {
    "🎰 token-trigger"
}

fn profile_display_name(name: &str, cfg: &Config) -> String {
    if cfg.default_profile.as_deref() == Some(name) {
        format!("* {name}")
    } else {
        format!("  {name}")
    }
}

fn format_countdown(target: DateTime<Utc>) -> String {
    let secs = (target - Utc::now()).num_seconds().max(0);
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else {
        format!("{mins}m")
    }
}

fn format_window_cell(w: Option<&UsageWindow>) -> String {
    match w {
        None => "none".into(),
        Some(w) => {
            if w.anchored {
                let reset = w
                    .resets_at
                    .map(|r| format!(", resets in {}", format_countdown(r)))
                    .unwrap_or_default();
                format!("active, {:.0}% used{}", w.used_percent, reset)
            } else {
                "idle (not started)".into()
            }
        }
    }
}

fn width_for_width(s: &str) -> usize {
    s.chars().count()
}

fn table_unicode(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| width_for_width(h)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(width_for_width(cell));
            }
        }
    }
    let pad = |cell: &str, w: usize| {
        let cw = width_for_width(cell);
        format!("{}{}", cell, " ".repeat(w.saturating_sub(cw)))
    };
    let mut out = String::new();
    out.push_str(
        &headers
            .iter()
            .enumerate()
            .map(|(i, h)| pad(h, widths[i]))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end(),
    );
    out.push('\n');
    for row in rows {
        out.push_str(
            &row.iter()
                .enumerate()
                .map(|(i, c)| pad(c, widths[i]))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end(),
        );
        out.push('\n');
    }
    out
}

fn load_retry_state(paths: &Paths) -> std::collections::BTreeMap<String, DateTime<Utc>> {
    let path = paths.retry_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_retry_state(
    paths: &Paths,
    state: &std::collections::BTreeMap<String, DateTime<Utc>>,
) -> AppResult<()> {
    let text = serde_json::to_string_pretty(state)?;
    write_atomic_file(&paths.retry_path(), text.as_bytes(), false).map_err(|e| {
        AppError::runtime(
            "state",
            format!(
                "could not save retry state {}: {e}",
                paths.retry_path().display()
            ),
        )
    })
}

fn retry_remaining_seconds(paths: &Paths, name: &str) -> Option<i64> {
    let _lock = crate::paths::acquire_lock("retry-state").ok()?;
    let mut state = load_retry_state(paths);
    let now = Utc::now();
    let Some(until) = state.get(name).copied() else {
        return None;
    };
    if until > now {
        Some((until - now).num_seconds().max(1))
    } else {
        state.remove(name);
        let _ = save_retry_state(paths, &state);
        None
    }
}

fn record_retry_after(paths: &Paths, name: &str, seconds: u64) {
    if let Ok(_lock) = crate::paths::acquire_lock("retry-state") {
        let mut state = load_retry_state(paths);
        state.insert(
            name.to_string(),
            Utc::now() + ChronoDuration::seconds(seconds as i64),
        );
        let _ = save_retry_state(paths, &state);
    }
}

fn clear_retry_after(paths: &Paths, name: &str) {
    if let Ok(_lock) = crate::paths::acquire_lock("retry-state") {
        let mut state = load_retry_state(paths);
        if state.remove(name).is_some() {
            let _ = save_retry_state(paths, &state);
        }
    }
}

fn parse_retry_after_seconds(message: &str) -> u64 {
    let lower = message.to_ascii_lowercase();
    let Some(pos) = lower.find("retry after ") else {
        return 60;
    };
    let digits: String = lower[pos + "retry after ".len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().unwrap_or(60).max(1)
}

pub fn read_profile_usage(
    paths: &Paths,
    name: &str,
    profile: &Profile,
) -> AppResult<UsageSnapshot> {
    let meta = find_meta(&profile.provider).ok_or_else(|| {
        AppError::usage(format!(
            "provider '{}' is not supported by this build",
            profile.provider
        ))
    })?;
    if let Some(remaining) = retry_remaining_seconds(paths, name) {
        return Err(AppError::runtime(
            "rate_limited",
            format!("profile '{name}' is rate limited; retry after {remaining} seconds"),
        ));
    }
    let result = match meta.id {
        "codex" => codex::read_usage(Path::new(&profile.auth_dir), profile.cli_path.as_deref()),
        "claude" => claude::read_usage(Path::new(&profile.auth_dir)),
        "opencode" => opencode::read_usage(Path::new(&profile.auth_dir)),
        "antigravity" => {
            antigravity::read_usage(Path::new(&profile.auth_dir), profile.cli_path.as_deref())
        }
        "zai" => zai::read_usage(Path::new(&profile.auth_dir)),
        _ => Err(AppError::usage(format!(
            "provider '{}' is not supported by this build",
            meta.id
        ))),
    };
    match result {
        Ok(snapshot) => {
            clear_retry_after(paths, name);
            Ok(snapshot)
        }
        Err(e) => {
            if e.class == "rate_limited" {
                record_retry_after(paths, name, parse_retry_after_seconds(&e.message));
            }
            Err(e)
        }
    }
}

const HISTORY_MAX_LINES: usize = 500;
const HISTORY_MAX_BYTES: usize = 512 * 1024;

fn bounded_history(existing: &str, new_line: &str) -> String {
    let mut lines: Vec<&str> = existing.lines().filter(|l| !l.trim().is_empty()).collect();
    lines.push(new_line);
    if lines.len() > HISTORY_MAX_LINES {
        let excess = lines.len() - HISTORY_MAX_LINES;
        lines.drain(0..excess);
    }
    let mut bytes = 0usize;
    let mut start = lines.len();
    for idx in (0..lines.len()).rev() {
        let add = lines[idx].len() + 1;
        if bytes + add > HISTORY_MAX_BYTES && start < lines.len() {
            break;
        }
        bytes += add;
        start = idx;
    }
    let mut out = lines[start..].join("\n");
    out.push('\n');
    out
}

fn append_history(ctx: &Ctx, config: &Config, report: &TriggerReport) {
    if !config.defaults.history_enabled() || report.result == "dry_run" {
        return;
    }
    let Ok(line) = serde_json::to_string(report) else {
        return;
    };
    let path = ctx.paths.history_path();
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let text = bounded_history(&existing, &line);
    if let Err(e) = write_atomic_file(&path, text.as_bytes(), false) {
        if ctx.verbose {
            eprintln!("verbose: could not write history {}: {e}", path.display());
        }
    }
}

fn failed_report(
    name: &str,
    provider: &str,
    class: &str,
    message: &str,
    window_before: Option<UsageWindow>,
) -> TriggerReport {
    let mut r = TriggerReport::base(name, provider);
    r.result = "failed".into();
    r.window_before = window_before;
    r.error = Some(ReportError {
        class: class.into(),
        message: crate::runner::redact_secrets(message),
    });
    r
}

pub fn run_trigger_for_profile(
    ctx: &Ctx,
    config: &Config,
    name: &str,
    dry_run: bool,
    timeout_override: Option<u64>,
    confirm: bool,
) -> TriggerReport {
    let profile = match config.profile(name) {
        Ok(p) => p,
        Err(e) => return failed_report(name, "unknown", &e.class, &e.message, None),
    };
    let provider = profile.provider.clone();
    let _trigger_lock = match crate::paths::acquire_lock(&crate::paths::trigger_lock_name(name)) {
        Ok(f) => f,
        Err(e) => return failed_report(name, &provider, &e.class, &e.message, None),
    };
    if ctx.verbose {
        eprintln!("verbose: trigger lock acquired for {name}");
    }
    let resolved = match resolve_model(profile, config) {
        Ok(r) => r,
        Err(e) => return failed_report(name, &provider, &e.class, &e.message, None),
    };
    let snapshot = match read_profile_usage(&ctx.paths, name, profile) {
        Ok(s) => s,
        Err(e) => return failed_report(name, &provider, &e.class, &e.message, None),
    };
    let window_before = snapshot.session.clone();
    let eligibility = evaluate(&snapshot);
    if let Eligibility::Skipped(reason) = eligibility {
        let mut r = TriggerReport::base(name, &provider);
        r.result = "skipped".into();
        r.model = Some(resolved.model);
        r.skip_reason = Some(reason.as_str().into());
        r.window_before = window_before;
        return r;
    }
    let meta = match find_meta(&provider) {
        Some(m) => m,
        None => {
            return failed_report(
                name,
                &provider,
                "usage",
                &format!("provider '{provider}' is not supported by this build"),
                window_before,
            );
        }
    };
    let prepared = match meta.id {
        "codex" => {
            let help = codex::probe_help(
                profile.cli_path.as_deref().unwrap_or("codex"),
                &profile.auth_dir,
            );
            codex::prepare_trigger(name, profile, config, meta, help.as_deref())
        }
        "claude" => claude::prepare_trigger(profile, config),
        "opencode" => opencode::prepare_trigger(profile, config),
        "antigravity" => antigravity::prepare_trigger(profile, config),
        "zai" => zai::prepare_trigger(profile, config),
        _ => Err(AppError::usage(format!(
            "provider '{}' is not supported by this build",
            meta.id
        ))),
    };
    let mut plan = match prepared {
        Ok(p) => p,
        Err(e) => return failed_report(name, &provider, &e.class, &e.message, window_before),
    };
    if let Some(t) = timeout_override {
        plan.timeout_secs = t;
    }
    let prompt = Some(plan.prompt.clone());
    let model = Some(plan.model.clone());
    let mut command = vec![plan.program.clone()];
    command.extend(plan.args.iter().cloned());

    if dry_run {
        let cleanup = plan.cwd.clone();
        crate::providers::common::remove_temp_workspace(&cleanup);
        let mut r = TriggerReport::base(name, &provider);
        r.result = "dry_run".into();
        r.model = model;
        r.prompt = prompt;
        r.command = Some(command);
        r.window_before = window_before;
        return r;
    }

    let result = match provider.as_str() {
        "claude" => claude::execute_trigger(&plan),
        "opencode" => opencode::execute_trigger(&plan),
        "antigravity" => antigravity::execute_trigger(&plan),
        "zai" => zai::execute_trigger(&plan),
        _ => codex::execute_trigger(&plan),
    };
    crate::providers::common::remove_temp_workspace(&plan.cwd);
    let (evidence, duration_ms) = match result {
        Ok(v) => v,
        Err(e) => {
            let mut r = failed_report(name, &provider, &e.class, &e.message, window_before);
            r.model = model;
            r.prompt = prompt;
            r.command = Some(command);
            return r;
        }
    };

    let mut r = TriggerReport::base(name, &provider);
    r.model = model;
    r.prompt = prompt;
    r.command = Some(command);
    r.reply = evidence.reply.clone();
    r.tokens = Some(evidence.tokens.clone());
    r.evidence = Some(evidence.evidence.clone());
    r.duration_ms = Some(duration_ms);
    r.window_before = window_before;

    if confirm {
        let budget = Duration::from_secs(config.defaults.confirm_timeout_secs().max(1));
        let started = Instant::now();
        let mut last_window: Option<UsageWindow> = None;
        let mut anchored = false;
        loop {
            match read_profile_usage(&ctx.paths, name, profile) {
                Ok(s) => {
                    if let Some(session) = &s.session {
                        last_window = Some(session.clone());
                        if session.anchored {
                            anchored = true;
                            break;
                        }
                    }
                }
                Err(_) => {
                    last_window = None;
                }
            }
            let elapsed = started.elapsed();
            if elapsed >= budget {
                break;
            }
            let sleep_for = Duration::from_millis(1000).min(budget - elapsed);
            thread::sleep(sleep_for);
        }
        r.window_after = last_window;
        if anchored {
            r.result = "triggered".into();
            r.confirmed = Some(true);
        } else {
            r.result = "unconfirmed".into();
            r.confirmed = Some(false);
        }
    } else {
        r.result = "triggered".into();
        r.confirmed = None;
    }
    let _ = ctx;
    r
}

// ---------------- list ----------------

pub fn cmd_list(ctx: &Ctx, names: &[String]) -> AppResult<i32> {
    let config = load_config(&ctx.paths)?;
    let targets: Vec<String> = if names.is_empty() {
        config.profiles.keys().cloned().collect()
    } else {
        let mut out = Vec::new();
        for n in names {
            config.profile(n)?;
            out.push(n.clone());
        }
        out
    };

    struct RowResult {
        name: String,
        profile: Profile,
        result: AppResult<UsageSnapshot>,
    }

    let enabled_targets: Vec<(String, Profile)> = targets
        .iter()
        .filter_map(|n| config.profiles.get(n).map(|p| (n.clone(), p.clone())))
        .filter(|(_, p)| p.enabled)
        .collect();

    if ctx.verbose {
        eprintln!(
            "verbose: reading usage for {} enabled profile(s)",
            enabled_targets.len()
        );
    }

    let results: Vec<AppResult<UsageSnapshot>> = thread::scope(|scope| {
        let handles: Vec<_> = enabled_targets
            .iter()
            .map(|(name, p)| {
                let p = p.clone();
                let name = name.clone();
                let paths = ctx.paths.clone();
                scope.spawn(move || read_profile_usage(&paths, &name, &p))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(AppError::runtime("internal", "usage reader panicked")))
            })
            .collect()
    });

    let mut rows_data: Vec<RowResult> = Vec::new();
    let mut idx = 0;
    for name in &targets {
        let profile = config.profiles.get(name).cloned().unwrap();
        if profile.enabled {
            let result = results
                .get(idx)
                .cloned()
                .unwrap_or_else(|| Err(AppError::runtime("internal", "missing usage result")));
            rows_data.push(RowResult {
                name: name.clone(),
                profile,
                result,
            });
            idx += 1;
        } else {
            rows_data.push(RowResult {
                name: name.clone(),
                profile,
                result: Err(AppError::runtime("disabled", "profile is disabled")),
            });
        }
    }

    let mut any_failed = false;
    let mut json_profiles: Vec<Value> = Vec::new();
    let mut human_rows: Vec<Vec<String>> = Vec::new();
    for row in &rows_data {
        let default = config.default_profile.as_deref() == Some(row.name.as_str());
        let mut obj = json!({
            "profile": row.name,
            "default": default,
            "enabled": row.profile.enabled,
            "provider": row.profile.provider,
            "plan": Value::Null,
            "fetched_at": Value::Null,
            "limit_reached": Value::Null,
            "windows": Value::Null,
        });
        let mut session_cell = "-".to_string();
        let mut weekly_cell = "-".to_string();
        let mut monthly_cell = "-".to_string();
        let mut plan_cell = "-".to_string();
        let mut state_cell = "disabled".to_string();
        if row.profile.enabled {
            state_cell = "enabled".to_string();
            match &row.result {
                Ok(snap) => {
                    plan_cell = snap.plan.clone().unwrap_or_else(|| "-".into());
                    session_cell = format_window_cell(snap.session.as_ref());
                    weekly_cell = format_window_cell(snap.weekly.as_ref());
                    if let Some(m) = &snap.monthly {
                        monthly_cell = format!("{:.0}% used", m.used_percent);
                    }
                    let mut windows = serde_json::Map::new();
                    if let Some(s) = &snap.session {
                        windows.insert("session".into(), serde_json::to_value(s)?);
                    }
                    if let Some(w) = &snap.weekly {
                        windows.insert("weekly".into(), serde_json::to_value(w)?);
                    }
                    if let Some(m) = &snap.monthly {
                        windows.insert("monthly".into(), serde_json::to_value(m)?);
                    }
                    if !snap.scoped.is_empty() {
                        windows.insert("scoped".into(), serde_json::to_value(&snap.scoped)?);
                    }
                    obj["plan"] = json!(snap.plan);
                    obj["fetched_at"] = json!(snap.fetched_at.to_rfc3339());
                    obj["limit_reached"] = json!(snap.limit_reached);
                    obj["windows"] = Value::Object(windows);
                }
                Err(e) => {
                    if e.class == "disabled" {
                        // handled by enabled branch only
                    } else {
                        any_failed = true;
                        obj["error"] =
                            json!({"class": e.class, "message": redact_secrets(&e.message)});
                    }
                    session_cell = "error".into();
                    weekly_cell = "-".into();
                    monthly_cell = "-".into();
                }
            }
        }
        json_profiles.push(obj);
        human_rows.push(vec![
            profile_display_name(&row.name, &config),
            row.profile.provider.clone(),
            state_cell,
            plan_cell,
            session_cell,
            weekly_cell,
            monthly_cell,
        ]);
    }

    if ctx.json {
        ctx.print_json(&json!({
            "default_profile": config.default_profile,
            "profiles": json_profiles,
        }));
    } else {
        let body = table_unicode(
            &[
                "PROFILE", "PROVIDER", "STATE", "PLAN", "SESSION", "WEEKLY", "MONTHLY",
            ],
            &human_rows,
        );
        titled_screen("Profiles and usage windows", body.trim_end());
    }
    Ok(if any_failed { EXIT_FAILURE } else { EXIT_OK })
}

// ---------------- scan ----------------

pub fn cmd_scan(ctx: &Ctx) -> AppResult<i32> {
    let mut config = load_config(&ctx.paths)?;
    if ctx.verbose {
        eprintln!("verbose: scanning known auth locations");
    }
    let outcome = scan_into(&mut config, &ctx.paths)?;
    config.save(&ctx.paths.config_file)?;
    if ctx.json {
        ctx.print_json(&serde_json::to_value(&outcome)?);
    } else {
        let mut lines = String::new();
        lines.push_str(&format!(
            "Added {} profile(s), skipped {}.\n\n",
            outcome.added.len(),
            outcome.skipped.len()
        ));
        for a in &outcome.added {
            lines.push_str(&format!(
                "Added    {}  {}  {}\n",
                a.name, a.provider, a.auth_dir
            ));
        }
        for s in &outcome.skipped {
            lines.push_str(&format!(
                "Skipped  {}  {}  {} ({})\n",
                s.name, s.provider, s.auth_dir, s.reason
            ));
        }
        titled_screen("Auth folder scan", lines.trim_end());
    }
    Ok(EXIT_OK)
}

// ---------------- models ----------------

pub fn cmd_models(
    ctx: &Ctx,
    args: &[String],
    model_flag: Option<&str>,
    effort_flag: Option<&str>,
    all_flag: bool,
) -> AppResult<i32> {
    let mut config = load_config(&ctx.paths)?;
    if args.first().map(|s| s.as_str()) == Some("set") {
        if args.len() != 2 {
            return Err(AppError::usage(
                "tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>",
            ));
        }
        if all_flag {
            return Err(AppError::usage("tt models set does not accept --all"));
        }
        let provider = &args[1];
        let meta = find_meta(provider).ok_or_else(|| {
            AppError::usage(format!(
                "unknown provider '{provider}' (available: {})",
                all_meta()
                    .iter()
                    .map(|m| m.id)
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })?;
        let model = model_flag
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .ok_or_else(|| {
                AppError::usage("tt models set requires both --model <MODEL> and --effort <LEVEL>")
            })?;
        let effort = effort_flag
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .ok_or_else(|| {
                AppError::usage("tt models set requires both --model <MODEL> and --effort <LEVEL>")
            })?;
        config.providers.insert(
            meta.id.to_string(),
            ProviderOverride {
                model: model.to_string(),
                effort: effort.to_string(),
            },
        );
        config.save(&ctx.paths.config_file)?;
        if ctx.json {
            ctx.print_json(&json!({
                "provider": meta.id,
                "model": model,
                "effort": effort,
                "source": "user"
            }));
        } else {
            println!(
                "Model override for {}: {}, effort {}.",
                meta.id, model, effort
            );
        }
        return Ok(EXIT_OK);
    }

    if args.first().map(|s| s.as_str()) == Some("reset") {
        if model_flag.is_some() || effort_flag.is_some() {
            return Err(AppError::usage(
                "tt models reset does not accept --model or --effort",
            ));
        }
        let providers = &args[1..];
        if all_flag {
            if !providers.is_empty() {
                return Err(AppError::usage(
                    "tt models reset: pass provider names or --all, not both",
                ));
            }
            let cleared: Vec<String> = config.providers.keys().cloned().collect();
            config.providers.clear();
            config.save(&ctx.paths.config_file)?;
            if ctx.json {
                ctx.print_json(&json!({"reset": cleared}));
            } else if cleared.is_empty() {
                println!("No provider overrides to reset.");
            } else {
                println!("Reset provider overrides: {}.", cleared.join(", "));
            }
            return Ok(EXIT_OK);
        }
        if providers.is_empty() {
            return Err(AppError::usage(
                "tt models reset requires <PROVIDER>... or --all",
            ));
        }
        for p in providers {
            if find_meta(p).is_none() {
                return Err(AppError::usage(format!("unknown provider '{p}'")));
            }
        }
        let mut cleared = Vec::new();
        for p in providers {
            if config.providers.remove(p).is_some() {
                cleared.push(p.clone());
            }
        }
        config.save(&ctx.paths.config_file)?;
        if ctx.json {
            ctx.print_json(&json!({"reset": cleared}));
        } else if cleared.is_empty() {
            println!("No provider overrides to reset.");
        } else {
            println!("Reset provider overrides: {}.", cleared.join(", "));
        }
        return Ok(EXIT_OK);
    }

    if model_flag.is_some() || effort_flag.is_some() || all_flag {
        return Err(AppError::usage(
            "usage: tt models [PROVIDER...] | tt models set <PROVIDER> --model <MODEL> --effort <LEVEL> | tt models reset <PROVIDER>... | --all",
        ));
    }

    let filter: Vec<&ProviderMeta> = if args.is_empty() {
        all_meta().iter().collect()
    } else {
        let mut list = Vec::new();
        for a in args {
            let meta = find_meta(a).ok_or_else(|| {
                AppError::usage(format!(
                    "unknown provider '{a}' (available: {})",
                    all_meta()
                        .iter()
                        .map(|m| m.id)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?;
            list.push(meta);
        }
        list
    };

    let mut human_rows = Vec::new();
    let mut json_rows = Vec::new();
    for meta in filter {
        let (model, effort, source) = match config.providers.get(meta.id) {
            Some(ov) => (ov.model.clone(), ov.effort.clone(), "user"),
            None => (
                meta.default_model.to_string(),
                meta.default_effort.to_string(),
                "built-in",
            ),
        };
        let fallback = if meta.effort_fallback.is_empty() {
            "-".to_string()
        } else {
            meta.effort_fallback.join(", ")
        };
        human_rows.push(vec![
            meta.id.to_string(),
            model.clone(),
            effort.clone(),
            fallback.clone(),
            source.to_string(),
            "--model, --effort".to_string(),
        ]);
        json_rows.push(json!({
            "provider": meta.id,
            "model": model,
            "effort": effort,
            "effort_fallback": meta.effort_fallback,
            "source": source,
            "experimental": meta.experimental,
        }));
    }
    if ctx.json {
        ctx.print_json(&json!({"providers": json_rows}));
    } else {
        let body = table_unicode(
            &[
                "PROVIDER",
                "MODEL",
                "EFFORT",
                "FALLBACK",
                "SOURCE",
                "PROFILE OVERRIDES",
            ],
            &human_rows,
        );
        titled_screen(
            "Model defaults: lightest model and lowest supported effort per provider.",
            body.trim_end(),
        );
    }
    Ok(EXIT_OK)
}

// ---------------- profile ----------------

pub fn cmd_profile_list(ctx: &Ctx) -> AppResult<i32> {
    let config = load_config(&ctx.paths)?;
    let mut human_rows = Vec::new();
    let mut json_rows = Vec::new();
    for (name, p) in &config.profiles {
        let is_default = config.default_profile.as_deref() == Some(name.as_str());
        human_rows.push(vec![
            profile_display_name(name, &config),
            p.provider.clone(),
            if p.enabled {
                "enabled".into()
            } else {
                "disabled".into()
            },
            p.model.clone().unwrap_or_else(|| "auto".into()),
            p.effort.clone().unwrap_or_else(|| "auto".into()),
            p.auth_dir.clone(),
        ]);
        json_rows.push(json!({
            "name": name,
            "default": is_default,
            "enabled": p.enabled,
            "provider": p.provider,
            "auth_dir": p.auth_dir,
            "model": p.model,
            "effort": p.effort,
            "cli_path": p.cli_path,
            "experimental": p.experimental,
        }));
    }
    if ctx.json {
        ctx.print_json(&json!({
            "default_profile": config.default_profile,
            "profiles": json_rows,
        }));
    } else if config.profiles.is_empty() {
        titled_screen("Profiles", "No profiles configured. Run `tt scan` or `tt profile add <name> --provider <provider>`.");
    } else {
        let body = table_unicode(
            &["NAME", "PROVIDER", "STATE", "MODEL", "EFFORT", "AUTH DIR"],
            &human_rows,
        );
        titled_screen("Profiles", body.trim_end());
    }
    Ok(EXIT_OK)
}

pub struct ProfileAddArgs {
    pub name: String,
    pub provider: Option<String>,
    pub auth_dir: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub prompt: Option<String>,
    pub cli_path: Option<String>,
    pub extra_args: Vec<String>,
    pub experimental: bool,
}

fn ensure_experimental_opt_in(meta: &ProviderMeta, experimental: bool) -> AppResult<()> {
    if meta.experimental && !experimental {
        return Err(AppError::usage(format!(
            "provider '{}' is experimental and relies on undocumented behavior; pass --experimental to opt in",
            meta.id
        )));
    }
    Ok(())
}

fn validate_opencode_data_dir(dir: &Path) -> AppResult<()> {
    if dir.file_name().and_then(|n| n.to_str()) != Some("opencode") {
        return Err(AppError::usage(format!(
            "OpenCode Go data folder must be named 'opencode' (got {}); pass --auth-dir pointing at the OpenCode data directory",
            dir.display()
        )));
    }
    if !opencode::has_store(dir) {
        return Err(AppError::usage(format!(
            "{} is not an OpenCode data folder (no opencode.db or auth.json); run `opencode auth login` or point --auth-dir at the data directory",
            dir.display()
        )));
    }
    Ok(())
}

fn detect_provider_from_dir(dir: &Path) -> Option<&'static str> {
    if dir.join("opencode.db").is_file() {
        return Some("opencode");
    }
    if dir.join("auth.json").is_file() {
        let opencode_auth = std::fs::read_to_string(dir.join("auth.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .map(|v| v.get("opencode-go").is_some() || v.get("opencode").is_some())
            .unwrap_or(false);
        if opencode_auth {
            return Some("opencode");
        }
        // Codex auth.json carries a "tokens" object; anything else here is not Codex.
        let codex_auth = std::fs::read_to_string(dir.join("auth.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .map(|v| v.get("tokens").is_some())
            .unwrap_or(false);
        if codex_auth {
            return Some("codex");
        }
        return None;
    }
    if dir.join(".credentials.json").is_file() || dir.join(".claude.json").is_file() {
        return Some("claude");
    }
    None
}

pub fn cmd_profile_add(ctx: &Ctx, args: ProfileAddArgs) -> AppResult<i32> {
    crate::config::validate_profile_name(&args.name)?;
    let mut config = load_config(&ctx.paths)?;

    let (provider, auth_dir) = match &args.auth_dir {
        None => {
            let provider = args.provider.clone().ok_or_else(|| {
                AppError::usage(
                    "tt profile add <NAME> --provider <PROVIDER> (or pass --auth-dir <PATH>)",
                )
            })?;
            let meta = find_meta(&provider).ok_or_else(|| {
                AppError::usage(format!(
                    "unknown provider '{provider}' (available: {})",
                    all_meta()
                        .iter()
                        .map(|m| m.id)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?;
            if !meta.supports_auth_dir {
                return Err(AppError::usage(format!(
                    "provider '{}' does not support auth directories",
                    meta.id
                )));
            }
            ensure_experimental_opt_in(meta, args.experimental)?;
            if meta.id == "antigravity" {
                let dir = antigravity::default_data_dir().ok_or_else(|| {
                    AppError::usage(
                        "Google Antigravity CLI config folder ~/.gemini/antigravity-cli was not found; run `agy login` first or pass --auth-dir",
                    )
                })?;
                (meta.id.to_string(), absolute_string(&dir))
            } else if meta.id == "opencode" {
                let dir = opencode::default_data_dir().ok_or_else(|| {
                    AppError::usage(
                        "OpenCode Go data folder with opencode.db/auth.json was not found; pass --auth-dir <opencode data dir> or run `opencode auth login` first",
                    )
                })?;
                validate_opencode_data_dir(&dir)?;
                (meta.id.to_string(), absolute_string(&dir))
            } else {
                let dir = ctx.paths.accounts_dir().join(&args.name);
                ensure_dir(&dir)?;
                (meta.id.to_string(), absolute_string(&dir))
            }
        }
        Some(raw) => {
            let dir = expand_path(raw);
            if dir.exists() && !dir.is_dir() {
                return Err(AppError::usage(format!(
                    "auth folder {} is not a directory",
                    dir.display()
                )));
            }
            let detected = if dir.is_dir() {
                detect_provider_from_dir(&dir)
            } else {
                None
            };
            let provider_id = match &args.provider {
                Some(p) => p.clone(),
                None => match detected {
                    Some(p) => p.to_string(),
                    None => {
                        return Err(AppError::usage(format!(
                            "could not detect provider in {}; pass --provider <PROVIDER>",
                            dir.display()
                        )));
                    }
                },
            };
            let meta = find_meta(&provider_id).ok_or_else(|| {
                AppError::usage(format!(
                    "provider '{provider_id}' is not supported by this build (available: {})",
                    all_meta()
                        .iter()
                        .map(|m| m.id)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?;
            if !meta.supports_auth_dir {
                return Err(AppError::usage(format!(
                    "provider '{}' does not support auth directories",
                    meta.id
                )));
            }
            ensure_experimental_opt_in(meta, args.experimental)?;
            if !dir.exists() {
                if meta.id == "opencode" {
                    return Err(AppError::usage(format!(
                        "OpenCode Go data folder {} does not exist; run `opencode auth login` first",
                        dir.display()
                    )));
                }
                if args.provider.is_none() {
                    return Err(AppError::usage(format!(
                        "auth folder {} does not exist; pass --provider to create it for tt auth login",
                        dir.display()
                    )));
                }
                ensure_dir(&dir)?;
            }
            if meta.id == "opencode" {
                validate_opencode_data_dir(&dir)?;
            }
            (meta.id.to_string(), absolute_string(&dir))
        }
    };

    let existed = config.profiles.contains_key(&args.name);
    let profile = Profile {
        provider: provider.clone(),
        auth_dir: auth_dir.clone(),
        enabled: true,
        experimental: args.experimental,
        model: args.model.clone(),
        effort: args.effort.clone(),
        prompt: args.prompt.clone(),
        cli_path: args.cli_path.clone(),
        extra_args: if args.extra_args.is_empty() {
            None
        } else {
            Some(args.extra_args.clone())
        },
    };
    config.profiles.insert(args.name.clone(), profile);
    config.save(&ctx.paths.config_file)?;

    if ctx.json {
        ctx.print_json(&json!({
            "name": args.name,
            "provider": provider,
            "auth_dir": auth_dir,
            "enabled": true,
            "experimental": args.experimental,
            "updated": existed,
            "model": args.model,
            "effort": args.effort,
        }));
    } else {
        if args.auth_dir.is_none() {
            let next_step = if provider == "zai" {
                format!(
                    "create {} with your Z.ai API key",
                    zai::key_path(Path::new(&auth_dir)).display()
                )
            } else {
                format!("tt auth login {}", args.name)
            };
            println!(
                "{} profile {} ({}).\nAuth folder: {}\nNext step: {}",
                if existed { "Updated" } else { "Added" },
                args.name,
                provider,
                auth_dir,
                next_step
            );
        } else {
            println!(
                "{} profile {} ({}).\nAuth folder: {}",
                if existed { "Updated" } else { "Added" },
                args.name,
                provider,
                auth_dir
            );
        }
    }
    Ok(EXIT_OK)
}

pub fn cmd_profile_use(ctx: &Ctx, name: &str) -> AppResult<i32> {
    let mut config = load_config(&ctx.paths)?;
    let p = config.profile_mut(name)?;
    p.enabled = true;
    config.save(&ctx.paths.config_file)?;
    if ctx.json {
        ctx.print_json(&json!({"name": name, "enabled": true}));
    } else {
        println!("Enabled profile {name}.");
    }
    Ok(EXIT_OK)
}

pub fn cmd_profile_unuse(ctx: &Ctx, name: &str) -> AppResult<i32> {
    let mut config = load_config(&ctx.paths)?;
    {
        let p = config.profile_mut(name)?;
        p.enabled = false;
    }
    let mut note = None;
    if config.default_profile.as_deref() == Some(name) {
        config.default_profile = None;
        note = Some("default profile cleared");
    }
    config.save(&ctx.paths.config_file)?;
    if ctx.json {
        ctx.print_json(&json!({"name": name, "enabled": false, "default_cleared": note.is_some()}));
    } else if let Some(n) = note {
        println!("Disabled profile {name} ({n}).");
    } else {
        println!("Disabled profile {name}.");
    }
    Ok(EXIT_OK)
}

pub fn cmd_profile_default(ctx: &Ctx, name: Option<&str>) -> AppResult<i32> {
    let mut config = load_config(&ctx.paths)?;
    match name {
        None => {
            if ctx.json {
                ctx.print_json(&json!({"default_profile": config.default_profile}));
            } else if let Some(d) = &config.default_profile {
                println!("Default profile: {d}");
            } else {
                println!("No default profile is set.");
            }
        }
        Some(n) => {
            let p = config.profile(n)?;
            if !p.enabled {
                return Err(AppError::usage(format!(
                    "profile '{n}' is disabled; run `tt profile use {n}` first"
                )));
            }
            config.default_profile = Some(n.to_string());
            config.save(&ctx.paths.config_file)?;
            if ctx.json {
                ctx.print_json(&json!({"default_profile": n}));
            } else {
                println!("Default profile: {n}");
            }
        }
    }
    Ok(EXIT_OK)
}

pub fn cmd_profile_remove(ctx: &Ctx, name: &str) -> AppResult<i32> {
    let mut config = load_config(&ctx.paths)?;
    if !config.profiles.contains_key(name) {
        return Err(AppError::usage(format!("unknown profile '{name}'")));
    }
    config.profiles.remove(name);
    if config.default_profile.as_deref() == Some(name) {
        config.default_profile = None;
    }
    let backend = default_backend();
    let mut store = ScheduleStore::load(&ctx.paths.schedules_path())?;
    let ids: Vec<u64> = store
        .timers
        .iter()
        .filter(|t| t.profile == name)
        .map(|t| t.id)
        .collect();
    let mut errors = Vec::new();
    for id in &ids {
        if let Err(e) = backend.unregister(*id) {
            errors.push(format!("{id}: {}", e.message));
        }
    }
    if !errors.is_empty() {
        return Err(AppError::runtime(
            "scheduler_error",
            format!("could not unregister timer(s): {}", errors.join("; ")),
        ));
    }
    for id in &ids {
        store.remove_id(*id);
    }
    if !ids.is_empty() {
        store.save(&ctx.paths.schedules_path())?;
    }
    config.save(&ctx.paths.config_file)?;
    if ctx.json {
        ctx.print_json(&json!({"removed": name, "timers_removed": ids}));
    } else {
        println!("Removed profile {name}.");
    }
    Ok(EXIT_OK)
}

// ---------------- auth ----------------

pub fn cmd_auth_login(ctx: &Ctx, profile_name: &str) -> AppResult<i32> {
    if ctx.json {
        return Err(AppError::usage(
            "tt auth login is interactive and does not support --json; run it without --json",
        ));
    }
    let config = load_config(&ctx.paths)?;
    let profile = config.profile(profile_name)?;
    let meta = find_meta(&profile.provider).ok_or_else(|| {
        AppError::usage(format!(
            "provider '{}' is not supported by this build",
            profile.provider
        ))
    })?;
    if meta.id == "zai" {
        return Err(AppError::usage(format!(
            "provider 'zai' has no native login wrapper; create {} containing your Z.ai API key (experimental provider)",
            zai::key_path(Path::new(&profile.auth_dir)).display()
        )));
    }
    if !meta.native_login {
        return Err(AppError::usage(format!(
            "provider '{}' has no native login wrapper",
            meta.id
        )));
    }
    if meta.id == "antigravity" {
        let program = profile
            .cli_path
            .clone()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "agy".to_string());
        if !ctx.json {
            println!("Running: {program} login");
        }
        let mut spec = RunSpec::new(program.clone());
        spec.args = vec!["login".into()];
        spec.timeout = Duration::from_secs(3600);
        spec.inherit_stdio = true;
        let out = run(&spec)?;
        if !out.success {
            return Err(AppError::runtime(
                "auth_login_failed",
                format!("{program} login exited with a non-zero status"),
            ));
        }
        if ctx.json {
            ctx.print_json(
                &json!({"profile": profile_name, "provider": "antigravity", "logged_in": true}),
            );
        }
        return Ok(EXIT_OK);
    }
    if meta.id == "opencode" {
        let program = profile
            .cli_path
            .clone()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "opencode".to_string());
        if !ctx.json {
            println!("Running: {program} auth login");
        }
        let mut spec = RunSpec::new(program.clone());
        spec.args = vec!["auth".into(), "login".into()];
        let auth_path = PathBuf::from(&profile.auth_dir);
        if auth_path.file_name().and_then(|n| n.to_str()) == Some("opencode") {
            if let Some(parent) = auth_path.parent() {
                spec.env
                    .push(("XDG_DATA_HOME".into(), parent.to_string_lossy().to_string()));
            }
        }
        spec.timeout = Duration::from_secs(3600);
        spec.inherit_stdio = true;
        let out = run(&spec)?;
        if !out.success {
            return Err(AppError::runtime(
                "auth_login_failed",
                format!("{program} auth login exited with a non-zero status"),
            ));
        }
        if ctx.json {
            ctx.print_json(
                &json!({"profile": profile_name, "provider": "opencode", "logged_in": true}),
            );
        }
        return Ok(EXIT_OK);
    }
    let (env_name, env_value, default_program, login_args): (&str, String, &str, Vec<&str>) =
        match meta.id {
            "codex" => (
                "CODEX_HOME",
                profile.auth_dir.clone(),
                "codex",
                vec!["login"],
            ),
            "claude" => (
                "CLAUDE_CONFIG_DIR",
                profile.auth_dir.clone(),
                "claude",
                vec!["auth", "login"],
            ),
            other => {
                return Err(AppError::usage(format!(
                    "native login for provider '{other}' is not implemented in this build"
                )));
            }
        };
    let program = profile
        .cli_path
        .clone()
        .unwrap_or_else(|| default_program.to_string());
    if !ctx.json {
        println!(
            "Running: {}={} {} {}",
            env_name,
            env_value,
            program,
            login_args.join(" ")
        );
    }
    let mut spec = RunSpec::new(program.clone());
    spec.args = login_args.into_iter().map(|s| s.to_string()).collect();
    spec.env = vec![(env_name.to_string(), env_value)];
    spec.timeout = Duration::from_secs(3600);
    spec.inherit_stdio = true;
    let out = run(&spec)?;
    if !out.success {
        return Err(AppError::runtime(
            "auth_login_failed",
            format!("{program} login exited with a non-zero status"),
        ));
    }
    if ctx.json {
        ctx.print_json(&json!({"profile": profile_name, "provider": meta.id, "logged_in": true}));
    }
    Ok(EXIT_OK)
}

// ---------------- doctor ----------------

pub fn cmd_doctor(ctx: &Ctx, names: &[String]) -> AppResult<i32> {
    let config = load_config(&ctx.paths)?;
    let explicit = !names.is_empty();
    let targets: Vec<String> = if explicit {
        let mut out = Vec::new();
        for n in names {
            config.profile(n)?;
            out.push(n.clone());
        }
        out
    } else {
        config.profiles.keys().cloned().collect()
    };

    let backend = default_backend();
    let mut any_fail = false;
    let mut json_profiles = Vec::new();
    let mut human = String::new();

    if targets.is_empty() {
        human.push_str("No profiles configured. Run `tt scan` or `tt profile add <name> --provider <provider>`.\n");
    }

    for name in &targets {
        let profile = config.profiles.get(name).unwrap();
        let mut checks: Vec<Value> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut push = |name: &str,
                        status: &str,
                        detail: &str,
                        checks: &mut Vec<Value>,
                        lines: &mut Vec<String>| {
            if status == "fail" {
                any_fail = true;
            }
            let detail = redact_secrets(detail);
            checks.push(json!({"name": name, "status": status, "detail": detail}));
            lines.push(format!(
                "  {:<11} {:<5} {}",
                name,
                status.to_uppercase(),
                detail
            ));
        };

        if !profile.enabled && !explicit {
            push(
                "profile",
                "skip",
                "profile is disabled",
                &mut checks,
                &mut lines,
            );
        } else {
            let program = profile.cli_path.clone().unwrap_or_else(|| {
                match profile.provider.as_str() {
                    "claude" | "zai" => "claude",
                    "opencode" => "opencode",
                    "antigravity" => "agy",
                    _ => "codex",
                }
                .to_string()
            });
            let mut spec = RunSpec::new(program.clone());
            spec.args = vec!["--version".into()];
            if profile.provider == "codex" {
                spec.env = vec![("CODEX_HOME".into(), profile.auth_dir.clone())];
            }
            spec.timeout = Duration::from_secs(5);
            match run(&spec) {
                Ok(out) if out.success => {
                    let detail = out.stdout_lossy().trim().to_string();
                    push(
                        "cli",
                        "ok",
                        if detail.is_empty() {
                            "found"
                        } else {
                            detail.as_str()
                        },
                        &mut checks,
                        &mut lines,
                    );
                }
                Ok(out) => push(
                    "cli",
                    "fail",
                    &format!("`{program} --version` exited with {:?}", out.status_code),
                    &mut checks,
                    &mut lines,
                ),
                Err(e) => push("cli", "fail", &e.message, &mut checks, &mut lines),
            }

            if profile.provider == "codex" {
                match codex::probe_help(&program, &profile.auth_dir) {
                    Some(help) => {
                        let missing = codex::missing_required_flags(&help);
                        if missing.is_empty() {
                            push(
                                "flags",
                                "ok",
                                "required codex exec flags supported",
                                &mut checks,
                                &mut lines,
                            );
                        } else {
                            push(
                                "flags",
                                "fail",
                                &format!(
                                    "codex exec is missing required flags: {}",
                                    missing.join(", ")
                                ),
                                &mut checks,
                                &mut lines,
                            );
                        }
                    }
                    None => push(
                        "flags",
                        "fail",
                        "could not read `codex exec --help` to verify flags",
                        &mut checks,
                        &mut lines,
                    ),
                }
            }

            let auth_check = match profile.provider.as_str() {
                "claude" => claude::check_auth(Path::new(&profile.auth_dir)),
                "opencode" => opencode::check_auth(Path::new(&profile.auth_dir)),
                "antigravity" => antigravity::check_auth(
                    Path::new(&profile.auth_dir),
                    profile.cli_path.as_deref(),
                ),
                "zai" => zai::check_auth(Path::new(&profile.auth_dir)),
                _ => codex::check_auth(Path::new(&profile.auth_dir)),
            };
            match auth_check {
                Ok(()) => push(
                    "auth",
                    "ok",
                    &format!("credentials readable in {}", profile.auth_dir),
                    &mut checks,
                    &mut lines,
                ),
                Err(msg) => push("auth", "fail", &msg, &mut checks, &mut lines),
            }

            match read_profile_usage(&ctx.paths, name, profile) {
                Ok(snap) => {
                    let detail = if snap.session.is_some() {
                        "usage source reachable; rolling session window present"
                    } else {
                        "usage source reachable; no rolling session window (weekly-only plan)"
                    };
                    push("usage", "ok", detail, &mut checks, &mut lines);
                }
                Err(e) => push("usage", "fail", &e.message, &mut checks, &mut lines),
            }

            match backend.available() {
                Ok(()) => push("scheduler", "ok", backend.name(), &mut checks, &mut lines),
                Err(msg) => push("scheduler", "warn", &msg, &mut checks, &mut lines),
            }
        }

        human.push_str(&format!(
            "{name} ({})\n{}\n\n",
            profile.provider,
            lines.join("\n")
        ));
        json_profiles.push(json!({"profile": name, "checks": checks}));
    }

    if ctx.json {
        ctx.print_json(&json!({"profiles": json_profiles}));
    } else {
        titled_screen("Doctor", human.trim_end());
    }
    Ok(if any_fail { EXIT_FAILURE } else { EXIT_OK })
}

// ---------------- trigger ----------------

pub fn cmd_trigger(
    ctx: &Ctx,
    profiles: &[String],
    all: bool,
    dry_run: bool,
    timeout: Option<u64>,
) -> AppResult<i32> {
    let config = load_config(&ctx.paths)?;
    let targets = config.resolve_targets(profiles, all, "tt t")?;
    if ctx.verbose {
        eprintln!("verbose: triggering {} profile(s)", targets.len());
    }
    let mut reports = Vec::new();
    for name in &targets {
        let report = run_trigger_for_profile(ctx, &config, name, dry_run, timeout, true);
        append_history(ctx, &config, &report);
        reports.push(report);
    }
    let summary = ReportSummary::from_reports(&reports);
    if ctx.json {
        ctx.print_json(&json!({"reports": reports, "summary": summary}));
    } else {
        if reports.len() == 1 {
            println!();
            print!("{}", render_trigger_human(&reports[0]));
        } else {
            for r in &reports {
                println!();
                print!("{}", render_trigger_human(r));
            }
            println!();
            println!("{}", render_summary(&summary));
        }
    }
    Ok(summary.exit_code(&reports))
}

// ---------------- purge ----------------

pub fn cmd_purge(ctx: &Ctx, yes: bool) -> AppResult<i32> {
    let config_path = ctx.paths.config_file.clone();
    let state_dir = ctx.paths.state_dir.clone();
    let accounts_dir = ctx.paths.accounts_dir();
    let data_dir = ctx.paths.data_dir.clone();
    let backend = default_backend();
    let store = ScheduleStore::load(&ctx.paths.schedules_path()).unwrap_or_default();
    let task_ids: Vec<u64> = store.timers.iter().map(|t| t.id).collect();
    let config_exists = config_path.exists();
    let config_before = if config_exists {
        crate::config::Config::load(&config_path).ok()
    } else {
        None
    };

    let has_any =
        config_path.exists() || state_dir.exists() || accounts_dir.exists() || !task_ids.is_empty();
    if !has_any {
        if ctx.json {
            ctx.print_json(&json!({
                "config": false,
                "state_dir": false,
                "accounts_dir": false,
                "tasks": []
            }));
        } else {
            println!("Nothing to remove.");
        }
        return Ok(EXIT_OK);
    }

    if ctx.json && !yes {
        return Err(AppError::usage(
            "tt purge --json requires --yes (no interactive prompt in JSON mode)",
        ));
    }
    if !yes {
        println!("\nThis will remove token-trigger program data:");
        println!("  config:            {}", config_path.display());
        println!("  state:             {}", state_dir.display());
        println!("  managed accounts:  {}", accounts_dir.display());
        if !task_ids.is_empty() {
            println!("  scheduled tasks:   {}", task_ids.len());
        }
        println!("Custom auth folders (--auth-dir or ~/.codex, ~/.claude) are not touched.");
        print!("\nContinue? [y/N] ");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut answer = String::new();
        std::io::stdin()
            .read_line(&mut answer)
            .map_err(|e| AppError::runtime("io", format!("could not read confirmation: {e}")))?;
        let answer = answer.trim().to_lowercase();
        if answer != "y" && answer != "yes" {
            return Err(AppError::usage("purge cancelled"));
        }
    }

    for id in &task_ids {
        let _ = backend.unregister(*id);
    }

    let config_removed = if config_path.exists() {
        fs::remove_file(&config_path).is_ok()
    } else {
        false
    };
    let state_removed = if state_dir.exists() {
        fs::remove_dir_all(&state_dir).is_ok()
    } else {
        false
    };
    let accounts_removed = if accounts_dir.exists() {
        if !config_exists {
            fs::remove_dir_all(&accounts_dir).is_ok()
        } else if let Some(cfg) = &config_before {
            // Only delete the managed `accounts/<profile>` folders; custom auth dirs are kept.
            for (name, profile) in &cfg.profiles {
                let expected = normalize_path(&accounts_dir.join(name));
                let actual = normalize_path(Path::new(&profile.auth_dir));
                if expected == actual && expected.is_dir() {
                    let _ = fs::remove_dir_all(&expected);
                }
            }
            let _ = fs::remove_dir(&accounts_dir); // succeeds only when empty
            !accounts_dir.exists()
        } else {
            false
        }
    } else {
        false
    };
    if accounts_removed {
        let _ = fs::remove_dir(&data_dir);
    }

    if ctx.json {
        ctx.print_json(&json!({
            "config": config_removed,
            "state_dir": state_removed,
            "accounts_dir": accounts_removed,
            "tasks": task_ids
        }));
    } else {
        println!("Purged token-trigger data.");
    }
    Ok(EXIT_OK)
}

// ---------------- schedule ----------------

fn timer_to_json(store_timer: &Timer, config: &Config) -> Value {
    let disabled = config
        .profiles
        .get(&store_timer.profile)
        .map(|p| !p.enabled)
        .unwrap_or(true);
    json!({
        "id": store_timer.id,
        "profile": store_timer.profile,
        "kind": store_timer.kind.as_str(),
        "spec": store_timer.spec,
        "next_at": store_timer.next_at.with_timezone(&Local).to_rfc3339(),
        "disabled": disabled,
    })
}

fn schedule_list(ctx: &Ctx, config: &Config) -> AppResult<i32> {
    let store = ScheduleStore::load(&ctx.paths.schedules_path())?;
    if ctx.json {
        let timers: Vec<Value> = store
            .timers
            .iter()
            .map(|t| timer_to_json(t, config))
            .collect();
        ctx.print_json(&json!({"timers": timers}));
    } else {
        let description = "Timers";
        if store.timers.is_empty() {
            titled_screen(description, "No timers scheduled.");
        } else {
            let rows: Vec<Vec<String>> = store
                .timers
                .iter()
                .map(|t| {
                    vec![
                        t.id.to_string(),
                        t.profile.clone(),
                        t.kind.as_str().to_string(),
                        t.spec.clone(),
                        format_local_hhmm(t.next_at),
                    ]
                })
                .collect();
            let body = table_unicode(&["ID", "PROFILE", "KIND", "SPEC", "NEXT"], &rows);
            titled_screen(description, body.trim_end());
        }
    }
    Ok(EXIT_OK)
}

fn schedule_remove(ctx: &Ctx, ids: &[String]) -> AppResult<i32> {
    if ids.is_empty() {
        return Err(AppError::usage("tt s remove requires at least one <ID>"));
    }
    let mut parsed = Vec::new();
    for id in ids {
        let n: u64 = id
            .parse()
            .map_err(|_| AppError::usage(format!("invalid timer id '{id}'")))?;
        parsed.push(n);
    }
    let mut store = ScheduleStore::load(&ctx.paths.schedules_path())?;
    for id in &parsed {
        if store.timer(*id).is_none() {
            return Err(AppError::usage(format!("unknown timer id {id}")));
        }
    }
    let backend = default_backend();
    let mut errors = Vec::new();
    let mut removed = Vec::new();
    for id in &parsed {
        match backend.unregister(*id) {
            Ok(()) => {
                store.remove_id(*id);
                removed.push(*id);
            }
            Err(e) => errors.push(format!("{id}: {}", e.message)),
        }
    }
    if !removed.is_empty() {
        store.save(&ctx.paths.schedules_path())?;
    }
    if !errors.is_empty() {
        return Err(AppError::runtime(
            "scheduler_error",
            format!("could not unregister timer(s): {}", errors.join("; ")),
        ));
    }
    if ctx.json {
        ctx.print_json(&json!({"removed": removed}));
    } else {
        println!(
            "Removed timer{} {}.",
            if removed.len() == 1 { "" } else { "s" },
            removed
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(EXIT_OK)
}

fn schedule_clear(ctx: &Ctx, config: &Config, profiles: &[String], all: bool) -> AppResult<i32> {
    let targets: Vec<String> = if all {
        if !profiles.is_empty() {
            return Err(AppError::usage(
                "tt s clear: pass profile names or --all, not both",
            ));
        }
        config.profiles.keys().cloned().collect()
    } else if profiles.is_empty() {
        config.resolve_targets(&[], false, "tt s clear")?
    } else {
        for p in profiles {
            config.profile(p)?;
        }
        profiles.to_vec()
    };
    let mut store = ScheduleStore::load(&ctx.paths.schedules_path())?;
    let ids: Vec<u64> = store
        .timers
        .iter()
        .filter(|t| targets.contains(&t.profile))
        .map(|t| t.id)
        .collect();
    let backend = default_backend();
    let mut errors = Vec::new();
    let mut cleared = Vec::new();
    for id in &ids {
        match backend.unregister(*id) {
            Ok(()) => {
                store.remove_id(*id);
                cleared.push(*id);
            }
            Err(e) => errors.push(format!("{id}: {}", e.message)),
        }
    }
    if !cleared.is_empty() {
        store.save(&ctx.paths.schedules_path())?;
    }
    if !errors.is_empty() {
        return Err(AppError::runtime(
            "scheduler_error",
            format!("could not unregister timer(s): {}", errors.join("; ")),
        ));
    }
    if ctx.json {
        ctx.print_json(&json!({"cleared": cleared, "profiles": targets}));
    } else {
        println!("Cleared {} timer(s).", cleared.len());
    }
    Ok(EXIT_OK)
}

fn advance_repeating(timer: &mut Timer, now: DateTime<Utc>) {
    match timer.kind {
        TimerKind::Daily => {
            if let Some(minute) = timer.at_minute {
                timer.next_at = next_daily_occurrence(minute, now.with_timezone(&Local));
            }
        }
        TimerKind::Every => {
            let period = timer.period_seconds.unwrap_or(60).max(1) as i64;
            let mut next = timer.next_at + ChronoDuration::seconds(period);
            while next <= now {
                next += ChronoDuration::seconds(period);
            }
            timer.next_at = next;
        }
        TimerKind::Once => {}
    }
}

fn schedule_fire(ctx: &Ctx, config: &Config, id_str: &str) -> AppResult<i32> {
    let id: u64 = id_str
        .parse()
        .map_err(|_| AppError::usage(format!("invalid timer id '{id_str}'")))?;
    let mut store = ScheduleStore::load(&ctx.paths.schedules_path())?;
    let timer = store
        .timer(id)
        .cloned()
        .ok_or_else(|| AppError::usage(format!("unknown timer id {id}")))?;
    let now = Utc::now();
    // OS schedulers have minute precision and may start up to 59 seconds early.
    if now + ChronoDuration::seconds(60) < timer.next_at {
        return Err(AppError::usage(format!(
            "timer {id} is not due until {}",
            format_local_hhmm(timer.next_at)
        )));
    }
    let at_label = format_local_hhmm(timer.next_at);
    let profile_opt = config.profiles.get(&timer.profile);
    let backend = default_backend();
    let mut report: TriggerReport;

    let profile_disabled = profile_opt.map(|p| !p.enabled).unwrap_or(true);
    if profile_disabled {
        let provider = profile_opt
            .map(|p| p.provider.clone())
            .unwrap_or_else(|| "unknown".into());
        report = TriggerReport::base(&timer.profile, &provider);
        report.result = "skipped".into();
        report.skip_reason = Some(
            if profile_opt.is_none() {
                "profile_missing"
            } else {
                "profile_disabled"
            }
            .into(),
        );
        report.confirmed = None;
    } else {
        report = run_trigger_for_profile(ctx, config, &timer.profile, false, None, true);
    }
    append_history(ctx, config, &report);

    let mut scheduler_error: Option<AppError> = None;
    match timer.kind {
        TimerKind::Once => {
            if let Err(e) = backend.unregister(id) {
                scheduler_error = Some(e);
            }
            store.remove_id(id);
        }
        TimerKind::Daily | TimerKind::Every => {
            let exe = std::env::current_exe().map_err(|e| {
                AppError::runtime(
                    "scheduler_error",
                    format!("could not locate tt executable: {e}"),
                )
            })?;
            let register_result = if let Some(t) = store.timers.iter_mut().find(|t| t.id == id) {
                advance_repeating(t, now);
                backend.register(t, &exe)
            } else {
                Ok(())
            };
            if let Err(e) = register_result {
                // The fired task is gone; do not leave a stale timer with no OS task.
                store.remove_id(id);
                scheduler_error = Some(e);
            }
        }
    }
    store.save(&ctx.paths.schedules_path())?;
    if let Some(e) = scheduler_error {
        return Err(e);
    }

    let summary = ReportSummary::from_reports(std::slice::from_ref(&report));
    if ctx.json {
        ctx.print_json(&json!({
            "at": at_label,
            "timer": timer_to_json(&timer, config),
            "reports": [&report],
            "summary": summary,
        }));
    } else {
        println!();
        print!("{}", render_trigger_human(&report));
    }
    Ok(summary.exit_code(std::slice::from_ref(&report)))
}

fn resolve_schedule_targets(
    config: &Config,
    profiles: &[String],
    all: bool,
) -> AppResult<Vec<String>> {
    if all {
        if !profiles.is_empty() {
            return Err(AppError::usage(
                "tt s: pass profile names or --all, not both",
            ));
        }
        let enabled: Vec<String> = config
            .profiles
            .iter()
            .filter(|(_, p)| p.enabled)
            .map(|(n, _)| n.clone())
            .collect();
        if enabled.is_empty() {
            return Err(AppError::usage(
                "tt s: no enabled profiles; add or enable a profile first",
            ));
        }
        return Ok(enabled);
    }
    config.resolve_targets(profiles, false, "tt s")
}

pub fn cmd_schedule(ctx: &Ctx, args: &[String], every: Option<&str>, all: bool) -> AppResult<i32> {
    let config = load_config(&ctx.paths)?;
    if args.is_empty() && every.is_none() && !all {
        return schedule_list(ctx, &config);
    }
    match args[0].as_str() {
        "remove" => {
            if every.is_some() || all {
                return Err(AppError::usage(
                    "tt s remove <ID>... does not accept --every or --all",
                ));
            }
            return schedule_remove(ctx, &args[1..]);
        }
        "clear" => {
            if every.is_some() {
                return Err(AppError::usage("tt s clear does not accept --every"));
            }
            return schedule_clear(ctx, &config, &args[1..], all);
        }
        "fire" => {
            if every.is_some() || all || args.len() != 2 {
                return Err(AppError::usage("internal: tt s fire <ID>"));
            }
            return schedule_fire(ctx, &config, &args[1]);
        }
        _ => {}
    }

    let now = Local::now();
    let now_utc = now.with_timezone(&Utc);
    let mut new_timers: Vec<Timer> = Vec::new();

    if let Some(every_token) = every {
        if args.iter().any(|a| looks_like_time(a)) {
            return Err(AppError::usage(
                "tt s --every: profiles come first, --every takes the duration only",
            ));
        }
        let profiles = args.to_vec();
        let targets = resolve_schedule_targets(&config, &profiles, all)?;
        let secs = parse_duration(every_token).map_err(AppError::usage)?;
        let period = effective_every_period(secs);
        for profile in &targets {
            new_timers.push(Timer {
                id: 0,
                profile: profile.clone(),
                kind: TimerKind::Every,
                spec: every_token.to_string(),
                next_at: now_utc + ChronoDuration::seconds(period as i64),
                at_minute: None,
                period_seconds: Some(period),
            });
        }
    } else {
        let mut profiles: Vec<String> = Vec::new();
        let mut times: Vec<String> = Vec::new();
        let mut reached_times = false;
        for token in args {
            if !reached_times {
                if looks_like_time(token) {
                    reached_times = true;
                    times.push(token.clone());
                } else {
                    profiles.push(token.clone());
                }
            } else {
                if !looks_like_time(token) {
                    return Err(AppError::usage(format!(
                        "unexpected argument '{token}' after time values; profiles come first"
                    )));
                }
                times.push(token.clone());
            }
        }
        if times.is_empty() {
            return Err(AppError::usage(
                "tt s: no time specified; usage: tt s [PROFILE...] <TIME>... or tt s [PROFILE...] --every <DURATION>",
            ));
        }
        let targets = resolve_schedule_targets(&config, &profiles, all)?;
        for profile in &targets {
            for token in &times {
                if let Some(minute) = parse_absolute(token) {
                    new_timers.push(Timer {
                        id: 0,
                        profile: profile.clone(),
                        kind: TimerKind::Daily,
                        spec: token.clone(),
                        next_at: next_daily_occurrence(minute, now),
                        at_minute: Some(minute),
                        period_seconds: None,
                    });
                } else if let Ok(secs) = parse_duration(token) {
                    new_timers.push(Timer {
                        id: 0,
                        profile: profile.clone(),
                        kind: TimerKind::Once,
                        spec: token.clone(),
                        next_at: now_utc + ChronoDuration::seconds(secs as i64),
                        at_minute: None,
                        period_seconds: None,
                    });
                } else {
                    return Err(AppError::usage(format!("invalid time '{token}'")));
                }
            }
        }
    }

    let backend = default_backend();
    let mut store = ScheduleStore::load(&ctx.paths.schedules_path())?;
    let exe = std::env::current_exe().map_err(|e| {
        AppError::runtime(
            "scheduler_error",
            format!("could not locate tt executable: {e}"),
        )
    })?;
    let mut added_ids: Vec<u64> = Vec::new();
    for mut timer in new_timers {
        timer.id = store.next_id();
        if let Err(e) = backend.register(&timer, &exe) {
            for id in &added_ids {
                let _ = backend.unregister(*id);
                store.remove_id(*id);
            }
            return Err(e);
        }
        added_ids.push(timer.id);
        store.timers.push(timer);
    }
    if let Err(e) = store.save(&ctx.paths.schedules_path()) {
        for id in &added_ids {
            let _ = backend.unregister(*id);
        }
        return Err(e);
    }

    let added: Vec<&Timer> = store
        .timers
        .iter()
        .filter(|t| added_ids.contains(&t.id))
        .collect();
    if ctx.json {
        let rows: Vec<Value> = added.iter().map(|t| timer_to_json(t, &config)).collect();
        ctx.print_json(&json!({"added": rows}));
    } else {
        for t in &added {
            println!(
                "Scheduled {} for {}: {} (next at {}, timer {})",
                t.kind.as_str(),
                t.profile,
                t.spec,
                format_local_hhmm(t.next_at),
                t.id
            );
        }
    }
    Ok(EXIT_OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn bounded_history_keeps_newest_entries_and_line_limit() {
        let existing: String = (0..600).map(|i| format!("line-{i}\n")).collect();
        let out = bounded_history(&existing, "newest");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), HISTORY_MAX_LINES);
        assert_eq!(lines.last().copied(), Some("newest"));
        assert_eq!(lines.first().copied(), Some("line-101"));
        assert!(out.len() <= HISTORY_MAX_BYTES);
    }

    #[test]
    fn bounded_history_respects_byte_limit() {
        let big = "x".repeat(HISTORY_MAX_BYTES / 2);
        let existing = format!("{big}\n{big}\n{big}\n");
        let out = bounded_history(&existing, "newest");
        assert!(out.len() <= HISTORY_MAX_BYTES);
        assert!(out.ends_with("newest\n"));
        assert_eq!(out.lines().count(), 2);
    }

    #[test]
    fn daily_advance_uses_supplied_now_not_wall_clock() {
        let mut timer = Timer {
            id: 1,
            profile: "work".into(),
            kind: TimerKind::Daily,
            spec: "10:00".into(),
            next_at: Utc.with_ymd_and_hms(2020, 1, 2, 9, 0, 0).unwrap(),
            at_minute: Some(600),
            period_seconds: None,
        };
        let now = Utc.with_ymd_and_hms(2020, 1, 2, 9, 30, 0).unwrap();
        advance_repeating(&mut timer, now);
        assert!(timer.next_at < Utc.with_ymd_and_hms(2021, 1, 1, 0, 0, 0).unwrap());
    }
}
