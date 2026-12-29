use crate::config::{Config, Profile};
use crate::error::{AppError, AppResult};

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod common;
pub mod opencode;
pub mod zai;

pub const CODEX_MODEL: &str = "gpt-6-luna";
pub const CODEX_EFFORT: &str = "none";
pub const CLAUDE_MODEL: &str = "haiku";
pub const CLAUDE_EFFORT: &str = "low";
pub const OPENCODE_MODEL: &str = "opencode-go/hy4-flash";
pub const OPENCODE_EFFORT: &str = "-";
pub const ANTIGRAVITY_MODEL: &str = "gemini-3.5-flash-lite";
pub const ANTIGRAVITY_EFFORT: &str = "none";
pub const ZAI_MODEL: &str = "glm-5.3-flash";
pub const ZAI_EFFORT: &str = "-";

#[derive(Debug, Clone, Copy)]
pub struct ProviderMeta {
    pub id: &'static str,
    pub display_name: &'static str,
    pub default_model: &'static str,
    pub default_effort: &'static str,
    pub effort_fallback: &'static [&'static str],
    pub supports_auth_dir: bool,
    pub native_login: bool,
    pub experimental: bool,
}

pub const CODEX_META: ProviderMeta = ProviderMeta {
    id: "codex",
    display_name: "OpenAI Codex",
    default_model: CODEX_MODEL,
    default_effort: CODEX_EFFORT,
    effort_fallback: &["minimal", "low"],
    supports_auth_dir: true,
    native_login: true,
    experimental: false,
};

pub const CLAUDE_META: ProviderMeta = ProviderMeta {
    id: "claude",
    display_name: "Claude Code",
    default_model: CLAUDE_MODEL,
    default_effort: CLAUDE_EFFORT,
    effort_fallback: &[],
    supports_auth_dir: true,
    native_login: true,
    experimental: false,
};

pub const OPENCODE_META: ProviderMeta = ProviderMeta {
    id: "opencode",
    display_name: "OpenCode Go",
    default_model: OPENCODE_MODEL,
    default_effort: OPENCODE_EFFORT,
    effort_fallback: &[],
    supports_auth_dir: true,
    native_login: true,
    experimental: false,
};

pub const ANTIGRAVITY_META: ProviderMeta = ProviderMeta {
    id: "antigravity",
    display_name: "Google Antigravity",
    default_model: ANTIGRAVITY_MODEL,
    default_effort: ANTIGRAVITY_EFFORT,
    effort_fallback: &["low", "medium"],
    supports_auth_dir: true,
    native_login: true,
    experimental: true,
};

pub const ZAI_META: ProviderMeta = ProviderMeta {
    id: "zai",
    display_name: "Z.ai GLM Coding Plan",
    default_model: ZAI_MODEL,
    default_effort: ZAI_EFFORT,
    effort_fallback: &[],
    supports_auth_dir: true,
    native_login: false,
    experimental: true,
};

/// Provider adapters present in this build.
pub fn all_meta() -> &'static [ProviderMeta] {
    &[
        CODEX_META,
        CLAUDE_META,
        OPENCODE_META,
        ANTIGRAVITY_META,
        ZAI_META,
    ]
}

pub fn find_meta(id: &str) -> Option<&'static ProviderMeta> {
    all_meta().iter().find(|m| m.id == id)
}

pub fn supported_ids() -> Vec<&'static str> {
    all_meta().iter().map(|m| m.id).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueSource {
    Profile,
    ProviderOverride,
    Builtin,
}

impl ValueSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ValueSource::Profile => "profile",
            ValueSource::ProviderOverride => "user",
            ValueSource::Builtin => "built-in",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedModel {
    pub model: String,
    pub effort: String,
    pub model_source: ValueSource,
    pub effort_source: ValueSource,
}

/// Resolve model and effort for a profile: profile -> provider override -> built-in default.
pub fn resolve_model(profile: &Profile, config: &Config) -> AppResult<ResolvedModel> {
    let meta = find_meta(&profile.provider).ok_or_else(|| {
        AppError::usage(format!(
            "provider '{}' is not supported by this build (supported: {})",
            profile.provider,
            supported_ids().join(", ")
        ))
    })?;
    let provider_override = config.providers.get(meta.id);

    let (model, model_source) =
        if let Some(m) = profile.model.as_ref().filter(|m| !m.trim().is_empty()) {
            (m.clone(), ValueSource::Profile)
        } else if let Some(ov) = provider_override {
            (ov.model.clone(), ValueSource::ProviderOverride)
        } else {
            (meta.default_model.to_string(), ValueSource::Builtin)
        };

    let (effort, effort_source) =
        if let Some(e) = profile.effort.as_ref().filter(|e| !e.trim().is_empty()) {
            (e.clone(), ValueSource::Profile)
        } else if let Some(ov) = provider_override {
            (ov.effort.clone(), ValueSource::ProviderOverride)
        } else {
            (meta.default_effort.to_string(), ValueSource::Builtin)
        };

    Ok(ResolvedModel {
        model,
        effort,
        model_source,
        effort_source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Profile, ProviderOverride};

    fn profile(model: Option<&str>, effort: Option<&str>) -> Profile {
        Profile {
            provider: "codex".into(),
            auth_dir: "/tmp/codex".into(),
            enabled: true,
            experimental: false,
            model: model.map(|s| s.to_string()),
            effort: effort.map(|s| s.to_string()),
            prompt: None,
            cli_path: None,
            extra_args: None,
        }
    }

    #[test]
    fn resolution_precedence_profile_over_override_over_builtin() {
        let mut cfg = Config::default();
        let builtin = resolve_model(&profile(None, None), &cfg).unwrap();
        assert_eq!(builtin.model, "gpt-6-luna");
        assert_eq!(builtin.effort, "none");
        assert_eq!(builtin.model_source, ValueSource::Builtin);

        cfg.providers.insert(
            "codex".into(),
            ProviderOverride {
                model: "override-model".into(),
                effort: "low".into(),
            },
        );
        let ov = resolve_model(&profile(None, None), &cfg).unwrap();
        assert_eq!(ov.model, "override-model");
        assert_eq!(ov.effort, "low");
        assert_eq!(ov.model_source, ValueSource::ProviderOverride);
        assert_eq!(ov.effort_source, ValueSource::ProviderOverride);

        let both = resolve_model(&profile(Some("gpt-6-luna"), Some("minimal")), &cfg).unwrap();
        assert_eq!(both.model, "gpt-6-luna");
        assert_eq!(both.effort, "minimal");
        assert_eq!(both.model_source, ValueSource::Profile);
        assert_eq!(both.effort_source, ValueSource::Profile);

        let only_effort = resolve_model(&profile(None, Some("high")), &cfg).unwrap();
        assert_eq!(only_effort.model, "override-model");
        assert_eq!(only_effort.effort, "high");
    }
}
