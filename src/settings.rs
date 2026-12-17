use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AutoCopyFormat {
    Off,
    #[default]
    DataUri,
    RawBase64,
    /// The SSH option: an `scp` command that copies the saved PNG to `Settings::scp_target`.
    /// Settings saved by older versions with the base64 `ssh-snippet` load as this.
    #[serde(alias = "ssh-snippet")]
    Scp,
}

impl AutoCopyFormat {
    /// The formats listed as plain menu items. SSH (`Scp`) gets its own submenu of hosts.
    pub const ALL: [AutoCopyFormat; 3] = [
        AutoCopyFormat::Off,
        AutoCopyFormat::DataUri,
        AutoCopyFormat::RawBase64,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            AutoCopyFormat::Off => "nothing",
            AutoCopyFormat::DataUri => "data URI",
            AutoCopyFormat::RawBase64 => "raw base64",
            AutoCopyFormat::Scp => "ssh (scp)",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            AutoCopyFormat::Off => "Off (keep screenshot on clipboard)",
            AutoCopyFormat::DataUri => "Data URI",
            AutoCopyFormat::RawBase64 => "Raw base64",
            AutoCopyFormat::Scp => "SSH (scp to host)",
        }
    }

    pub fn display_format(self) -> AutoCopyFormat {
        if self == AutoCopyFormat::Off {
            AutoCopyFormat::DataUri
        } else {
            self
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    #[serde(default)]
    pub auto_copy_format: AutoCopyFormat,
    /// The `Host` alias from ~/.ssh/config that SCP commands copy to.
    #[serde(default)]
    pub scp_target: Option<String>,
    /// Set once the user agrees to let the app read ~/.ssh/config.
    #[serde(default)]
    pub ssh_config_allowed: bool,
    /// With the SSH option: upload the file itself and copy its remote path, instead of
    /// copying an scp command.
    #[serde(default)]
    pub ssh_upload: bool,
    /// The remote folder uploads go to. `None` means `/tmp/image64`.
    #[serde(default)]
    pub remote_dir: Option<String>,
    /// Only react to images from screenshot tools, not images copied from other programs.
    #[serde(default = "default_true")]
    pub screenshots_only: bool,
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_copy_format: AutoCopyFormat::DataUri,
            scp_target: None,
            ssh_config_allowed: false,
            ssh_upload: false,
            remote_dir: None,
            screenshots_only: true,
        }
    }
}


impl Settings {
    /// The SCP target, if the SCP format can be used at all.
    pub fn scp_target(&self) -> Option<&str> {
        self.scp_target.as_deref().filter(|t| !t.is_empty())
    }

    /// The remote folder uploads go to.
    pub fn remote_dir(&self) -> String {
        crate::upload::normalize_dir(self.remote_dir.as_deref().unwrap_or(""))
    }

    /// Whether every new screenshot is uploaded to the SSH host right now.
    pub fn auto_uploading(&self) -> bool {
        self.ssh_upload
            && self.auto_copy_format == AutoCopyFormat::Scp
            && self.scp_target().is_some()
    }

    /// Text for the tray icon's hover tip, which says when auto upload is on.
    pub fn tray_tip(&self) -> String {
        match self.scp_target() {
            Some(target) if self.auto_uploading() => {
                format!("Image64 – auto upload ON → {target}:{}", self.remote_dir())
            }
            _ => "Image64 – screenshots to base64".to_string(),
        }
    }

    /// Label for the auto-copy button, e.g. `scp → devbox`.
    pub fn auto_copy_label(&self) -> String {
        match (self.auto_copy_format, self.scp_target()) {
            (AutoCopyFormat::Scp, Some(target)) if self.ssh_upload => {
                format!("auto upload → {target}:{}", self.remote_dir())
            }
            (AutoCopyFormat::Scp, Some(target)) => format!("scp → {target}"),
            (format, _) => format.short_label().to_string(),
        }
    }

    fn path() -> PathBuf {
        crate::app_data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }
}
