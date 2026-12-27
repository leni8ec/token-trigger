use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};

/// Resolved filesystem locations for configuration, state and managed accounts.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config_file: PathBuf,
    pub state_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl Paths {
    /// Discover platform paths. Internal environment overrides are used by tests.
    pub fn discover() -> Self {
        let home = home_dir().unwrap_or_else(|| PathBuf::from("."));
        let config_default = default_config_path(&home);
        let (state_default, data_default) = default_state_and_data_dirs(&home);

        let config_file = std::env::var_os("TOKEN_TRIGGER_CONFIG")
            .map(PathBuf::from)
            .unwrap_or(config_default);
        let state_dir = std::env::var_os("TOKEN_TRIGGER_STATE_DIR")
            .map(PathBuf::from)
            .unwrap_or(state_default);
        let data_dir = std::env::var_os("TOKEN_TRIGGER_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or(data_default);

        Self {
            config_file,
            state_dir,
            data_dir,
        }
    }

    pub fn with_config_override(&self, config: Option<&str>) -> Self {
        let mut out = self.clone();
        if let Some(c) = config {
            out.config_file = expand_path(c);
        }
        out
    }

    pub fn accounts_dir(&self) -> PathBuf {
        self.data_dir.join("accounts")
    }

    pub fn history_path(&self) -> PathBuf {
        self.state_dir.join("history.jsonl")
    }

    pub fn schedules_path(&self) -> PathBuf {
        self.state_dir.join("schedules.json")
    }

    pub fn locks_dir(&self) -> PathBuf {
        self.state_dir.join("locks")
    }

    pub fn retry_path(&self) -> PathBuf {
        self.state_dir.join("retry.json")
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
}

fn default_config_path(home: &Path) -> PathBuf {
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata)
                .join("token-trigger")
                .join("config.toml");
        }
    } else if cfg!(target_os = "macos") {
        return home
            .join("Library")
            .join("Application Support")
            .join("token-trigger")
            .join("config.toml");
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("token-trigger").join("config.toml");
    }
    home.join(".config")
        .join("token-trigger")
        .join("config.toml")
}

fn default_state_and_data_dirs(home: &Path) -> (PathBuf, PathBuf) {
    if cfg!(windows) {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"))
            .join("token-trigger");
        return (base.clone(), base);
    }
    if cfg!(target_os = "macos") {
        let base = home
            .join("Library")
            .join("Application Support")
            .join("token-trigger");
        return (base.clone(), base);
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local").join("state"))
        .join("token-trigger");
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local").join("share"))
        .join("token-trigger");
    (state, data)
}

/// Expand a leading `~` and make the path absolute.
pub fn expand_path(input: &str) -> PathBuf {
    let trimmed = input.trim();
    let expanded = if trimmed == "~" {
        home_dir().unwrap_or_else(|| PathBuf::from(trimmed))
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        home_dir().unwrap_or_else(|| PathBuf::from("~")).join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    if expanded.is_absolute() {
        normalize_path(&expanded)
    } else {
        std::env::current_dir()
            .map(|cwd| normalize_path(&cwd.join(&expanded)))
            .unwrap_or(expanded)
    }
}

/// Lexically normalize `.` and `..` without touching the filesystem.
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        use std::path::Component::*;
        match comp {
            CurDir => {}
            ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

pub fn absolute_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// Ensure a directory exists, mapping failures to a runtime error.
pub fn ensure_dir(path: &Path) -> AppResult<()> {
    std::fs::create_dir_all(path).map_err(|e| {
        AppError::runtime(
            "io",
            format!("could not create directory {}: {e}", path.display()),
        )
    })
}
