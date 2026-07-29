use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("unable to determine the Nexus Terminal configuration directory")]
    NoProjectDirectory,
    #[error("failed to read configuration: {0}")]
    Read(#[from] io::Error),
    #[error("failed to parse configuration: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("failed to serialize configuration: {0}")]
    Serialize(#[from] toml::ser::Error),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub shell: ShellConfig,
    pub terminal: TerminalConfig,
    pub appearance: AppearanceConfig,
    pub history: HistoryConfig,
    pub security: SecurityConfig,
    pub blocks: BlockUiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            shell: ShellConfig::default(),
            terminal: TerminalConfig::default(),
            appearance: AppearanceConfig::default(),
            history: HistoryConfig::default(),
            security: SecurityConfig::default(),
            blocks: BlockUiConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    pub executable: Option<PathBuf>,
    pub args: Vec<String>,
    pub login: bool,
    pub initial_cwd: Option<PathBuf>,
    pub integration_enabled: bool,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            executable: None,
            args: Vec::new(),
            login: true,
            initial_cwd: None,
            integration_enabled: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub scrollback_lines: usize,
    pub cursor_blink: bool,
    pub cursor_style: CursorStyle,
    pub term: String,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font_family: "SF Mono".to_owned(),
            font_size: 14.0,
            line_height: 1.22,
            scrollback_lines: 100_000,
            cursor_blink: true,
            cursor_style: CursorStyle::Beam,
            term: "xterm-256color".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: String,
    pub sync_with_os: bool,
    pub window_opacity: f32,
    pub window_blur_radius: f32,
    pub show_in_dock: bool,
    pub zoom: f32,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: "nexus-eva-dim".to_owned(),
            sync_with_os: false,
            window_opacity: 1.0,
            window_blur_radius: 1.0,
            show_in_dock: true,
            zoom: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryConfig {
    pub persist_commands: bool,
    pub persist_output: bool,
    pub max_commands: usize,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            persist_commands: true,
            persist_output: false,
            max_commands: 50_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub osc52: Osc52Policy,
    pub allow_file_links: bool,
    pub redact_environment_in_logs: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            osc52: Osc52Policy::Ask,
            allow_file_links: true,
            redact_environment_in_logs: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Osc52Policy {
    Deny,
    Ask,
    Allow,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockUiConfig {
    pub compact: bool,
    pub show_cwd: bool,
    pub show_duration: bool,
    pub max_live_lines: usize,
}

impl Default for BlockUiConfig {
    fn default() -> Self {
        Self {
            compact: true,
            show_cwd: true,
            show_duration: true,
            max_live_lines: 20_000,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Result<PathBuf, ConfigError> {
        let dirs = ProjectDirs::from("dev", "nexus", "NexusTerminal")
            .ok_or(ConfigError::NoProjectDirectory)?;
        Ok(dirs.config_dir().join("config.toml"))
    }

    pub fn load_or_default() -> Result<Self, ConfigError> {
        let path = Self::config_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::load_from(path)
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let content = fs::read_to_string(path)?;
        Ok(toml::from_str(&content)?)
    }

    pub fn save(&self) -> Result<PathBuf, ConfigError> {
        let path = Self::config_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, toml::to_string_pretty(self)?)?;
        fs::rename(temp, &path)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn round_trip_default_config() {
        let value = AppConfig::default();
        let encoded = toml::to_string(&value).expect("serialize");
        let decoded: AppConfig = toml::from_str(&encoded).expect("parse");
        assert_eq!(decoded.terminal.term, "xterm-256color");
        assert_eq!(decoded.blocks.max_live_lines, 20_000);
    }
}
