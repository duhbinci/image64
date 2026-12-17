use crate::clipboard;
use crate::history::{AddOutcome, HistoryStore, format_text};
use crate::settings::{AutoCopyFormat, Settings};
use crate::ssh_config::{self, SshHost};
use crate::tray::{self, ScpMenuState, SshMenu, Tray};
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
            let tray = Tray::new(hwnd, win::small_icon());
            crate::autostart::refresh_path();
            let settings = Settings::load();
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

        let outcome = self.history.add(&image.png);
        let format = self.settings.auto_copy_format;
        let mut copied = false;

        // The SCP command points at the saved PNG, so it needs the file and a target.
        let text = match format {
            AutoCopyFormat::Off => None,
            AutoCopyFormat::Scp => match (self.settings.scp_target(), self.history.entries.first()) {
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
        }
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
    crate::with_app(|app| app.handle_command(id));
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
    if command != 0 {
        crate::with_app(|app| app.handle_command(command));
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
        tray::WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_LBUTTONDBLCLK || lparam.0 as u32 == NIN_BALLOONUSERCLICK {
                crate::with_app(|app| app.open_history());
            } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                let state = crate::with_app(|app| {
                    (app.paused, app.settings.auto_copy_format, app.scp_menu_state())
                });
                if let Some((paused, format, scp)) = state {
                    let login = crate::autostart::is_enabled();
                    tray::show_menu(hwnd, paused, login, format, &scp);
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
