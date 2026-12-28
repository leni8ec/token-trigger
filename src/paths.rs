use crate::error::{AppError, AppResult};
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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
    let keys: &[&str] = if cfg!(windows) {
        &["USERPROFILE", "HOME"]
    } else {
        &["HOME", "USERPROFILE"]
    };
    keys.iter().find_map(|key| {
        std::env::var_os(key)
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
    fs::create_dir_all(path).map_err(|e| {
        AppError::runtime(
            "io",
            format!("could not create directory {}: {e}", path.display()),
        )
    })?;
    set_private_dir(path);
    Ok(())
}

pub fn set_private_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            if meta.permissions().mode() & 0o777 != 0o600 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
            }
        }
    }
    let _ = path;
}

pub fn set_private_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            if meta.permissions().mode() & 0o777 != 0o700 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
            }
        }
    }
    let _ = path;
}

/// Write a private file atomically: unique temp file in the same directory, fsync,
/// optional preservation of the existing Unix permissions, then rename over the target.
pub fn write_atomic_file(
    path: &Path,
    bytes: &[u8],
    preserve_existing_permissions: bool,
) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let parent_existed = parent.exists();
    fs::create_dir_all(parent)?;
    if !parent_existed {
        set_private_dir(parent);
    }
    let _ = preserve_existing_permissions;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nanos));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    let mut file = opts.open(&tmp)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if preserve_existing_permissions {
            fs::metadata(path)
                .ok()
                .map(|m| m.permissions().mode() & 0o777)
                .filter(|m| *m != 0)
                .unwrap_or(0o600)
        } else {
            0o600
        };
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
    }
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if let Err(first) = fs::rename(&tmp, path) {
        if path.exists() {
            fs::remove_file(path)?;
            fs::rename(&tmp, path)?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err(first);
        }
    }
    #[cfg(unix)]
    {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

/// Acquire a blocking exclusive lock in the state directory. The lock is released when
/// the returned file handle is dropped.
pub fn acquire_lock(name: &str) -> AppResult<File> {
    let dir = Paths::discover().locks_dir();
    ensure_dir(&dir)?;
    let path = dir.join(format!("{name}.lock"));
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| {
            AppError::runtime(
                "lock",
                format!("could not open lock {}: {e}", path.display()),
            )
        })?;
    set_private_file(&path);
    file.lock().map_err(|e| {
        AppError::runtime(
            "lock",
            format!("could not acquire lock {}: {e}", path.display()),
        )
    })?;
    Ok(file)
}

pub fn auth_lock_name(provider: &str, auth_dir: &Path) -> String {
    let mut text = normalize_path(auth_dir).to_string_lossy().to_string();
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("auth-{provider}-{:016x}", hasher.finish())
}

pub fn trigger_lock_name(profile: &str) -> String {
    format!("trigger-{profile}")
}
