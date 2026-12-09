use flume::{Sender, TrySendError};
use std::{io, thread};

// macOS and Linux still shell out to their native notifier; Windows uses
// `nexus_process::silent_command` so completion toasts never open a console window.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "freebsd"))]
use std::process::Command;

const NOTIFICATION_QUEUE_CAPACITY: usize = 32;
const NEXUS_NOTIFICATION_TITLE: &str = "Nexus Terminal";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DesktopNotificationRequest {
    pub title: String,
    pub body: String,
    pub play_sound: bool,
}

impl DesktopNotificationRequest {
    #[must_use]
    pub fn terminal_completion(body: impl Into<String>) -> Self {
        Self {
            title: NEXUS_NOTIFICATION_TITLE.to_owned(),
            body: body.into(),
            play_sound: true,
        }
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) struct DesktopNotificationService {
    sender: Sender<DesktopNotificationRequest>,
}

impl Default for DesktopNotificationService {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopNotificationService {
    #[must_use]
    pub fn new() -> Self {
        let (sender, receiver) = flume::bounded(NOTIFICATION_QUEUE_CAPACITY);
        let spawn = thread::Builder::new()
            .name("nexus-desktop-notifications".to_owned())
            .spawn(move || {
                while let Ok(request) = receiver.recv() {
                    if let Err(error) = dispatch_platform_notification(&request) {
                        tracing::warn!(
                            target: "nexus::notifications",
                            %error,
                            "desktop notification delivery failed"
                        );
                    }
                }
            });
        if let Err(error) = spawn {
            tracing::warn!(
                target: "nexus::notifications",
                %error,
                "desktop notification worker is unavailable"
            );
        }
        Self { sender }
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn notify(&self, request: DesktopNotificationRequest) {
        match self.sender.try_send(request) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => tracing::warn!(
                target: "nexus::notifications",
                "desktop notification queue is full; dropping completion notification"
            ),
            Err(TrySendError::Disconnected(_)) => tracing::warn!(
                target: "nexus::notifications",
                "desktop notification worker is unavailable"
            ),
        }
    }
}

#[cfg(target_os = "macos")]
fn dispatch_platform_notification(request: &DesktopNotificationRequest) -> io::Result<()> {
    let title = applescript_string(&request.title);
    let body = applescript_string(&request.body);
    let mut script = format!("display notification \"{body}\" with title \"{title}\"");
    if request.play_sound {
        script.push_str(" sound name \"default\"");
    }
    let status = Command::new("/usr/bin/osascript")
        .args(["-e", script.as_str()])
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other(format!("osascript exited with status {status}")))
}

#[cfg(target_os = "macos")]
fn applescript_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\0' => {}
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\r' | '\n' => escaped.push(' '),
            other if other.is_control() => {}
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn dispatch_platform_notification(request: &DesktopNotificationRequest) -> io::Result<()> {
    let mut command = Command::new("notify-send");
    command
        .arg("--app-name=Nexus Terminal")
        .arg("--urgency=normal");
    if request.play_sound {
        command.arg("--hint=string:sound-name:complete");
    }
    let status = command.arg(&request.title).arg(&request.body).status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other(format!("notify-send exited with status {status}")))
}

#[cfg(target_os = "windows")]
fn dispatch_platform_notification(request: &DesktopNotificationRequest) -> io::Result<()> {
    const SCRIPT: &str = r#"& {
param([string]$title, [string]$body)
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null
$escapedTitle = [System.Security.SecurityElement]::Escape($title)
$escapedBody = [System.Security.SecurityElement]::Escape($body)
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$escapedTitle</text><text>$escapedBody</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Nexus Terminal').Show($toast)
}"#;
    // `silent_command`: the toast is raised by Windows PowerShell, a console program, and a
    // completion notification fires after *every* command. A plain `Command` would therefore open
    // a console window — a Windows Terminal window on a Windows 11 host — once per finished
    // command, which is exactly the "empty terminal windows keep appearing" defect.
    let status = nexus_process::silent_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .arg(&request.title)
        .arg(&request.body)
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other(format!("PowerShell toast exited with status {status}")))
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd",
    target_os = "windows"
)))]
fn dispatch_platform_notification(_request: &DesktopNotificationRequest) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "desktop notifications are unsupported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn applescript_string_never_leaves_user_text_as_source_code() {
        assert_eq!(applescript_string("a\\b\"c\nnext\0"), "a\\\\b\\\"c next");
    }

    #[test]
    fn completion_notifications_default_to_sound_without_command_text() {
        let request =
            DesktopNotificationRequest::terminal_completion("Command completed successfully");
        assert_eq!(request.title, NEXUS_NOTIFICATION_TITLE);
        assert_eq!(request.body, "Command completed successfully");
        assert!(request.play_sound);
    }
}
