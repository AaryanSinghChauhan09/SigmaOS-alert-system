#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-alert-system: desktop notifications via `notify-send`.
//!
//! Sends real freedesktop notifications through the system's
//! notification daemon (`notify-send`, `SIGMAOS_NOTIFY_SEND`
//! overridable). Urgency levels map to the spec's low/normal/
//! critical; critical alerts never auto-expire by default.
//! Fail-fast on backend errors — no fake delivery.

use std::fmt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[derive(Debug)]
pub enum AlertError {
    BackendNotFound,
    BackendFailed { stderr: String },
    InvalidTitle,
    InvalidUrgency,
}

impl fmt::Display for AlertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendNotFound => write!(f, "notify-send not found"),
            Self::BackendFailed { stderr } => {
                write!(f, "notify-send failed: {}", stderr.trim())
            }
            Self::InvalidTitle => write!(f, "title must not be empty"),
            Self::InvalidUrgency => write!(f, "invalid urgency"),
        }
    }
}

impl std::error::Error for AlertError {}

/// Notification urgency per the freedesktop spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

impl Urgency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::Critical => "critical",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "normal" => Some(Self::Normal),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
}

/// A desktop notification.
#[derive(Debug, Clone)]
pub struct Alert {
    pub title: String,
    pub body: String,
    pub urgency: Urgency,
    /// App name shown as the sender.
    pub app_name: Option<String>,
    /// Icon name or path.
    pub icon: Option<String>,
    /// Auto-expire timeout; None = daemon default (critical → never).
    pub expire: Option<Duration>,
    /// Hint pairs forwarded as `--hint` (key=value).
    pub hints: Vec<(String, String)>,
}

impl Alert {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            urgency: Urgency::Normal,
            app_name: None,
            icon: None,
            expire: None,
            hints: Vec::new(),
        }
    }

    /// Validate before sending; fail fast on bad input.
    pub fn validate(&self) -> Result<(), AlertError> {
        if self.title.trim().is_empty() {
            return Err(AlertError::InvalidTitle);
        }
        Ok(())
    }
}

/// Notification sender backed by `notify-send`.
pub struct AlertSystem {
    bin: PathBuf,
}

impl AlertSystem {
    /// `$SIGMAOS_NOTIFY_SEND` override, else `notify-send` on PATH.
    pub fn new() -> Self {
        let bin = std::env::var_os("SIGMAOS_NOTIFY_SEND")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("notify-send"));
        Self { bin }
    }

    /// Build the argv for an alert (pure; testable).
    pub fn argv(&self, alert: &Alert) -> Vec<String> {
        let mut argv = vec![self.bin.to_string_lossy().into_owned()];
        if let Some(app) = &alert.app_name {
            argv.push("--app-name".into());
            argv.push(app.clone());
        }
        argv.push("--urgency".into());
        argv.push(alert.urgency.as_str().into());
        if let Some(icon) = &alert.icon {
            argv.push("--icon".into());
            argv.push(icon.clone());
        }
        match alert.expire {
            Some(d) => {
                argv.push("--expire-time".into());
                argv.push(d.as_millis().to_string());
            }
            // Critical notifications persist until dismissed.
            None if alert.urgency == Urgency::Critical => {
                argv.push("--expire-time".into());
                argv.push("0".into());
            }
            None => {}
        }
        for (k, v) in &alert.hints {
            argv.push("--hint".into());
            argv.push(format!("{k}={v}"));
        }
        argv.push(alert.title.clone());
        argv.push(alert.body.clone());
        argv
    }

    /// Deliver a notification; returns the child's exit status.
    pub fn send(&self, alert: &Alert) -> Result<(), AlertError> {
        alert.validate()?;
        let argv = self.argv(alert);
        let out = Command::new(&argv[0])
            .args(&argv[1..])
            .output()
            .map_err(|_| AlertError::BackendNotFound)?;
        if !out.status.success() {
            return Err(AlertError::BackendFailed {
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(())
    }
}

impl Default for AlertSystem {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;

    // Tests mutate process env vars; serialize them.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_urgency_parse() {
        assert_eq!(Urgency::parse("low"), Some(Urgency::Low));
        assert_eq!(Urgency::parse("CRITICAL"), Some(Urgency::Critical));
        assert_eq!(Urgency::parse("bogus"), None);
    }

    #[test]
    fn test_argv_basic() {
        let s = AlertSystem::new();
        let a = Alert::new("Title", "Body");
        let argv = s.argv(&a);
        assert!(argv.contains(&"--urgency".to_string()));
        assert!(argv.contains(&"normal".to_string()));
        assert_eq!(argv.last().unwrap(), "Body");
        assert_eq!(argv[argv.len() - 2], "Title");
    }

    #[test]
    fn test_argv_critical_never_expires() {
        let s = AlertSystem::new();
        let mut a = Alert::new("T", "B");
        a.urgency = Urgency::Critical;
        let argv = s.argv(&a);
        let pos = argv.iter().position(|x| x == "--expire-time").unwrap();
        assert_eq!(argv[pos + 1], "0");
    }

    #[test]
    fn test_argv_full_options() {
        let s = AlertSystem::new();
        let mut a = Alert::new("T", "B");
        a.urgency = Urgency::Low;
        a.app_name = Some("SigmaOS".into());
        a.icon = Some("dialog-warning".into());
        a.expire = Some(Duration::from_secs(5));
        a.hints = vec![("desktop-entry".into(), "sigmaos".into())];
        let argv = s.argv(&a);
        for needle in [
            "--app-name",
            "SigmaOS",
            "--icon",
            "dialog-warning",
            "--expire-time",
            "5000",
            "--hint",
            "desktop-entry=sigmaos",
        ] {
            assert!(argv.iter().any(|x| x == needle), "missing {needle}");
        }
    }

    #[test]
    fn test_empty_title_rejected() {
        let s = AlertSystem::new();
        let a = Alert::new("   ", "B");
        assert!(matches!(s.send(&a), Err(AlertError::InvalidTitle)));
    }

    #[test]
    fn test_send_via_stub() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Point at /bin/true — send succeeds without a real daemon.
        std::env::set_var("SIGMAOS_NOTIFY_SEND", "/bin/true");
        let s = AlertSystem::new();
        assert!(s.send(&Alert::new("T", "B")).is_ok());
        std::env::remove_var("SIGMAOS_NOTIFY_SEND");
    }

    #[test]
    fn test_send_failure_surfaces() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SIGMAOS_NOTIFY_SEND", "/bin/false");
        let s = AlertSystem::new();
        assert!(matches!(
            s.send(&Alert::new("T", "B")),
            Err(AlertError::BackendFailed { .. })
        ));
        std::env::remove_var("SIGMAOS_NOTIFY_SEND");
    }
}
