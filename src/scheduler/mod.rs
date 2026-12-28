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
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxSystemdBackend)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(MacLaunchdBackend)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Box::new(UnsupportedBackend)
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub struct UnsupportedBackend;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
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

#[cfg(target_os = "linux")]
pub struct LinuxSystemdBackend;

#[cfg(target_os = "linux")]
impl LinuxSystemdBackend {
    fn unit_dir() -> Result<std::path::PathBuf, String> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Ok(std::path::PathBuf::from(xdg).join("systemd").join("user"));
        }
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "HOME is not set".to_string())?;
        Ok(home.join(".config").join("systemd").join("user"))
    }

    fn service_name(id: u64) -> String {
        format!("{TASK_PREFIX}{id}.service")
    }

    fn timer_name(id: u64) -> String {
        format!("{TASK_PREFIX}{id}.timer")
    }

    fn run_systemctl(args: &[&str]) -> Result<std::process::Output, String> {
        std::process::Command::new("systemctl")
            .arg("--user")
            .args(args)
            .output()
            .map_err(|e| format!("could not run systemctl: {e}"))
    }

    fn reload() -> Result<(), String> {
        let out = Self::run_systemctl(&["daemon-reload"])?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "systemctl --user daemon-reload failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }
}

#[cfg(target_os = "linux")]
impl ScheduleBackend for LinuxSystemdBackend {
    fn name(&self) -> &'static str {
        "systemd user timer"
    }

    fn available(&self) -> Result<(), String> {
        let out = Self::run_systemctl(&["show-environment"])?;
        if out.status.success() {
            Self::unit_dir().map(|_| ())
        } else {
            Err(format!(
                "systemd user manager is not available: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    fn register(&self, timer: &Timer, executable: &Path) -> AppResult<()> {
        use chrono::Local;
        let dir = Self::unit_dir().map_err(|e| AppError::runtime("scheduler_unavailable", e))?;
        std::fs::create_dir_all(&dir).map_err(|e| {
            AppError::runtime(
                "scheduler_error",
                format!("could not create {}: {e}", dir.display()),
            )
        })?;
        let when = timer
            .next_at
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S");
        let exe_str = executable.to_string_lossy();
        let exe = if exe_str.chars().any(|c| c.is_whitespace()) {
            format!("\"{exe_str}\"")
        } else {
            exe_str.to_string()
        };
        let service = format!(
            "[Unit]\nDescription=token-trigger timer {id}\n\n[Service]\nType=oneshot\nExecStart={exe} s fire {id}\n",
            id = timer.id
        );
        let unit = format!(
            "[Unit]\nDescription=token-trigger timer {id}\n\n[Timer]\nOnCalendar={when}\nAccuracySec=1s\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
            id = timer.id
        );
        std::fs::write(dir.join(Self::service_name(timer.id)), service)
            .and_then(|_| std::fs::write(dir.join(Self::timer_name(timer.id)), unit))
            .map_err(|e| {
                AppError::runtime(
                    "scheduler_error",
                    format!("could not write unit files: {e}"),
                )
            })?;
        Self::reload().map_err(|e| AppError::runtime("scheduler_error", e))?;
        let timer_unit = Self::timer_name(timer.id);
        let out = Self::run_systemctl(&["enable", "--now", &timer_unit])
            .map_err(|e| AppError::runtime("scheduler_error", e))?;
        if !out.status.success() {
            return Err(AppError::runtime(
                "scheduler_error",
                format!(
                    "systemctl --user enable --now {timer_unit} failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            ));
        }
        Ok(())
    }

    fn unregister(&self, id: u64) -> AppResult<()> {
        let dir = Self::unit_dir().map_err(|e| AppError::runtime("scheduler_unavailable", e))?;
        let timer_unit = Self::timer_name(id);
        let _ = Self::run_systemctl(&["disable", "--now", &timer_unit]);
        let _ = std::fs::remove_file(dir.join(Self::timer_name(id)));
        let _ = std::fs::remove_file(dir.join(Self::service_name(id)));
        let _ = Self::reload();
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub struct MacLaunchdBackend;

#[cfg(target_os = "macos")]
impl MacLaunchdBackend {
    fn label(id: u64) -> String {
        format!("dev.token-trigger.timer.{id}")
    }

    fn agent_path(id: u64) -> Result<std::path::PathBuf, String> {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "HOME is not set".to_string())?;
        Ok(home
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{}.plist", Self::label(id))))
    }

    fn uid() -> String {
        std::process::Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|| "501".into())
    }

    fn bootout(id: u64) {
        let domain = format!("gui/{}/{}", Self::uid(), Self::label(id));
        let _ = std::process::Command::new("launchctl")
            .args(["bootout", &domain])
            .output();
    }
}

#[cfg(target_os = "macos")]
impl ScheduleBackend for MacLaunchdBackend {
    fn name(&self) -> &'static str {
        "launchd LaunchAgent"
    }

    fn available(&self) -> Result<(), String> {
        let out = std::process::Command::new("launchctl")
            .arg("list")
            .output()
            .map_err(|e| format!("launchctl is not available: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err("launchctl list failed".into())
        }
    }

    fn register(&self, timer: &Timer, executable: &Path) -> AppResult<()> {
        use chrono::{Datelike, Local, Timelike};
        let plist_path = Self::agent_path(timer.id)
            .map_err(|e| AppError::runtime("scheduler_unavailable", e))?;
        if let Some(parent) = plist_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AppError::runtime(
                    "scheduler_error",
                    format!("could not create {}: {e}", parent.display()),
                )
            })?;
        }
        let local = timer.next_at.with_timezone(&Local);
        let exe = xml_escape_mac(&executable.to_string_lossy());
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{label}</string>\n  <key>ProgramArguments</key>\n  <array><string>{exe}</string><string>s</string><string>fire</string><string>{id}</string></array>\n  <key>StartCalendarInterval</key>\n  <dict>\n    <key>Month</key><integer>{month}</integer>\n    <key>Day</key><integer>{day}</integer>\n    <key>Hour</key><integer>{hour}</integer>\n    <key>Minute</key><integer>{minute}</integer>\n  </dict>\n  <key>RunAtLoad</key><false/>\n</dict>\n</plist>\n",
            label = Self::label(timer.id),
            id = timer.id,
            month = local.month(),
            day = local.day(),
            hour = local.hour(),
            minute = local.minute(),
        );
        std::fs::write(&plist_path, plist).map_err(|e| {
            AppError::runtime(
                "scheduler_error",
                format!("could not write {}: {e}", plist_path.display()),
            )
        })?;
        Self::bootout(timer.id);
        let out = std::process::Command::new("launchctl")
            .args([
                "bootstrap",
                &format!("gui/{}", Self::uid()),
                &plist_path.to_string_lossy(),
            ])
            .output()
            .map_err(|e| {
                AppError::runtime("scheduler_error", format!("could not run launchctl: {e}"))
            })?;
        if !out.status.success() {
            return Err(AppError::runtime(
                "scheduler_error",
                format!(
                    "launchctl bootstrap failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            ));
        }
        Ok(())
    }

    fn unregister(&self, id: u64) -> AppResult<()> {
        Self::bootout(id);
        if let Ok(path) = Self::agent_path(id) {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn xml_escape_mac(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
