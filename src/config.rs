use crate::error::{AppError, AppResult};
use crate::paths::{
    absolute_string, ensure_dir, expand_path, normalize_path, write_atomic_file, Paths,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Defaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_timeout_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<bool>,
}

impl Defaults {
    pub fn trigger_timeout_secs(&self) -> u64 {
        self.timeout_seconds.unwrap_or(120)
    }

    pub fn confirm_timeout_secs(&self) -> u64 {
        self.confirm_timeout_seconds.unwrap_or(15)
    }

    pub fn history_enabled(&self) -> bool {
        self.history.unwrap_or(true)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderOverride {
    pub model: String,
    pub effort: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub provider: String,
    pub auth_dir: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub experimental: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_args: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<String, ProviderOverride>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, Profile>,
}

impl Config {
    pub fn load(path: &Path) -> AppResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path).map_err(|e| {
            AppError::config(format!(
                "could not read configuration {}: {e}",
                path.display()
            ))
        })?;
        let mut cfg: Config = toml::from_str(&text)?;
        if cfg.version.is_none() {
            cfg.version = Some(1);
        }
        for profile in cfg.profiles.values_mut() {
            let raw = profile.auth_dir.trim();
            if !raw.is_empty() {
                let expanded = if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
                    expand_path(raw)
                } else {
                    normalize_path(Path::new(raw))
                };
                profile.auth_dir = absolute_string(&expanded);
            }
        }
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> AppResult<()> {
        if let Some(v) = self.version {
            if v != 1 {
                return Err(AppError::config(format!(
                    "unsupported configuration version {v}; expected 1"
                )));
            }
        }
        for (name, profile) in &self.profiles {
            validate_profile_name(name)?;
            if profile.provider.trim().is_empty() {
                return Err(AppError::config(format!(
                    "profile '{name}' has an empty provider"
                )));
            }
            if profile.auth_dir.trim().is_empty() {
                return Err(AppError::config(format!(
                    "profile '{name}' has an empty auth_dir"
                )));
            }
            let Some(meta) = crate::providers::find_meta(&profile.provider) else {
                return Err(AppError::config(format!(
                    "profile '{name}' uses unsupported provider '{}' (supported: {})",
                    profile.provider,
                    crate::providers::supported_ids().join(", ")
                )));
            };
            if meta.experimental && !profile.experimental {
                return Err(AppError::config(format!(
                    "profile '{name}' uses experimental provider '{}' and requires experimental = true",
                    profile.provider
                )));
            }
            if !Path::new(&profile.auth_dir).is_absolute() {
                return Err(AppError::config(format!(
                    "profile '{name}' auth_dir must be an absolute path: {}",
                    profile.auth_dir
                )));
            }
            if profile.provider == "opencode"
                && Path::new(&profile.auth_dir)
                    .file_name()
                    .and_then(|n| n.to_str())
                    != Some("opencode")
            {
                return Err(AppError::config(format!(
                    "profile '{name}' auth_dir for opencode must be an OpenCode data folder named 'opencode': {}",
                    profile.auth_dir
                )));
            }
        }
        for (provider, ov) in &self.providers {
            if crate::providers::find_meta(provider).is_none() {
                return Err(AppError::config(format!(
                    "provider override '{provider}' is not supported by this build (supported: {})",
                    crate::providers::supported_ids().join(", ")
                )));
            }
            if ov.model.trim().is_empty() || ov.effort.trim().is_empty() {
                return Err(AppError::config(format!(
                    "provider override for '{provider}' requires both model and effort"
                )));
            }
        }
        if let Some(default) = &self.default_profile {
            if !self.profiles.contains_key(default) {
                return Err(AppError::config(format!(
                    "default_profile '{default}' is not a configured profile"
                )));
            }
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            ensure_dir(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        write_atomic_file(path, text.as_bytes(), false).map_err(|e| {
            AppError::runtime(
                "io",
                format!("could not save configuration {}: {e}", path.display()),
            )
        })?;
        Ok(())
    }

    pub fn profile(&self, name: &str) -> AppResult<&Profile> {
        self.profiles
            .get(name)
            .ok_or_else(|| AppError::usage(format!("unknown profile '{name}'")))
    }

    pub fn profile_mut(&mut self, name: &str) -> AppResult<&mut Profile> {
        self.profiles
            .get_mut(name)
            .ok_or_else(|| AppError::usage(format!("unknown profile '{name}'")))
    }

    /// Resolve profile names for a command: explicit names, `--all`, or implicit default/sole enabled.
    pub fn resolve_targets(
        &self,
        names: &[String],
        all: bool,
        command: &str,
    ) -> AppResult<Vec<String>> {
        if all {
            if !names.is_empty() {
                return Err(AppError::usage(format!(
                    "{command}: pass profile names or --all, not both"
                )));
            }
            return Ok(self
                .profiles
                .iter()
                .filter(|(_, p)| p.enabled)
                .map(|(n, _)| n.clone())
                .collect());
        }
        if !names.is_empty() {
            let mut out = Vec::new();
            for name in names {
                let p = self.profile(name)?;
                if !p.enabled {
                    return Err(AppError::usage(format!(
                        "profile '{name}' is disabled; run `tt profile use {name}` first"
                    )));
                }
                out.push(name.clone());
            }
            return Ok(out);
        }
        if let Some(default) = &self.default_profile {
            let p = self.profile(default)?;
            if !p.enabled {
                return Err(AppError::usage(format!(
                    "default profile '{default}' is disabled; run `tt profile use {default}` or `tt profile default <name>`"
                )));
            }
            return Ok(vec![default.clone()]);
        }
        let enabled: Vec<String> = self
            .profiles
            .iter()
            .filter(|(_, p)| p.enabled)
            .map(|(n, _)| n.clone())
            .collect();
        match enabled.len() {
            1 => Ok(enabled),
            0 => Err(AppError::usage(format!(
                "{command}: no enabled profiles; run `tt scan`, `tt profile add <name> --provider <provider>`, or `tt profile use <name>`"
            ))),
            _ => Err(AppError::usage(format!(
                "{command}: choose a profile ({}), set a default with `tt profile default <name>`, or pass --all",
                enabled.join(", ")
            ))),
        }
    }
}

pub fn validate_profile_name(name: &str) -> AppResult<()> {
    let ok = !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && name
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false);
    if !ok {
        return Err(AppError::usage(format!(
            "invalid profile name '{name}': use letters, digits, '.', '_' or '-' and start with a letter or digit"
        )));
    }
    Ok(())
}

/// Write a temporary file next to `target` and replace it atomically (legacy helper).
#[allow(dead_code)]
pub fn replace_file(tmp: &Path, target: &Path) -> std::io::Result<()> {
    match fs::rename(tmp, target) {
        Ok(()) => Ok(()),
        Err(_) => {
            if target.exists() {
                fs::remove_file(target)?;
            }
            fs::rename(tmp, target)
        }
    }
}

/// Load configuration using resolved paths.
pub fn load_config(paths: &Paths) -> AppResult<Config> {
    Config::load(&paths.config_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(provider: &str, auth_dir: &str) -> Profile {
        Profile {
            provider: provider.into(),
            auth_dir: auth_dir.into(),
            enabled: true,
            experimental: false,
            model: None,
            effort: None,
            prompt: None,
            cli_path: None,
            extra_args: None,
        }
    }

    #[test]
    fn rejects_unknown_provider_and_relative_auth_dir() {
        let abs = std::env::temp_dir().to_string_lossy().to_string();
        let mut cfg = Config::default();
        cfg.profiles.insert("bad".into(), profile("nope", &abs));
        assert!(cfg.validate().is_err());
        let mut cfg = Config::default();
        cfg.profiles
            .insert("bad".into(), profile("codex", "relative/path"));
        assert!(cfg.validate().is_err());
        let mut cfg = Config::default();
        cfg.profiles.insert("ok".into(), profile("codex", &abs));
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn experimental_provider_requires_opt_in() {
        let abs = std::env::temp_dir().to_string_lossy().to_string();
        let mut cfg = Config::default();
        cfg.profiles
            .insert("agy".into(), profile("antigravity", &abs));
        assert!(cfg.validate().is_err());
        cfg.profiles.get_mut("agy").unwrap().experimental = true;
        assert!(cfg.validate().is_ok());
        cfg.profiles.get_mut("agy").unwrap().experimental = false;
        cfg.profiles.insert("zai".into(), profile("zai", &abs));
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn load_expands_tilde_in_auth_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        fs::write(
            &path,
            "[profiles.work]\nprovider = \"codex\"\nauth_dir = \"~/.codex\"\n",
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        let auth = &cfg.profiles["work"].auth_dir;
        assert!(Path::new(auth).is_absolute());
        assert!(auth.ends_with(".codex"));
        assert!(!auth.starts_with('~'));
    }
}
