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
    SshSnippet,
}

impl AutoCopyFormat {
    pub const ALL: [AutoCopyFormat; 4] = [
        AutoCopyFormat::Off,
        AutoCopyFormat::DataUri,
        AutoCopyFormat::RawBase64,
        AutoCopyFormat::SshSnippet,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            AutoCopyFormat::Off => "nothing",
            AutoCopyFormat::DataUri => "data URI",
            AutoCopyFormat::RawBase64 => "raw base64",
            AutoCopyFormat::SshSnippet => "ssh snippet",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            AutoCopyFormat::Off => "Off (keep screenshot on clipboard)",
            AutoCopyFormat::DataUri => "Data URI",
            AutoCopyFormat::RawBase64 => "Raw base64",
            AutoCopyFormat::SshSnippet => "SSH snippet",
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_copy_format: AutoCopyFormat::DataUri,
        }
    }
}

impl Settings {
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
