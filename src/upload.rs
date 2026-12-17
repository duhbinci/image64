//! Uploading a screenshot straight to an SSH host. One `ssh` connection creates the
//! remote folder if it's missing and writes the file from stdin, so the user signs in
//! (or their key is used) once per upload.

use std::path::Path;

pub const DEFAULT_REMOTE_DIR: &str = "/tmp/image64";

/// The remote folder as the user typed it, cleaned up: trailing slashes go, and an
/// empty value means the default.
pub fn normalize_dir(dir: &str) -> String {
    let dir = dir.trim();
    if dir.is_empty() {
        return DEFAULT_REMOTE_DIR.to_string();
    }
    let trimmed = dir.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// The full remote path of the uploaded file, as copied to the clipboard.
pub fn remote_path(dir: &str, file_name: &str) -> String {
    let dir = normalize_dir(dir);
    let name = crate::ssh_config::remote_name(file_name);
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Single-quotes `s` for a POSIX shell.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A folder for the remote shell. A leading `~` stays unquoted so it still means the
/// remote home folder.
fn sh_dir(dir: &str) -> String {
    let dir = normalize_dir(dir);
    if dir == "~" {
        "~".to_string()
    } else if let Some(rest) = dir.strip_prefix("~/") {
        format!("~/{}", sh_quote(rest))
    } else {
        sh_quote(&dir)
    }
}

/// The command the remote shell runs: make the folder, then write stdin to the file.
pub fn remote_command(dir: &str, file_name: &str) -> String {
    let dir = sh_dir(dir);
    let name = sh_quote(&crate::ssh_config::remote_name(file_name));
    format!("mkdir -p {dir} && cat > {dir}/{name}")
}

pub struct UploadResult {
    pub host: String,
    pub remote_path: String,
    pub error: Option<String>,
}

/// Uploads `local` to `host` on a worker thread and posts `done_msg` to `hwnd` with a
/// boxed `UploadResult` in LPARAM. The receiver takes it back with `take_result`.
#[cfg(windows)]
pub fn start(
    hwnd: windows::Win32::Foundation::HWND,
    done_msg: u32,
    host: &str,
    local: &Path,
    dir: &str,
) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    let hwnd_raw = hwnd.0 as isize;
    let host = host.to_string();
    let local = local.to_path_buf();
    let dir = dir.to_string();
    std::thread::spawn(move || {
        let file_name = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "screenshot.png".to_string());
        let result = UploadResult {
            remote_path: remote_path(&dir, &file_name),
            error: run_ssh(&host, &local, &remote_command(&dir, &file_name)).err(),
            host,
        };
        let ptr = Box::into_raw(Box::new(result));
        let posted = unsafe {
            PostMessageW(
                Some(HWND(hwnd_raw as _)),
                done_msg,
                WPARAM(0),
                LPARAM(ptr as isize),
            )
        };
        if posted.is_err() {
            drop(unsafe { Box::from_raw(ptr) });
        }
    });
}

/// Takes back the result `start` posted.
///
/// # Safety
/// `lparam` must come from the message `start` posted, and be taken only once.
pub unsafe fn take_result(lparam: isize) -> UploadResult {
    *unsafe { Box::from_raw(lparam as *mut UploadResult) }
}

#[cfg(windows)]
fn run_ssh(host: &str, local: &Path, command: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let file = std::fs::File::open(local).map_err(|e| format!("Can't read the screenshot: {e}"))?;
    let output = Command::new("ssh")
        // Never wait for a password or a host-key question nobody can answer.
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "--",
            host,
            command,
        ])
        .stdin(Stdio::from(file))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Can't find ssh. Install Windows' OpenSSH Client.".to_string()
            } else {
                format!("Can't start ssh: {e}")
            }
        })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let last = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let mut message = if last.is_empty() {
        format!(
            "ssh exited with code {}",
            output.status.code().unwrap_or(-1)
        )
    } else {
        last.chars().take(180).collect()
    };
    if last.contains("Permission denied") {
        message.push_str(" (uploads need key-based sign-in)");
    }
    Err(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_folders() {
        assert_eq!(normalize_dir(""), "/tmp/image64");
        assert_eq!(normalize_dir("  /tmp/image64/ "), "/tmp/image64");
        assert_eq!(normalize_dir("/"), "/");
    }

    #[test]
    fn builds_remote_paths() {
        assert_eq!(
            remote_path("/tmp/image64/", "20261217-133046-859.png"),
            "/tmp/image64/screenshot-20261217-133046-859.png"
        );
        assert_eq!(remote_path("/", "a.png"), "/screenshot-a.png");
    }

    #[test]
    fn quotes_the_remote_command() {
        assert_eq!(
            remote_command("/tmp/image64", "a.png"),
            "mkdir -p '/tmp/image64' && cat > '/tmp/image64'/'screenshot-a.png'"
        );
        assert_eq!(
            remote_command("~/shots dir", "a.png"),
            "mkdir -p ~/'shots dir' && cat > ~/'shots dir'/'screenshot-a.png'"
        );
        assert_eq!(
            remote_command("/tmp/it's", "a.png"),
            r"mkdir -p '/tmp/it'\''s' && cat > '/tmp/it'\''s'/'screenshot-a.png'"
        );
    }
}
