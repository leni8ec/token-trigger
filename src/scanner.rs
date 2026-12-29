use crate::config::{Config, Profile};
use crate::error::AppResult;
use crate::paths::{absolute_string, expand_path, normalize_path};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct AddedProfile {
    pub name: String,
    pub provider: String,
    pub auth_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkippedProfile {
    pub name: String,
    pub provider: String,
    pub auth_dir: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScanOutcome {
    pub added: Vec<AddedProfile>,
    pub skipped: Vec<SkippedProfile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub provider: String,
    pub auth_dir: PathBuf,
}

fn has_any(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|n| dir.join(n).is_file())
}

fn is_dir(path: &Path) -> bool {
    path.is_dir()
}

fn sorted_children(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect(),
        Err(_) => Vec::new(),
    };
    out.sort();
    out
}

/// Bounded discovery of provider auth folders. Only explicit locations and one level of
/// home-directory entries (plus one child level under `.codex*` folders) are inspected.
pub fn discover_candidates(
    home: &Path,
    env_codex: Option<&Path>,
    env_claude: Option<&Path>,
    is_macos: bool,
    opencode_dirs: &[PathBuf],
) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut push = |provider: &str, dir: PathBuf| {
        let dir = normalize_path(&dir);
        let key = (provider.to_string(), path_key(&dir));
        if seen.insert(key) {
            out.push(Candidate {
                provider: provider.to_string(),
                auth_dir: dir,
            });
        }
    };

    // Codex: CODEX_HOME, ~/.codex, top-level .codex* dirs with auth.json directly or one level down.
    if let Some(dir) = env_codex {
        if is_dir(dir) && has_any(dir, &["auth.json"]) {
            push("codex", dir.to_path_buf());
        }
    }
    let default_codex = home.join(".codex");
    if is_dir(&default_codex) && has_any(&default_codex, &["auth.json"]) {
        push("codex", default_codex);
    }
    if let Ok(rd) = fs::read_dir(home) {
        let mut top: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with(".codex"))
                    .unwrap_or(false)
            })
            .collect();
        top.sort();
        for dir in top {
            if !is_dir(&dir) {
                continue;
            }
            if has_any(&dir, &["auth.json"]) {
                push("codex", dir.clone());
                continue;
            }
            for child in sorted_children(&dir) {
                if has_any(&child, &["auth.json"]) {
                    push("codex", child);
                }
            }
        }
    }

    // Claude Code: CLAUDE_CONFIG_DIR, ~/.claude, top-level .claude* entries with auth artifacts.
    let claude_files = [".credentials.json", ".claude.json"];
    if let Some(dir) = env_claude {
        if is_dir(dir) && has_any(dir, &claude_files) {
            push("claude", dir.to_path_buf());
        }
    }
    let default_claude = home.join(".claude");
    if is_dir(&default_claude) && (has_any(&default_claude, &claude_files) || is_macos) {
        push("claude", default_claude);
    }
    if let Ok(rd) = fs::read_dir(home) {
        let mut top: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with(".claude"))
                    .unwrap_or(false)
            })
            .collect();
        top.sort();
        for dir in top {
            if is_dir(&dir) && has_any(&dir, &claude_files) {
                push("claude", dir);
            }
        }
    }

    for dir in opencode_dirs {
        if is_dir(dir) && crate::providers::opencode::has_store(dir) {
            push("opencode", dir.clone());
        }
    }

    out.sort_by(|a, b| {
        a.provider
            .cmp(&b.provider)
            .then_with(|| a.auth_dir.cmp(&b.auth_dir))
    });
    out
}

fn path_key(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    if cfg!(windows) {
        s.to_lowercase().replace('/', "\\")
    } else {
        s
    }
}

fn label_from_path(provider: &str, path: &Path) -> String {
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(provider);
    let mut label = String::new();
    for ch in base.trim_start_matches('.').chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '.' {
            label.push(ch.to_ascii_lowercase());
        } else {
            label.push('-');
        }
    }
    while label.contains("--") {
        label = label.replace("--", "-");
    }
    let label = label.trim_matches('-').trim_matches('.').to_string();
    if label.is_empty() {
        return provider.to_string();
    }
    if label.starts_with(provider) {
        label
    } else {
        format!("{provider}-{label}")
    }
}

fn unique_name(base: &str, used: &mut BTreeSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let cand = format!("{base}-{n}");
        if used.insert(cand.clone()) {
            return cand;
        }
        n += 1;
    }
}

pub fn scan_into(config: &mut Config, paths: &crate::paths::Paths) -> AppResult<ScanOutcome> {
    let home = crate::paths::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let env_codex = std::env::var("CODEX_HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| expand_path(&v));
    let env_claude = std::env::var("CLAUDE_CONFIG_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| expand_path(&v));
    let candidates = discover_candidates(
        &home,
        env_codex.as_deref(),
        env_claude.as_deref(),
        cfg!(target_os = "macos"),
        &crate::providers::opencode::candidate_data_dirs(),
    );
    let _ = paths;
    Ok(merge_candidates(config, candidates))
}

fn merge_candidates(config: &mut Config, candidates: Vec<Candidate>) -> ScanOutcome {
    let mut used: BTreeSet<String> = config.profiles.keys().cloned().collect();
    let mut existing_by_dir: Vec<(String, String, String)> = config
        .profiles
        .iter()
        .map(|(name, p)| {
            (
                path_key(&normalize_path(Path::new(&p.auth_dir))),
                name.clone(),
                p.provider.clone(),
            )
        })
        .collect();
    let mut outcome = ScanOutcome::default();

    for cand in candidates {
        let key = path_key(&cand.auth_dir);
        if let Some((_, name, provider)) = existing_by_dir.iter().find(|(k, _, _)| *k == key) {
            outcome.skipped.push(SkippedProfile {
                name: name.clone(),
                provider: provider.clone(),
                auth_dir: absolute_string(&cand.auth_dir),
                reason: "already_configured".into(),
            });
            continue;
        }
        let base = label_from_path(&cand.provider, &cand.auth_dir);
        let name = unique_name(&base, &mut used);
        let auth_dir = absolute_string(&cand.auth_dir);
        config.profiles.insert(
            name.clone(),
            Profile {
                provider: cand.provider.clone(),
                auth_dir: auth_dir.clone(),
                enabled: true,
                experimental: false,
                model: None,
                effort: None,
                prompt: None,
                cli_path: None,
                extra_args: None,
            },
        );
        existing_by_dir.push((key, name.clone(), cand.provider.clone()));
        outcome.added.push(AddedProfile {
            name,
            provider: cand.provider,
            auth_dir,
        });
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_codex_and_nested_accounts() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::write(home.join(".codex").join("auth.json"), "{}").unwrap();
        fs::create_dir_all(home.join(".codex-t3").join("work")).unwrap();
        fs::write(home.join(".codex-t3").join("work").join("auth.json"), "{}").unwrap();
        fs::create_dir_all(home.join(".codex-empty")).unwrap();
        fs::create_dir_all(home.join("projects").join(".codex")).unwrap();
        fs::write(home.join("projects").join(".codex").join("auth.json"), "{}").unwrap();

        let found = discover_candidates(home, None, None, false, &[]);
        let names: Vec<String> = found
            .iter()
            .map(|c| c.auth_dir.display().to_string())
            .collect();
        assert_eq!(found.len(), 2);
        assert!(names.iter().any(|n| n.ends_with(".codex")));
        assert!(names.iter().any(|n| n.ends_with("work")));
    }

    #[test]
    fn label_and_unique_names() {
        let mut used = BTreeSet::new();
        used.insert("codex".to_string());
        assert_eq!(unique_name("codex", &mut used), "codex-2");
        assert_eq!(unique_name("codex-work", &mut used), "codex-work");
        assert_eq!(
            label_from_path("codex", Path::new("/home/u/.codex")),
            "codex"
        );
        assert_eq!(
            label_from_path("codex", Path::new("/home/u/.codex-work")),
            "codex-work"
        );
        assert_eq!(
            label_from_path("codex", Path::new("/home/u/.codex-t3/work")),
            "codex-work"
        );
    }

    #[test]
    fn scan_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::write(home.join(".codex").join("auth.json"), "{}").unwrap();
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::write(home.join(".claude").join(".credentials.json"), "{}").unwrap();
        let opencode_dir = home.join("custom").join("opencode");
        fs::create_dir_all(&opencode_dir).unwrap();
        fs::write(opencode_dir.join("opencode.db"), "").unwrap();
        let mut cfg = Config::default();
        let cands = discover_candidates(home, None, None, false, &[opencode_dir]);
        assert_eq!(cands.len(), 3);
        let first = merge_candidates(&mut cfg, cands.clone());
        assert_eq!(first.added.len(), 3);
        assert!(first.skipped.is_empty());
        assert!(cfg.profiles.contains_key("opencode"));
        let second = merge_candidates(&mut cfg, cands);
        assert!(second.added.is_empty());
        assert_eq!(second.skipped.len(), 3);
        assert!(second
            .skipped
            .iter()
            .all(|s| s.reason == "already_configured"));
    }
}
