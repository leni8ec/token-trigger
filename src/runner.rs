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

pub fn run(spec: &RunSpec) -> AppResult<CmdOutput> {
    let mut cmd = Command::new(&spec.program);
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
