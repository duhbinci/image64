use crate::settings::AutoCopyFormat;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, PostMessageW, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_COMMAND,
    WM_APP, SetForegroundWindow,
};
use windows::core::{PCWSTR, w};

pub const WM_TRAYICON: u32 = WM_APP + 1;
pub const TRAY_UID: u32 = 1;

pub const ID_OPEN_HISTORY: u32 = 1001;
pub const ID_PAUSE: u32 = 1002;
pub const ID_OPEN_FOLDER: u32 = 1003;
pub const ID_EXIT: u32 = 1004;

pub const ID_AUTO_OFF: u32 = 1100;
pub const ID_AUTO_DATA_URI: u32 = 1101;
pub const ID_AUTO_RAW: u32 = 1102;
pub const ID_AUTO_SSH: u32 = 1103;

pub struct Tray {
    nid: NOTIFYICONDATAW,
}

impl Tray {
    pub fn new(hwnd: HWND, icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Self {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = icon;
        crate::win::copy_wide(&mut nid.szTip, "Image64 – screenshots to base64");

        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }

        Self { nid }
    }

    pub fn notify(&mut self, title: &str, text: &str) {
        crate::win::copy_wide(&mut self.nid.szInfoTitle, title);
        crate::win::copy_wide(&mut self.nid.szInfo, text);
        self.nid.dwInfoFlags = NIIF_NONE;
        self.nid.uFlags = NIF_INFO;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);
        }
        self.nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
        }
    }
}

pub fn auto_copy_id(format: AutoCopyFormat) -> u32 {
    match format {
        AutoCopyFormat::Off => ID_AUTO_OFF,
        AutoCopyFormat::DataUri => ID_AUTO_DATA_URI,
        AutoCopyFormat::RawBase64 => ID_AUTO_RAW,
        AutoCopyFormat::SshSnippet => ID_AUTO_SSH,
    }
}

pub fn format_from_id(id: u32) -> Option<AutoCopyFormat> {
    match id {
        ID_AUTO_OFF => Some(AutoCopyFormat::Off),
        ID_AUTO_DATA_URI => Some(AutoCopyFormat::DataUri),
        ID_AUTO_RAW => Some(AutoCopyFormat::RawBase64),
        ID_AUTO_SSH => Some(AutoCopyFormat::SshSnippet),
        _ => None,
    }
}

pub fn show_menu(hwnd: HWND, paused: bool, current: AutoCopyFormat) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };

        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_HISTORY as usize, w!("Open history"));
        let pause_flags = MF_STRING | if paused { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, pause_flags, ID_PAUSE as usize, w!("Pause capture"));

        let Ok(auto_menu) = CreatePopupMenu() else {
            let _ = DestroyMenu(menu);
            return;
        };
        for format in AutoCopyFormat::ALL {
            let flags = MF_STRING
                | if format == current {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            let label = crate::win::wide(format.menu_label());
            let _ = AppendMenuW(
                auto_menu,
                flags,
                auto_copy_id(format) as usize,
                PCWSTR(label.as_ptr()),
            );
        }
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            auto_menu.0 as usize,
            w!("Auto-copy after screenshot"),
        );

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_FOLDER as usize, w!("Open history folder"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_EXIT as usize, w!("Exit"));

        let mut pt = windows::Win32::Foundation::POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        )
        .0 as u32;

        let _ = DestroyMenu(menu);
        if cmd != 0 {
            let _ = PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(cmd as usize), LPARAM(0));
        }
    }
}

pub fn show_format_menu(hwnd: HWND, x: i32, y: i32, current: AutoCopyFormat) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for format in AutoCopyFormat::ALL {
            let flags = MF_STRING
                | if format == current {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            let label = crate::win::wide(format.menu_label());
            let _ = AppendMenuW(
                menu,
                flags,
                auto_copy_id(format) as usize,
                PCWSTR(label.as_ptr()),
            );
        }
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            x,
            y,
            Some(0),
            hwnd,
            None,
        )
        .0 as u32;
        let _ = DestroyMenu(menu);
        cmd
    }
}

pub fn show_card_menu(hwnd: HWND, x: i32, y: i32) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, 2001, w!("Copy data URI"));
        let _ = AppendMenuW(menu, MF_STRING, 2002, w!("Copy raw base64"));
        let _ = AppendMenuW(menu, MF_STRING, 2003, w!("Copy SSH snippet"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 2004, w!("Delete"));
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            x,
            y,
            Some(0),
            hwnd,
            None,
        )
        .0 as u32;
        let _ = DestroyMenu(menu);
        cmd
    }
}
