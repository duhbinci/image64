use crate::settings::AutoCopyFormat;
use crate::ssh_config;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const MAX_ITEMS: usize = 50;

pub struct Entry {
    pub path: PathBuf,
    pub created: DateTime<Local>,
    pub width: u32,
    pub height: u32,
    pub png_bytes: u64,
    preview_b64: String,
}

impl Entry {
    fn load(path: PathBuf) -> Option<Self> {
        let meta = fs::metadata(&path).ok()?;
        let (width, height) = image::image_dimensions(&path).ok()?;

        let mut prefix = [0u8; 96];
        let read = {
            use std::io::Read;
            let mut file = fs::File::open(&path).ok()?;
            file.read(&mut prefix).ok()?
        };

        let created = Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| NaiveDateTime::parse_from_str(s, "%Y%m%d-%H%M%S-%3f").ok())
            .and_then(|naive| Local.from_local_datetime(&naive).single())
            .or_else(|| meta.modified().ok().map(DateTime::<Local>::from))
            .unwrap_or_else(Local::now);

        Some(Self {
            path,
            created,
            width,
            height,
            png_bytes: meta.len(),
            preview_b64: STANDARD.encode(&prefix[..read]),
        })
    }

    pub fn preview_text(&self, format: AutoCopyFormat, scp_target: Option<&str>) -> String {
        match format.display_format() {
            AutoCopyFormat::RawBase64 => format!("{}…", self.preview_b64),
            AutoCopyFormat::SshSnippet => {
                format!("base64 -d > screenshot.png <<'EOF'\n{}…", self.preview_b64)
            }
            AutoCopyFormat::Scp => match scp_target {
                Some(host) => ssh_config::scp_command(&self.path, host),
                None => "Pick an SCP target from the Auto-copy menu".to_string(),
            },
            _ => format!("data:image/png;base64,{}…", self.preview_b64),
        }
    }

    /// The text to copy. The SCP format needs `scp_target`; without one this fails.
    pub fn full_text(&self, format: AutoCopyFormat, scp_target: Option<&str>) -> io::Result<String> {
        if format == AutoCopyFormat::Scp {
            let host = scp_target.ok_or_else(|| io::Error::other("no SCP target"))?;
            if !self.path.is_file() {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            return Ok(ssh_config::scp_command(&self.path, host));
        }
        let png = fs::read(&self.path)?;
        Ok(format_text(format, &png))
    }
}

pub enum AddOutcome {
    Added,
    Duplicate,
}

pub struct HistoryStore {
    pub folder: PathBuf,
    pub entries: Vec<Entry>,
    last_hash: Option<[u8; 32]>,
}

impl HistoryStore {
    pub fn load() -> Self {
        let folder = crate::app_data_dir().join("history");
        let _ = fs::create_dir_all(&folder);

        let mut files: Vec<PathBuf> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
            .collect();

        files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));

        let mut entries = Vec::new();
        for path in files.into_iter().take(MAX_ITEMS) {
            if let Some(entry) = Entry::load(path) {
                entries.push(entry);
            }
        }

        // Remove leftovers older than the retained window.
        let mut all: Vec<PathBuf> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
            .collect();
        all.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
        for path in all.into_iter().skip(MAX_ITEMS) {
            let _ = fs::remove_file(path);
        }

        let last_hash = entries.first().and_then(|e| hash_file(&e.path).ok());

        Self {
            folder,
            entries,
            last_hash,
        }
    }

    pub fn add(&mut self, png: &[u8]) -> io::Result<AddOutcome> {
        let hash: [u8; 32] = Sha256::digest(png).into();
        if self.last_hash == Some(hash) {
            return Ok(AddOutcome::Duplicate);
        }

        let now = Local::now();
        let base = now.format("%Y%m%d-%H%M%S-%3f").to_string();
        let mut path = self.folder.join(format!("{base}.png"));
        let mut suffix = 1;
        while path.exists() {
            path = self.folder.join(format!("{base}-{suffix}.png"));
            suffix += 1;
        }

        fs::write(&path, png)?;
        if let Some(entry) = Entry::load(path) {
            self.entries.insert(0, entry);
        }
        self.last_hash = Some(hash);

        while self.entries.len() > MAX_ITEMS {
            if let Some(old) = self.entries.pop() {
                let _ = fs::remove_file(old.path);
            }
        }

        Ok(AddOutcome::Added)
    }

    pub fn remove(&mut self, path: &Path) {
        // Forget the newest hash when the newest screenshot goes, so taking the same
        // screenshot again saves it again instead of counting as a duplicate.
        if self.entries.first().is_some_and(|e| e.path == path) {
            self.last_hash = None;
        }
        self.entries.retain(|e| e.path != path);
        let _ = fs::remove_file(path);
    }

    pub fn clear(&mut self) {
        for entry in self.entries.drain(..) {
            let _ = fs::remove_file(entry.path);
        }
        self.last_hash = None;
    }
}

fn hash_file(path: &Path) -> io::Result<[u8; 32]> {
    let bytes = fs::read(path)?;
    Ok(Sha256::digest(&bytes).into())
}

/// Formats that are built from the PNG bytes. `Scp` is built from the saved file's path instead
/// (see `Entry::full_text`), so here it falls back to a data URI.
pub fn format_text(format: AutoCopyFormat, png: &[u8]) -> String {
    let raw = STANDARD.encode(png);
    match format {
        AutoCopyFormat::Off | AutoCopyFormat::DataUri | AutoCopyFormat::Scp => {
            format!("data:image/png;base64,{raw}")
        }
        AutoCopyFormat::RawBase64 => raw,
        AutoCopyFormat::SshSnippet => ssh_snippet(&raw),
    }
}

fn ssh_snippet(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + raw.len() / 76 + 48);
    out.push_str("base64 -d > screenshot.png <<'EOF'\n");
    for chunk in raw.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out.push_str("EOF\n");
    out
}

pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, image::ImageError> {
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
    let mut out = Vec::new();
    PngEncoder::new(&mut out).write_image(rgba, width, height, ExtendedColorType::Rgba8)?;
    Ok(out)
}
