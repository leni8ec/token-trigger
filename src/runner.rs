use crate::error::{AppError, AppResult};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct RunSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub clear_env: bool,
    pub cwd: Option<PathBuf>,
    pub timeout: Duration,
    pub inherit_stdio: bool,
}

impl RunSpec {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            clear_env: false,
            cwd: None,
            timeout: Duration::from_secs(120),
            inherit_stdio: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CmdOutput {
    pub success: bool,
    pub status_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
    pub duration_ms: u64,
}

impl CmdOutput {
    pub fn stdout_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).to_string()
    }

    pub fn stderr_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stderr).to_string()
    }

    pub fn tail(&self, max: usize) -> String {
        let stderr = String::from_utf8_lossy(&self.stderr).trim().to_string();
        let text = if stderr.is_empty() {
            String::from_utf8_lossy(&self.stdout).trim().to_string()
        } else {
            stderr
        };
        truncate_tail(&text, max)
    }
}

/// Redact bearer tokens, JWTs and long token-like runs from text that may be shown to the user.
pub fn redact_secrets(input: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut redact_next = false;
    for word in input.split_whitespace() {
        if redact_next {
            out.push("[redacted]".into());
            redact_next = false;
            continue;
        }
        if word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("token") {
            out.push(word.to_string());
            redact_next = true;
            continue;
        }
        let trimmed = word.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | ')' | '('));
        let long_token = trimmed.len() >= 32
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && trimmed.chars().any(|c| c.is_ascii_digit());
        if long_token {
            out.push("[redacted]".into());
        } else {
            out.push(word.to_string());
        }
    }
    out.join(" ")
}

pub fn truncate_tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) && start < text.len() {
        start += 1;
    }
    format!("…{}", &text[start..])
}

fn capture_stream<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    if out.len() > MAX_CAPTURE_BYTES {
                        let drop = out.len() - MAX_CAPTURE_BYTES;
                        out.drain(..drop);
                    }
                }
            }
        }
        out
    })
}

fn safe_env_keys() -> &'static [&'static str] {
    &[
        "PATH",
        "Path",
        "HOME",
        "USERPROFILE",
        "SYSTEMROOT",
        "SystemRoot",
        "TEMP",
        "TMP",
        "APPDATA",
        "LOCALAPPDATA",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "LANG",
        "LC_ALL",
    ]
}

/// Resolve a program name to an executable, handling Windows `.cmd`/`.bat` shims.
/// Returns (program, prefix_args).
pub fn resolve_invocation(program: &str) -> (PathBuf, Vec<String>) {
    #[cfg(windows)]
    {
        let path = PathBuf::from(program);
        let try_direct = |p: &std::path::Path| -> Option<PathBuf> {
            if p.is_file() {
                Some(p.to_path_buf())
            } else {
                None
            }
        };
        let exts: Vec<String> = std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();
        let mut candidates: Vec<PathBuf> = Vec::new();
        if path.components().count() > 1 || path.is_absolute() {
            if path.extension().is_none() {
                for ext in &exts {
                    candidates.push(PathBuf::from(format!("{program}{ext}")));
                }
            }
            candidates.push(path.clone());
        } else if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                if path.extension().is_some() {
                    candidates.push(dir.join(program));
                } else {
                    for ext in &exts {
                        candidates.push(dir.join(format!("{program}{ext}")));
                    }
                    candidates.push(dir.join(program));
                }
            }
        }
        for cand in candidates {
            if let Some(found) = try_direct(&cand) {
                let is_batch = found
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| {
                        let e = e.to_lowercase();
                        e == "cmd" || e == "bat"
                    })
                    .unwrap_or(false);
                if is_batch {
                    return (
                        PathBuf::from("cmd.exe"),
                        vec!["/C".into(), found.to_string_lossy().to_string()],
                    );
                }
                return (found, Vec::new());
            }
        }
        return (path, Vec::new());
    }
    #[cfg(not(windows))]
    {
        (PathBuf::from(program), Vec::new())
    }
}

pub fn run(spec: &RunSpec) -> AppResult<CmdOutput> {
    let (program, prefix_args) = resolve_invocation(&spec.program);
    let mut cmd = Command::new(&program);
    cmd.args(&prefix_args);
    cmd.args(&spec.args);
    if spec.clear_env {
        cmd.env_clear();
        for key in safe_env_keys() {
            if let Some(val) = std::env::var_os(key) {
                cmd.env(key, val);
            }
        }
    }
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    if spec.inherit_stdio {
        cmd.stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
    } else {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    }

    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| {
        AppError::runtime(
            "cli_unavailable",
            format!("could not start {}: {e}", spec.program),
        )
    })?;

    if spec.inherit_stdio {
        let status = child.wait().map_err(|e| {
            AppError::runtime(
                "cli_failed",
                format!("failed to wait for {}: {e}", spec.program),
            )
        })?;
        return Ok(CmdOutput {
            success: status.success(),
            status_code: status.code(),
            duration_ms: started.elapsed().as_millis() as u64,
            ..Default::default()
        });
    }

    let out_handle = child.stdout.take().map(capture_stream);
    let err_handle = child.stderr.take().map(capture_stream);

    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= spec.timeout {
                    timed_out = true;
                    kill_tree(&mut child);
                    break child.wait().map_err(|e| {
                        AppError::runtime(
                            "cli_timeout",
                            format!("failed to stop timed out {}: {e}", spec.program),
                        )
                    })?;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                return Err(AppError::runtime(
                    "cli_failed",
                    format!("failed to wait for {}: {e}", spec.program),
                ));
            }
        }
    };

    let stdout = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();

    Ok(CmdOutput {
        success: status.success() && !timed_out,
        status_code: status.code(),
        stdout,
        stderr,
        timed_out,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_keeps_tail() {
        let s = "abcdefghij";
        assert_eq!(truncate_tail(s, 4), "…ghij");
        assert_eq!(truncate_tail(s, 100), s);
    }

    #[test]
    fn redacts_bearer_and_long_tokens() {
        let s = "failed Authorization: Bearer sk-1234567890abcdef1234567890abcdef1234 token=abc";
        let r = redact_secrets(s);
        assert!(!r.contains("sk-1234567890"));
        assert!(r.contains("[redacted]"));
        assert!(r.contains("failed Authorization: Bearer [redacted]"));
    }

    #[test]
    fn runs_echo_command() {
        let mut spec = RunSpec::new(if cfg!(windows) { "cmd" } else { "sh" });
        if cfg!(windows) {
            spec.args = vec!["/C".into(), "echo hello".into()];
        } else {
            spec.args = vec!["-c".into(), "echo hello".into()];
        }
        spec.timeout = Duration::from_secs(5);
        let out = run(&spec).unwrap();
        assert!(out.success);
        assert!(out.stdout_lossy().to_lowercase().contains("hello"));
    }
}
