use crate::clipboard;
use crate::history::{AddOutcome, HistoryStore, format_text};
use crate::settings::{AutoCopyFormat, Settings};
use crate::ssh_config::{self, SshHost};
use crate::tray::{self, ScpMenuState, SshMenu, Tray};
use crate::upload;
use crate::ui::{self, HistoryUi, UiFonts};
use crate::win;
use arboard::Clipboard;
use std::path::Path;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, HICON, IDC_ARROW, IDYES, KillTimer, LoadCursorW,
    MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SetTimer, WM_APP, WM_CLIPBOARDUPDATE, WM_COMMAND,
    WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{Result, w};

pub const WM_REFRESH_HISTORY: u32 = WM_APP + 2;
/// A finished upload; LPARAM holds the boxed `upload::UploadResult`.
const WM_UPLOAD_DONE: u32 = WM_APP + 3;
const TIMER_CAPTURE: usize = 1;
const CLASS_NAME: windows::core::PCWSTR = w!("Image64TrayMessage");

pub struct App {
    #[allow(dead_code)]
    pub hwnd: HWND,
    pub hinst: HINSTANCE,
    pub icon: HICON,
    pub settings: Settings,
    pub history: HistoryStore,
    pub clipboard: Option<Clipboard>,
    pub tray: Tray,
    pub history_hwnd: HWND,
    pub paused: bool,
    pub dpi: u32,
    pub ui: HistoryUi,
    pub fonts: UiFonts,
    /// The SSH hosts the last menu was built from; menu ids index into this.
    pub ssh_hosts: Vec<SshHost>,
}

impl App {
    pub fn new() -> Result<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            let icon = win::app_icon();
            let dpi = GetDpiForSystem();

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(message_wndproc),
                hInstance: HINSTANCE(hinst.0),
                hIcon: icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS_NAME,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS_NAME,
                w!("Image64 Tray"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(HINSTANCE(hinst.0)),
                None,
            )?;

            let _ = AddClipboardFormatListener(hwnd);
            let mut tray = Tray::new(hwnd, win::small_icon());
            crate::autostart::refresh_path();
            let settings = Settings::load();
            tray.set_tip(&settings.tray_tip());
            let history = HistoryStore::load();
            let fonts = UiFonts::new(dpi);

            Ok(Self {
                hwnd,
                hinst: HINSTANCE(hinst.0),
                icon,
                settings,
                history,
                clipboard: Clipboard::new().ok(),
                tray,
                history_hwnd: HWND::default(),
                paused: false,
                dpi,
                ui: HistoryUi::default(),
                fonts,
                ssh_hosts: Vec::new(),
            })
        }
    }

    pub fn capture_clipboard(&mut self) {
        if self.paused {
            return;
        }

        let Some(image) = clipboard::read_image(&mut self.clipboard) else {
            return;
        };

        // An image copied from a browser or viewer isn't a screenshot: leave it alone.
        if self.settings.screenshots_only
            && let clipboard::ImageSource::Copied(exe) =
                clipboard::classify_owner(clipboard::owner_exe())
        {
            let from = exe.map(|e| format!(" from {e}")).unwrap_or_default();
            self.ui.status = format!(
                "Ignored an image copied{from}. Untick \"Screenshots only\" in the tray menu to keep those too."
            );
            self.invalidate_history();
            return;
        }

        let outcome = self.history.add(&image.png);
        let format = self.settings.auto_copy_format;
        let mut copied = false;

        // Uploading copies the remote path once the upload is done, not now.
        let uploading = format == AutoCopyFormat::Scp && self.settings.ssh_upload;
        let mut upload_started = false;

        // The SCP command points at the saved PNG, so it needs the file and a target.
        let text = match format {
            AutoCopyFormat::Off => None,
            AutoCopyFormat::Scp => match (self.settings.scp_target(), self.history.entries.first()) {
                (Some(host), Some(entry)) if outcome.is_ok() && uploading => {
                    upload::start(
                        self.hwnd,
                        WM_UPLOAD_DONE,
                        host,
                        &entry.path,
                        &self.settings.remote_dir(),
                    );
                    upload_started = true;
                    None
                }
                (Some(host), Some(entry)) if outcome.is_ok() => {
                    Some(ssh_config::scp_command(&entry.path, host))
                }
                _ => None,
            },
            _ => Some(format_text(format, &image.png)),
        };
        if let Some(text) = &text {
            copied = clipboard::set_text(&mut self.clipboard, text);
        }

        let kb = ((image.png.len() + 2) / 3 * 4) / 1024;
        let copy_note = if format == AutoCopyFormat::Off {
            String::new()
        } else if upload_started {
            format!(
                " Uploading to {}:{}…",
                self.settings.scp_target().unwrap_or_default(),
                self.settings.remote_dir()
            )
        } else if text.is_none() {
            " Pick an SSH host from the tray menu to copy an scp command.".to_string()
        } else if copied {
            format!(" Copied {}.", self.settings.auto_copy_label())
        } else {
            " Could not copy: clipboard is busy.".to_string()
        };

        match outcome {
            Ok(AddOutcome::Added) => {
                self.tray.notify(
                    "Screenshot converted to base64",
                    &format!(
                        "{}x{} – {} KB of base64.{}",
                        image.width, image.height, kb, copy_note
                    ),
                );
            }
            Ok(AddOutcome::Duplicate) if format != AutoCopyFormat::Off => {
                self.tray.notify(
                    "Screenshot copied",
                    &format!(
                        "{}x{} – {} KB of base64.{}",
                        image.width, image.height, kb, copy_note
                    ),
                );
            }
            Ok(AddOutcome::Duplicate) => {}
            Err(_) => {
                self.tray
                    .notify("Image64 Tray", "Could not save the screenshot to history.");
            }
        }

        if !self.history_hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(Some(self.history_hwnd), WM_REFRESH_HISTORY, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn set_auto_copy(&mut self, format: AutoCopyFormat) {
        self.settings.auto_copy_format = format;
        self.settings.save();
        self.ui.status = format!("Auto-copy: {}", self.settings.auto_copy_label());
        self.tray.set_tip(&self.settings.tray_tip());
        self.invalidate_history();
    }

    /// Makes SCP the auto-copy format, copying to `host` (an alias from ~/.ssh/config).
    pub fn set_scp_target(&mut self, host: &str) {
        self.settings.scp_target = Some(host.to_string());
        self.set_auto_copy(AutoCopyFormat::Scp);
    }

    /// Re-reads ~/.ssh/config (only if the user allowed it) and describes the SCP submenu.
    pub fn scp_menu_state(&mut self) -> ScpMenuState {
        self.ssh_hosts.clear();
        let ssh = if !self.settings.ssh_config_allowed {
            SshMenu::NeedsAccess
        } else {
            match ssh_config::config_path() {
                None => SshMenu::Note("Can't find your user folder".to_string()),
                Some(path) => match ssh_config::load_hosts(&path) {
                    Ok(hosts) if hosts.is_empty() => {
                        SshMenu::Note("No hosts in ~/.ssh/config".to_string())
                    }
                    Ok(hosts) => {
                        self.ssh_hosts = hosts.clone();
                        SshMenu::Hosts(hosts)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        SshMenu::Note("No ~/.ssh/config found".to_string())
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                        SshMenu::Note("Can't read ~/.ssh/config: access denied".to_string())
                    }
                    Err(_) => SshMenu::Note("Can't read ~/.ssh/config".to_string()),
                },
            }
        };
        ScpMenuState {
            target: self.settings.scp_target().map(str::to_string),
            ssh,
            upload: self.settings.ssh_upload,
            remote_dir: self.settings.remote_dir(),
        }
    }

    /// Uploads a history screenshot to the chosen host; the remote path is copied when done.
    pub fn upload_entry(&mut self, path: &Path) {
        let Some(host) = self.settings.scp_target().map(str::to_string) else {
            self.ui.status = "Pick an SSH host from the Auto-copy menu first.".to_string();
            self.invalidate_history();
            return;
        };
        if !path.is_file() {
            self.ui.status = "That screenshot is no longer on disk.".to_string();
            self.invalidate_history();
            return;
        }
        let dir = self.settings.remote_dir();
        upload::start(self.hwnd, WM_UPLOAD_DONE, &host, path, &dir);
        self.ui.status = format!("Uploading to {host}:{dir}…");
        self.invalidate_history();
    }

    /// Copies the remote path of a finished upload, or says why it failed.
    fn finish_upload(&mut self, result: upload::UploadResult) {
        match result.error {
            None => {
                let copied = clipboard::set_text(&mut self.clipboard, &result.remote_path);
                let message = if copied {
                    format!("Uploaded to {}. Copied {}", result.host, result.remote_path)
                } else {
                    format!(
                        "Uploaded to {} as {}, but the clipboard was busy.",
                        result.host, result.remote_path
                    )
                };
                self.tray.notify("Screenshot uploaded", &message);
                self.ui.status = message;
            }
            Some(error) => {
                let message = format!("Upload to {} failed: {error}", result.host);
                self.tray.notify("Image64 Tray", &message);
                self.ui.status = message;
            }
        }
        self.invalidate_history();
    }

    pub fn set_remote_dir(&mut self, dir: &str) {
        let dir = upload::normalize_dir(dir);
        self.settings.remote_dir = Some(dir.clone());
        self.settings.save();
        self.ui.status = format!("Uploads go to {dir}");
        self.tray.set_tip(&self.settings.tray_tip());
        self.invalidate_history();
    }

    pub fn copy_entry(&mut self, path: &Path, format: AutoCopyFormat) -> bool {
        let Some(entry) = self.history.entries.iter().find(|e| e.path == path) else {
            return false;
        };
        let format = format.display_format();
        let target = self.settings.scp_target();
        if format == AutoCopyFormat::Scp && target.is_none() {
            self.ui.status = "Pick an SSH host from the Auto-copy menu first.".to_string();
            self.invalidate_history();
            return false;
        }

        match entry.full_text(format, target) {
            Ok(text) => {
                if clipboard::set_text(&mut self.clipboard, &text) {
                    self.ui.status = if format == AutoCopyFormat::Scp {
                        format!("Copied scp command to {}", target.unwrap_or_default())
                    } else {
                        format!("Copied {} ({} chars)", format.short_label(), text.len())
                    };
                    self.invalidate_history();
                    true
                } else {
                    self.ui.status = "Clipboard is busy – try again.".to_string();
                    self.invalidate_history();
                    false
                }
            }
            Err(_) => {
                self.ui.status = "Could not read that screenshot.".to_string();
                self.invalidate_history();
                false
            }
        }
    }

    pub fn delete_entry(&mut self, path: &Path) {
        self.history.remove(path);
        if self.ui.selected >= self.history.entries.len() {
            self.ui.selected = self.history.entries.len().saturating_sub(1);
        }
        self.ui.status = "Screenshot deleted.".to_string();
        self.invalidate_history();
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.ui.selected = 0;
        self.ui.scroll = 0;
        self.ui.status = "History cleared.".to_string();
        self.invalidate_history();
    }

    pub fn open_history(&mut self) {
        ui::show_history(self);
    }

    pub fn invalidate_history(&self) {
        if !self.history_hwnd.0.is_null() {
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                    Some(self.history_hwnd),
                    None,
                    false,
                );
            }
        }
    }

    pub fn handle_command(&mut self, id: u32) {
        if let Some(format) = tray::format_from_id(id) {
            self.set_auto_copy(format);
            return;
        }
        if let Some(index) = tray::scp_host_index(id) {
            if let Some(host) = self.ssh_hosts.get(index).map(|h| h.alias.clone()) {
                self.set_scp_target(&host);
            }
            return;
        }

        match id {
            tray::ID_OPEN_HISTORY => self.open_history(),
            tray::ID_PAUSE => {
                self.paused = !self.paused;
                self.tray.notify(
                    "Image64 Tray",
                    if self.paused {
                        "Clipboard capture paused."
                    } else {
                        "Clipboard capture resumed."
                    },
                );
            }
            tray::ID_SSH_UPLOAD => {
                self.settings.ssh_upload = !self.settings.ssh_upload;
                if self.settings.scp_target().is_some() {
                    // Picking the option means "use SSH this way", so switch to it.
                    self.set_auto_copy(AutoCopyFormat::Scp);
                } else {
                    self.settings.save();
                    self.tray.set_tip(&self.settings.tray_tip());
                }
                let message = match (self.settings.ssh_upload, self.settings.scp_target()) {
                    (true, Some(host)) => format!(
                        "Auto upload is on. Every new screenshot goes to {host}:{} and its path is copied.",
                        self.settings.remote_dir()
                    ),
                    (true, None) => "Pick an SSH host to start uploading.".to_string(),
                    (false, _) => "Auto upload is off. SSH copies the scp command again.".to_string(),
                };
                self.tray.notify("Image64 Tray", &message);
            }
            tray::ID_SCREENSHOTS_ONLY => {
                self.settings.screenshots_only = !self.settings.screenshots_only;
                self.settings.save();
                let message = if self.settings.screenshots_only {
                    "Only screenshots are captured now. Images copied from other apps are left alone."
                } else {
                    "Copied images are captured too, not just screenshots."
                };
                self.tray.notify("Image64 Tray", message);
            }
            tray::ID_OPEN_FOLDER => win::open_folder(&self.history.folder),
            tray::ID_START_AT_LOGIN => {
                let enable = !crate::autostart::is_enabled();
                let message = if !crate::autostart::set_enabled(enable) {
                    "Could not change the start at login setting."
                } else if enable {
                    "Image64 Tray will start when you sign in."
                } else {
                    "Image64 Tray won't start when you sign in."
                };
                self.tray.notify("Image64 Tray", message);
            }
            tray::ID_EXIT => unsafe { PostQuitMessage(0) },
            _ => {}
        }
    }
}

/// Runs a menu command. Commands that open a dialog or another menu run outside the app
/// borrow, because those pump messages that call back into the app.
pub fn dispatch_command(hwnd: HWND, id: u32) {
    if id == 0 {
        return;
    }
    if id == tray::ID_SSH_LOAD {
        request_ssh_access(hwnd);
        return;
    }
    if id == tray::ID_SSH_REMOTE_DIR {
        ask_remote_dir();
        return;
    }
    if id == tray::ID_SSH_UPLOAD && !confirm_auto_upload() {
        return;
    }
    crate::with_app(|app| app.handle_command(id));
}

/// Before auto upload is turned on, says plainly that every screenshot from now on leaves
/// this PC, and asks. Turning it off needs no question.
fn confirm_auto_upload() -> bool {
    let Some((on, target, dir)) = crate::with_app(|app| {
        (
            app.settings.ssh_upload,
            app.settings.scp_target().map(str::to_string),
            app.settings.remote_dir(),
        )
    }) else {
        return false;
    };
    if on {
        return true;
    }
    let place = match &target {
        Some(host) => format!("{host}:{dir}"),
        None => format!("the SSH host you pick, in {dir}"),
    };
    let text = crate::win::wide(&format!(
        "Turn on auto upload?\n\nFrom now on, every screenshot you copy is uploaded \
         automatically to {place}, and its remote path replaces the screenshot on your \
         clipboard.\n\nYou can turn it off again in the same menu."
    ));
    let answer = unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(text.as_ptr()),
            w!("Image64 – auto upload"),
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    answer == IDYES
}

/// Asks once whether the app may read ~/.ssh/config, then offers the hosts it lists.
fn request_ssh_access(hwnd: HWND) {
    let path = ssh_config::config_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "~/.ssh/config".to_string());
    let text = crate::win::wide(&format!(
        "Image64 can read your SSH config to list the hosts you can scp screenshots to:\n\n{path}\n\n\
         It only reads the Host, HostName, User and Port lines (and files you Include). \
         Nothing is sent anywhere, and your keys are never opened.\n\nAllow it?"
    ));
    let answer = unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(text.as_ptr()),
            w!("Image64 – SSH hosts"),
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    if answer != IDYES {
        return;
    }

    let Some(state) = crate::with_app(|app| {
        app.settings.ssh_config_allowed = true;
        app.settings.save();
        app.scp_menu_state()
    }) else {
        return;
    };

    if let SshMenu::Note(note) = &state.ssh {
        let note = note.clone();
        crate::with_app(|app| {
            app.tray.notify("Image64 Tray", &note);
            app.ui.status = note;
            app.invalidate_history();
        });
        return;
    }

    let command = tray::show_host_picker(hwnd, &state);
    dispatch_command(hwnd, command);
}

/// Asks where uploads go on the remote host. The remote side creates the folder.
fn ask_remote_dir() {
    let Some(current) = crate::with_app(|app| app.settings.remote_dir()) else {
        return;
    };
    let answer = crate::win::prompt_text(
        "Image64 – Remote folder",
        "Folder on the SSH host to upload screenshots to. It's created if it doesn't exist.",
        &current,
    );
    if let Some(dir) = answer {
        crate::with_app(|app| app.set_remote_dir(&dir));
    }
}

unsafe extern "system" fn message_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_CAPTURE, 150, None);
            LRESULT(0)
        },
        WM_TIMER if wparam.0 == TIMER_CAPTURE => unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_CAPTURE);
            crate::with_app(|app| app.capture_clipboard());
            LRESULT(0)
        },
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u32;
            dispatch_command(hwnd, id);
            LRESULT(0)
        }
        WM_UPLOAD_DONE => {
            // Posted once by upload::start, which boxed the result.
            let result = unsafe { upload::take_result(lparam.0) };
            crate::with_app(|app| app.finish_upload(result));
            LRESULT(0)
        }
        tray::WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_LBUTTONDBLCLK || lparam.0 as u32 == NIN_BALLOONUSERCLICK {
                crate::with_app(|app| app.open_history());
            } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                let state = crate::with_app(|app| {
                    (
                        app.paused,
                        app.settings.screenshots_only,
                        app.settings.auto_copy_format,
                        app.scp_menu_state(),
                    )
                });
                if let Some((paused, only, format, scp)) = state {
                    let login = crate::autostart::is_enabled();
                    tray::show_menu(hwnd, paused, login, only, format, &scp);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => unsafe {
            PostQuitMessage(0);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
