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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_copy_format: AutoCopyFormat::DataUri,
            scp_target: None,
            ssh_config_allowed: false,
        }
    }
}


impl Settings {
    /// The SCP target, if the SCP format can be used at all.
    pub fn scp_target(&self) -> Option<&str> {
        self.scp_target.as_deref().filter(|t| !t.is_empty())
    }

    /// Label for the auto-copy button, e.g. `scp → devbox`.
    pub fn auto_copy_label(&self) -> String {
        match (self.auto_copy_format, self.scp_target()) {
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
