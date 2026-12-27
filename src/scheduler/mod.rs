use crate::error::{AppError, AppResult};
use crate::schedule::Timer;
use std::path::Path;

pub const TASK_PREFIX: &str = "token-trigger-";

pub trait ScheduleBackend {
    fn name(&self) -> &'static str;
    fn available(&self) -> Result<(), String>;
    fn register(&self, timer: &Timer, executable: &Path) -> AppResult<()>;
    fn unregister(&self, id: u64) -> AppResult<()>;
}

pub fn task_name(id: u64) -> String {
    format!("{TASK_PREFIX}{id}")
}

pub fn default_backend() -> Box<dyn ScheduleBackend> {
    #[cfg(windows)]
    {
        Box::new(WindowsTaskScheduler)
    }
    #[cfg(not(windows))]
    {
        Box::new(UnsupportedBackend)
    }
}

pub struct UnsupportedBackend;

impl ScheduleBackend for UnsupportedBackend {
    fn name(&self) -> &'static str {
        "unsupported"
    }
    fn available(&self) -> Result<(), String> {
        Err(
            "native scheduler backend for this operating system is not implemented in this build"
                .into(),
        )
    }
    fn register(&self, _timer: &Timer, _executable: &Path) -> AppResult<()> {
        Err(AppError::runtime(
            "scheduler_unavailable",
            "native scheduler backend for this operating system is not implemented in this build",
        ))
    }
    fn unregister(&self, _id: u64) -> AppResult<()> {
        Err(AppError::runtime(
            "scheduler_unavailable",
            "native scheduler backend for this operating system is not implemented in this build",
        ))
    }
}

#[cfg(windows)]
pub struct WindowsTaskScheduler;

#[cfg(windows)]
impl WindowsTaskScheduler {
    fn run_schtasks(&self, args: &[&str]) -> AppResult<String> {
        let output = std::process::Command::new("schtasks")
            .args(args)
            .output()
            .map_err(|e| {
                AppError::runtime(
                    "scheduler_unavailable",
                    format!("could not run schtasks: {e}"),
                )
            })?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if !output.status.success() {
            return Err(AppError::runtime(
                "scheduler_error",
                format!(
                    "schtasks {} failed: {}",
                    args.first().copied().unwrap_or(""),
                    stderr.trim().if_empty_then(&stdout)
                ),
            ));
        }
        Ok(stdout)
    }
}

#[cfg(windows)]
trait IfEmptyThen {
    fn if_empty_then<'a>(&'a self, fallback: &'a str) -> &'a str;
}

#[cfg(windows)]
impl IfEmptyThen for str {
    fn if_empty_then<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.trim().is_empty() {
            fallback
        } else {
            self
        }
    }
}

#[cfg(windows)]
fn build_task_xml(timer: &Timer, executable: &Path) -> String {
    use chrono::Local;
    let start = timer
        .next_at
        .with_timezone(&Local)
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string();
    let exe = xml_escape(&executable.to_string_lossy());
    let args = format!("s fire {}", timer.id);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
  <RegistrationInfo><Description>token-trigger timer {id}</Description></RegistrationInfo>\r\n\
  <Triggers><TimeTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled></TimeTrigger></Triggers>\r\n\
  <Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\r\n\
  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable><Enabled>true</Enabled><Hidden>false</Hidden><ExecutionTimeLimit>PT5M</ExecutionTimeLimit><Priority>7</Priority></Settings>\r\n\
  <Actions Context=\"Author\"><Exec><Command>{exe}</Command><Arguments>{args}</Arguments></Exec></Actions>\r\n\
</Task>\r\n",
        id = timer.id,
    )
}

#[cfg(windows)]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(windows)]
impl ScheduleBackend for WindowsTaskScheduler {
    fn name(&self) -> &'static str {
        "Windows Task Scheduler"
    }

    fn available(&self) -> Result<(), String> {
        let out = std::process::Command::new("schtasks")
            .arg("/?")
            .output()
            .map_err(|e| format!("schtasks is not available: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err("schtasks command failed".into())
        }
    }

    fn register(&self, timer: &Timer, executable: &Path) -> AppResult<()> {
        let xml = build_task_xml(timer, executable);
        let utf16: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut bytes = Vec::with_capacity(utf16.len() + 2);
        bytes.extend_from_slice(&[0xFF, 0xFE]);
        bytes.extend_from_slice(&utf16);

        let temp = std::env::temp_dir().join(format!(
            "token-trigger-task-{}-{}.xml",
            std::process::id(),
            timer.id
        ));
        std::fs::write(&temp, &bytes).map_err(|e| {
            AppError::runtime("scheduler_error", format!("could not write task XML: {e}"))
        })?;
        let temp_str = temp.to_string_lossy().to_string();
        let name = task_name(timer.id);
        let result = self.run_schtasks(&["/Create", "/TN", &name, "/XML", &temp_str, "/F"]);
        let _ = std::fs::remove_file(&temp);
        result.map(|_| ())
    }

    fn unregister(&self, id: u64) -> AppResult<()> {
        let name = task_name(id);
        match self.run_schtasks(&["/Delete", "/TN", &name, "/F"]) {
            Ok(_) => Ok(()),
            Err(e) => {
                // Deleting a task that is already absent is not an error for our purposes.
                let msg = e.message.to_lowercase();
                if msg.contains("cannot find")
                    || msg.contains("not found")
                    || msg.contains("не удается найти")
                {
                    Ok(())
                } else {
                    Err(e)
                }
            }
        }
    }
}

#[cfg(test)]
pub struct FakeBackend {
    pub registered: std::sync::Mutex<Vec<(u64, String)>>,
    pub unregistered: std::sync::Mutex<Vec<u64>>,
    pub fail_register: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl Default for FakeBackend {
    fn default() -> Self {
        Self {
            registered: std::sync::Mutex::new(Vec::new()),
            unregistered: std::sync::Mutex::new(Vec::new()),
            fail_register: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

#[cfg(test)]
impl ScheduleBackend for FakeBackend {
    fn name(&self) -> &'static str {
        "fake"
    }
    fn available(&self) -> Result<(), String> {
        Ok(())
    }
    fn register(&self, timer: &Timer, _executable: &Path) -> AppResult<()> {
        if self.fail_register.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(AppError::runtime(
                "scheduler_error",
                "fake scheduler failure",
            ));
        }
        self.registered
            .lock()
            .unwrap()
            .push((timer.id, timer.next_at.to_rfc3339()));
        Ok(())
    }
    fn unregister(&self, id: u64) -> AppResult<()> {
        self.unregistered.lock().unwrap().push(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::TimerKind;
    use chrono::{TimeZone, Utc};

    #[test]
    fn fake_backend_tracks_register_and_unregister() {
        let backend = FakeBackend::default();
        let timer = Timer {
            id: 7,
            profile: "work".into(),
            kind: TimerKind::Once,
            spec: "30".into(),
            next_at: Utc.with_ymd_and_hms(2026, 12, 27, 13, 0, 0).unwrap(),
            at_minute: None,
            period_seconds: None,
        };
        backend.register(&timer, Path::new("tt")).unwrap();
        assert_eq!(backend.registered.lock().unwrap().len(), 1);
        backend.unregister(7).unwrap();
        assert_eq!(backend.unregistered.lock().unwrap().as_slice(), &[7]);
    }
}
