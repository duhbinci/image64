use crate::settings::AutoCopyFormat;
use crate::ssh_config::{MAX_HOSTS, SshHost};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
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
pub const ID_START_AT_LOGIN: u32 = 1005;
pub const ID_SCREENSHOTS_ONLY: u32 = 1006;

pub const ID_AUTO_OFF: u32 = 1100;
pub const ID_AUTO_DATA_URI: u32 = 1101;
pub const ID_AUTO_RAW: u32 = 1102;
/// Asks for permission to read ~/.ssh/config, then lists its hosts.
pub const ID_SSH_LOAD: u32 = 1105;
pub const ID_SSH_UPLOAD: u32 = 1106;
pub const ID_SSH_REMOTE_DIR: u32 = 1107;
/// `ID_SCP_HOST_BASE + i` picks host `i` of the list the menu was built from.
pub const ID_SCP_HOST_BASE: u32 = 1200;

pub const ID_CARD_COPY_DATA: u32 = 2001;
pub const ID_CARD_COPY_RAW: u32 = 2002;
pub const ID_CARD_DELETE: u32 = 2004;
pub const ID_CARD_COPY_SCP: u32 = 2005;
pub const ID_CARD_UPLOAD: u32 = 2006;

/// What the SSH submenu shows.
#[derive(Clone)]
pub enum SshMenu {
    /// The user hasn't allowed reading ~/.ssh/config yet.
    NeedsAccess,
    /// A greyed-out note, e.g. that the config file is missing.
    Note(String),
    Hosts(Vec<SshHost>),
}

/// What the format menus need to know about SCP.
#[derive(Clone)]
pub struct ScpMenuState {
    pub target: Option<String>,
    pub ssh: SshMenu,
    /// Upload the file instead of copying an scp command.
    pub upload: bool,
    pub remote_dir: String,
}

pub fn scp_host_index(id: u32) -> Option<usize> {
    (ID_SCP_HOST_BASE..ID_SCP_HOST_BASE + MAX_HOSTS as u32)
        .contains(&id)
        .then(|| (id - ID_SCP_HOST_BASE) as usize)
}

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

    /// Changes the text shown when hovering the tray icon.
    pub fn set_tip(&mut self, text: &str) {
        self.nid.szTip = [0; 128];
        crate::win::copy_wide(&mut self.nid.szTip, text);
        self.nid.uFlags = NIF_TIP;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);
        }
        self.nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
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
        // Picked through a host in the SSH submenu, never through this id.
        AutoCopyFormat::Scp => 0,
    }
}

pub fn format_from_id(id: u32) -> Option<AutoCopyFormat> {
    match id {
        ID_AUTO_OFF => Some(AutoCopyFormat::Off),
        ID_AUTO_DATA_URI => Some(AutoCopyFormat::DataUri),
        ID_AUTO_RAW => Some(AutoCopyFormat::RawBase64),
        _ => None,
    }
}

pub fn show_menu(
    hwnd: HWND,
    paused: bool,
    start_at_login: bool,
    screenshots_only: bool,
    current: AutoCopyFormat,
    scp: &ScpMenuState,
) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };

        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_HISTORY as usize, w!("Open history"));
        let pause_flags = MF_STRING | if paused { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, pause_flags, ID_PAUSE as usize, w!("Pause capture"));

        // The modes sit right in the tray menu, so switching needs no window.
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("After a screenshot, copy:"));
        append_format_items(menu, current, scp);
        let only_flags = MF_STRING | if screenshots_only { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(
            menu,
            only_flags,
            ID_SCREENSHOTS_ONLY as usize,
            w!("Screenshots only (ignore copied images)"),
        );

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_FOLDER as usize, w!("Open history folder"));
        let login_flags = MF_STRING | if start_at_login { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, login_flags, ID_START_AT_LOGIN as usize, w!("Start at login"));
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

/// Appends the auto-copy formats, then the SSH submenu listing hosts to scp to.
fn append_format_items(menu: HMENU, current: AutoCopyFormat, scp: &ScpMenuState) {
    unsafe {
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

        let Ok(scp_menu) = CreatePopupMenu() else { return };
        append_host_items(scp_menu, current, scp);

        let scp_active = current == AutoCopyFormat::Scp && scp.target.is_some();
        let label = crate::win::wide(AutoCopyFormat::Scp.menu_label());
        let flags = MF_POPUP | if scp_active { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, flags, scp_menu.0 as usize, PCWSTR(label.as_ptr()));
    }
}

/// The SSH hosts (or why there are none), each checked if it is the current SCP target.
fn append_host_items(menu: HMENU, current: AutoCopyFormat, scp: &ScpMenuState) {
    unsafe {
        match &scp.ssh {
            SshMenu::NeedsAccess => {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_SSH_LOAD as usize,
                    w!("Read hosts from ~/.ssh/config…"),
                );
            }
            SshMenu::Note(note) => {
                let label = crate::win::wide(note);
                let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(label.as_ptr()));
            }
            SshMenu::Hosts(hosts) => {
                for (index, host) in hosts.iter().take(MAX_HOSTS).enumerate() {
                    let checked = current == AutoCopyFormat::Scp
                        && scp.target.as_deref() == Some(host.alias.as_str());
                    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                    // `&` would underline the next letter in a menu.
                    let label = crate::win::wide(&host.menu_label().replace('&', "&&"));
                    let _ = AppendMenuW(
                        menu,
                        flags,
                        (ID_SCP_HOST_BASE + index as u32) as usize,
                        PCWSTR(label.as_ptr()),
                    );
                }
                append_upload_items(menu, scp);
            }
        }
    }
}

/// Below the hosts: upload the file itself instead of copying an scp command, and where to.
fn append_upload_items(menu: HMENU, scp: &ScpMenuState) {
    unsafe {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let flags = MF_STRING | if scp.upload { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(
            menu,
            flags,
            ID_SSH_UPLOAD as usize,
            w!("Auto upload (copies the remote path)"),
        );
        let label = crate::win::wide(&format!(
            "Remote folder: {}…",
            scp.remote_dir.replace('&', "&&")
        ));
        let _ = AppendMenuW(menu, MF_STRING, ID_SSH_REMOTE_DIR as usize, PCWSTR(label.as_ptr()));
    }
}

/// A menu of SSH hosts alone, shown right after the user allows reading ~/.ssh/config.
pub fn show_host_picker(hwnd: HWND, scp: &ScpMenuState) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        append_host_items(menu, AutoCopyFormat::Scp, scp);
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
        cmd
    }
}

pub fn show_format_menu(
    hwnd: HWND,
    x: i32,
    y: i32,
    current: AutoCopyFormat,
    scp: &ScpMenuState,
) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        append_format_items(menu, current, scp);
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

pub fn show_card_menu(hwnd: HWND, x: i32, y: i32, scp_target: Option<&str>) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, ID_CARD_COPY_DATA as usize, w!("Copy data URI"));
        let _ = AppendMenuW(menu, MF_STRING, ID_CARD_COPY_RAW as usize, w!("Copy raw base64"));
        match scp_target {
            Some(target) => {
                let label = crate::win::wide(&format!(
                    "Copy SSH (scp) command to {}",
                    target.replace('&', "&&")
                ));
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_CARD_COPY_SCP as usize,
                    PCWSTR(label.as_ptr()),
                );
                let label = crate::win::wide(&format!(
                    "Upload to {} and copy its path",
                    target.replace('&', "&&")
                ));
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_CARD_UPLOAD as usize,
                    PCWSTR(label.as_ptr()),
                );
            }
            None => {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING | MF_GRAYED,
                    0,
                    w!("Copy SSH (scp) command (pick a host in Auto-copy)"),
                );
            }
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_CARD_DELETE as usize, w!("Delete"));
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
