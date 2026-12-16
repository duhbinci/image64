use crate::clipboard;
use crate::history::{AddOutcome, HistoryStore, format_text};
use crate::settings::{AutoCopyFormat, Settings};
use crate::tray::{self, Tray};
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
    CreateWindowExW, DefWindowProcW, HICON, IDC_ARROW, KillTimer, LoadCursorW, PostMessageW,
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
            let tray = Tray::new(hwnd, icon);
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

        if format != AutoCopyFormat::Off {
            let text = format_text(format, &image.png);
            copied = clipboard::set_text(&mut self.clipboard, &text);
        }

        let kb = ((image.png.len() + 2) / 3 * 4) / 1024;
        let copy_note = if format == AutoCopyFormat::Off {
            String::new()
        } else if copied {
            format!(" Copied {}.", format.short_label())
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
        self.ui.status = format!("Auto-copy: {}", format.short_label());
        self.invalidate_history();
    }

    pub fn copy_entry(&mut self, path: &Path, format: AutoCopyFormat) -> bool {
        let Some(entry) = self.history.entries.iter().find(|e| e.path == path) else {
            return false;
        };
        let format = format.display_format();

        match entry.full_text(format) {
            Ok(text) => {
                if clipboard::set_text(&mut self.clipboard, &text) {
                    self.ui.status = format!(
                        "Copied {} ({} chars)",
                        format.short_label(),
                        text.len()
                    );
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
            tray::ID_EXIT => unsafe { PostQuitMessage(0) },
            _ => {}
        }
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
            crate::with_app(|app| app.handle_command(id));
            LRESULT(0)
        }
        tray::WM_TRAYICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_LBUTTONDBLCLK || lparam.0 as u32 == NIN_BALLOONUSERCLICK {
                crate::with_app(|app| app.open_history());
            } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                let state =
                    crate::with_app(|app| (app.paused, app.settings.auto_copy_format));
                if let Some((paused, format)) = state {
                    tray::show_menu(hwnd, paused, format);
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
