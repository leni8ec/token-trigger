//! `tt` shim: forwards every invocation to the canonical `token-trigger` binary.
use std::env;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn canonical_binary() -> PathBuf {
    let exe_name = if cfg!(windows) {
        "token-trigger.exe"
    } else {
        "token-trigger"
    };
    if let Ok(current) = env::current_exe() {
        if let Some(dir) = current.parent() {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return candidate;
            }
            // Cargo puts bins side by side; also handle running from a shim directory one level away.
            if let Some(parent) = dir.parent() {
                let candidate = parent.join(exe_name);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(exe_name)
}

fn main() -> ExitCode {
    let target = canonical_binary();
    let args: Vec<_> = env::args_os().skip(1).collect();

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = Command::new(&target).args(&args).exec();
        eprintln!("tt: could not run {}: {err}", target.display());
        return ExitCode::from(127);
    }

    #[cfg(not(unix))]
    {
        match Command::new(&target).args(&args).status() {
            Ok(status) => match status.code() {
                Some(code) => ExitCode::from(code as u8),
                None => ExitCode::from(1),
            },
            Err(err) => {
                eprintln!("tt: could not run {}: {err}", target.display());
                ExitCode::from(1)
            }
        }
    }
}
