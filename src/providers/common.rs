use crate::error::{AppError, AppResult};
use crate::report::TokenCounters;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct TriggerPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub timeout_secs: u64,
    pub model: String,
    pub effort: String,
    pub prompt: String,
}

#[derive(Debug, Clone)]
pub struct TriggerEvidence {
    pub reply: Option<String>,
    pub model: Option<String>,
    pub tokens: TokenCounters,
    pub evidence: String,
}

pub struct TempWorkspace {
    pub path: PathBuf,
}

impl TempWorkspace {
    pub fn create() -> AppResult<Self> {
        let base = std::env::temp_dir();
        let unique = format!(
            "token-trigger-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        );
        let path = base.join(unique);
        fs::create_dir_all(&path).map_err(|e| {
            AppError::runtime("io", format!("could not create {}: {e}", path.display()))
        })?;
        Ok(Self { path })
    }

    /// Keep the directory on disk after returning its path; the caller cleans it up.
    pub fn into_path(self) -> PathBuf {
        let path = self.path.clone();
        std::mem::forget(self);
        path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn truncate_reply(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.len() <= 1024 {
        return trimmed.to_string();
    }
    let mut end = 1024;
    while !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = trimmed[..end].to_string();
    out.push('…');
    out
}
