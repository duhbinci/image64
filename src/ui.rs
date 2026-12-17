use crate::app::{App, WM_REFRESH_HISTORY};
use crate::settings::AutoCopyFormat;
use crate::tray;
use crate::win;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
    CreatePen, CreateRoundRectRgn, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EndPaint, FillRect, GetStockObject, HGDIOBJ, IntersectClipRect, InvalidateRect, LineTo, MoveToEx, RestoreDC,
    RoundRect, SRCCOPY, SaveDC, SelectObject, SetStretchBltMode, SetWindowRgn,
    StretchDIBits, HALFTONE, PAINTSTRUCT, BITMAPINFO, BITMAPINFOHEADER, HBITMAP,
    HBRUSH, HDC, HFONT, HPEN, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_TOP, DT_VCENTER, PS_SOLID, NULL_BRUSH,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetSystemMetrics, RegisterClassExW, SW_HIDE,
    SW_SHOWNORMAL, SetCursor, SetForegroundWindow, ShowWindow, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WNDCLASSEXW,
    CS_DROPSHADOW, CS_DBLCLKS, IDC_ARROW, IDC_HAND, LoadCursorW, SM_CXSCREEN, SM_CYSCREEN, WS_CLIPCHILDREN,
    WS_EX_APPWINDOW, WS_POPUP, HTCAPTION, SendMessageW,
};
use windows::core::w;

const CLASS_NAME: windows::core::PCWSTR = w!("Image64TrayHistory");
const WM_REFRESH: u32 = WM_REFRESH_HISTORY;

use crate::tray::{
    ID_CARD_COPY_DATA as ID_COPY_DATA, ID_CARD_COPY_RAW as ID_COPY_RAW,
    ID_CARD_COPY_SCP as ID_COPY_SCP, ID_CARD_UPLOAD as ID_UPLOAD,
    ID_CARD_DELETE as ID_DELETE,
};

pub struct UiFonts {
    title: HFONT,
    body: HFONT,
    mono: HFONT,
    small: HFONT,
    pill: HFONT,
}

impl UiFonts {
    pub fn new(dpi: u32) -> Self {
        let s = |px: i32| scale(px, dpi);
        Self {
            title: win::font(s(19), 700, "Segoe UI"),
            body: win::font(s(13), 400, "Segoe UI"),
            mono: win::font(s(12), 400, "Consolas"),
            small: win::font(s(11), 400, "Segoe UI"),
            pill: win::font(s(12), 400, "Segoe UI"),
        }
    }
}

impl Drop for UiFonts {
    fn drop(&mut self) {
        unsafe {
            for font in [self.title, self.body, self.mono, self.small, self.pill] {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
        }
    }
}

#[derive(Default)]
pub struct HistoryUi {
    pub selected: usize,
    pub scroll: i32,
    pub status: String,
    pub preview: Option<PreviewImage>,
    hover_card: Option<usize>,
    hover_copy: Option<usize>,
    hover_close: bool,
    hover_clear: bool,
    hover_auto: bool,
    hover_folder: bool,
}

pub struct PreviewImage {
    path: PathBuf,
    hbmp: HBITMAP,
    bits: *mut c_void,
    bmi: BITMAPINFO,
    width: i32,
    height: i32,
}

unsafe impl Send for PreviewImage {}

impl PreviewImage {
    fn load(path: &Path) -> Option<Self> {
        let image = image::open(path).ok()?.to_rgba8();
        let (width, height) = image.dimensions();
        let (w, h) = (width as i32, height as i32);

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: (w * h * 4) as u32,
            ..Default::default()
        };

        unsafe {
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(hbmp.0));
                return None;
            }

            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            for (src, out) in image.as_raw().chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                out[0] = src[2];
                out[1] = src[1];
                out[2] = src[0];
                out[3] = 255;
            }

            Some(Self {
                path: path.to_path_buf(),
                hbmp,
                bits,
                bmi,
                width: w,
                height: h,
            })
        }
    }
}

impl Drop for PreviewImage {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.hbmp.0));
        }
    }
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum HistoryAction {
    None,
    Close,
    Clear,
    AutoMenu,
    Card(usize),
    Copy(usize),
    OpenFolder,
    Context(usize),
}

struct Layout {
    header: RECT,
    title: RECT,
    auto_btn: RECT,
    clear_btn: RECT,
    close_btn: RECT,
    preview: RECT,
    meta: RECT,
    list: RECT,
    footer: RECT,
    open_folder: RECT,
    card_w: i32,
    card_h: i32,
    gap: i32,
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value as f32 * dpi as f32 / 96.0).round() as i32
}

fn layout(app: &App) -> Layout {
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(app.history_hwnd, &mut client);
    }
    let s = |px: i32| scale(px, app.dpi);
    let margin = s(16);
    let width = client.right.max(s(540));
    let height = client.bottom.max(s(600));

    let close_btn = win::rect(width - margin - s(30), s(12), s(30), s(30));
    let clear_btn = win::rect(
        close_btn.left - s(8) - s(82),
        close_btn.top,
        s(82),
        s(30),
    );
    let auto_btn = win::rect(
        clear_btn.left - s(8) - s(192),
        clear_btn.top,
        s(192),
        s(30),
    );
    let title = win::rect(
        margin + s(4),
        s(18),
        (auto_btn.left - margin - s(12)).max(s(80)),
        s(24),
    );
    let preview = win::rect(margin, s(54), width - 2 * margin, s(204));
    let meta = win::rect(
        margin + s(4),
        preview.bottom + s(8),
        width - 2 * margin - s(8),
        s(18),
    );
    let list_top = meta.bottom + s(8);
    let list = win::rect(
        margin,
        list_top,
        width - 2 * margin,
        (height - s(42) - list_top).max(s(80)),
    );
    let footer = win::rect(margin, height - s(30), width - 2 * margin, s(20));
    let open_folder = win::rect(
        footer.right - s(96),
        footer.top,
        s(96),
        footer.bottom - footer.top,
    );

    Layout {
        header: win::rect(margin, s(10), width - 2 * margin, s(36)),
        title,
        auto_btn,
        clear_btn,
        close_btn,
        preview,
        meta,
        list,
        footer,
        open_folder,
        card_w: list.right - list.left - s(9),
        card_h: s(82),
        gap: s(8),
    }
}

pub fn show_history(app: &mut App) {
    if app.history_hwnd.0.is_null() {
        app.history_hwnd = create_window(app);
    }
    if app.history_hwnd.0.is_null() {
        return;
    }

    unsafe {
        let _ = ShowWindow(app.history_hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(app.history_hwnd);
    }
    refresh(app);
    app.invalidate_history();
}

fn create_window(app: &mut App) -> HWND {
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW | CS_DBLCLKS,
            lpfnWndProc: Some(history_wndproc),
            hInstance: app.hinst,
            hIcon: app.icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let width = scale(540, app.dpi);
        let height = scale(700, app.dpi).min(
            GetSystemMetrics(SM_CYSCREEN) - scale(80, app.dpi),
        );
        let x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;

        let hwnd = match CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS_NAME,
            w!("Image64 – Clipboard"),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(HINSTANCE(app.hinst.0)),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(_) => return HWND::default(),
        };

        let radius = scale(16, app.dpi);
        let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2);
        if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }

        hwnd
    }
}

pub fn refresh(app: &mut App) {
    let len = app.history.entries.len();
    if len == 0 {
        app.ui.selected = 0;
    } else if app.ui.selected >= len {
        app.ui.selected = len - 1;
    }

    let preview_missing = app
        .ui
        .preview
        .as_ref()
        .is_some_and(|p| !app.history.entries.iter().any(|e| e.path == p.path));
    if preview_missing {
        app.ui.preview = None;
    }

    clamp_scroll(app);
    app.invalidate_history();
}

fn max_scroll(app: &App) -> i32 {
    let l = layout(app);
    let total = if app.history.entries.is_empty() {
        0
    } else {
        app.history.entries.len() as i32 * (l.card_h + l.gap) - l.gap
    };
    (total - (l.list.bottom - l.list.top)).max(0)
}

fn clamp_scroll(app: &mut App) {
    let max = max_scroll(app);
    app.ui.scroll = app.ui.scroll.clamp(0, max);
}

fn card_at(app: &App, x: i32, y: i32) -> Option<(usize, bool)> {
    let l = layout(app);
    if x < l.list.left || x >= l.list.left + l.card_w || y < l.list.top || y >= l.list.bottom {
        return None;
    }

    for (index, _) in app.history.entries.iter().enumerate() {
        let top = l.list.top + index as i32 * (l.card_h + l.gap) - app.ui.scroll;
        let card = win::rect(l.list.left, top, l.card_w, l.card_h);
        if win::contains(card, x, y) {
            let copy = win::rect(
                card.right - scale(38, app.dpi),
                card.bottom - scale(34, app.dpi),
                scale(24, app.dpi),
                scale(24, app.dpi),
            );
            return Some((index, win::contains(copy, x, y)));
        }
    }
    None
}

pub fn is_header_drag(app: &App, x: i32, y: i32) -> bool {
    let l = layout(app);
    y >= l.header.top
        && y < l.header.bottom
        && !win::contains(l.auto_btn, x, y)
        && !win::contains(l.clear_btn, x, y)
        && !win::contains(l.close_btn, x, y)
}

pub fn click(app: &mut App, x: i32, y: i32) -> HistoryAction {
    let l = layout(app);

    if win::contains(l.close_btn, x, y) {
        return HistoryAction::Close;
    }
    if win::contains(l.clear_btn, x, y) {
        return HistoryAction::Clear;
    }
    if win::contains(l.auto_btn, x, y) {
        return HistoryAction::AutoMenu;
    }
    if win::contains(l.open_folder, x, y) {
        return HistoryAction::OpenFolder;
    }
    if let Some((index, over_copy)) = card_at(app, x, y) {
        app.ui.selected = index;
        app.invalidate_history();
        return if over_copy {
            HistoryAction::Copy(index)
        } else {
            HistoryAction::Card(index)
        };
    }

    HistoryAction::None
}

pub fn context_at(app: &App, x: i32, y: i32) -> Option<usize> {
    card_at(app, x, y).map(|(index, _)| index)
}

pub fn double_click(app: &mut App, x: i32, y: i32) -> Option<usize> {
    let (index, _) = card_at(app, x, y)?;
    app.ui.selected = index;
    Some(index)
}

pub fn wheel(app: &mut App, delta: i32) {
    let l = layout(app);
    app.ui.scroll -= (delta / 120) * (l.card_h + l.gap);
    clamp_scroll(app);
    app.invalidate_history();
}

pub fn delete_selected(app: &mut App) {
    if let Some(entry) = app.history.entries.get(app.ui.selected) {
        let path = entry.path.clone();
        app.delete_entry(&path);
    }
}

pub fn open_selected_folder(app: &App) {
    win::open_folder(&app.history.folder);
}

pub fn selected_path(app: &App) -> Option<PathBuf> {
    app.history
        .entries
        .get(app.ui.selected)
        .map(|entry| entry.path.clone())
}

pub fn copy_selected_as(app: &mut App, format: AutoCopyFormat) {
    if let Some(path) = selected_path(app) {
        app.copy_entry(&path, format);
    }
}

pub fn show_context_menu(hwnd: HWND, x: i32, y: i32, scp_target: Option<&str>) -> u32 {
    tray::show_card_menu(hwnd, x, y, scp_target)
}

pub fn handle_context_command(app: &mut App, command: u32) {
    match command {
        ID_COPY_DATA => copy_selected_as(app, AutoCopyFormat::DataUri),
        ID_COPY_RAW => copy_selected_as(app, AutoCopyFormat::RawBase64),
        ID_COPY_SCP => copy_selected_as(app, AutoCopyFormat::Scp),
        ID_UPLOAD => {
            if let Some(path) = selected_path(app) {
                app.upload_entry(&path);
            }
        }
        ID_DELETE => delete_selected(app),
        _ => {}
    }
}

unsafe extern "system" fn history_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CLOSE => {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            crate::with_app(|app| {
                if app.history_hwnd == hwnd {
                    app.history_hwnd = HWND::default();
                }
            });
            LRESULT(0)
        }
        WM_REFRESH => {
            crate::with_app(|app| refresh(app));
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            crate::with_app(|app| mouse_move(app, x, y));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let drag = crate::with_app(|app| is_header_drag(app, x, y)).unwrap_or(false);
            if drag {
                unsafe {
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        windows::Win32::UI::WindowsAndMessaging::WM_NCLBUTTONDOWN,
                        Some(WPARAM(HTCAPTION as usize)),
                        Some(LPARAM(0)),
                    );
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = crate::with_app(|app| click(app, x, y));
            match action {
                Some(HistoryAction::Close) => unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                },
                Some(HistoryAction::Clear) => {
                    crate::with_app(|app| app.clear_history());
                }
                Some(HistoryAction::AutoMenu) => {
                    let state = crate::with_app(|app| {
                        let l = layout(app);
                        (app.settings.auto_copy_format, l.auto_btn, app.scp_menu_state())
                    });
                    if let Some((format, btn, scp)) = state {
                        let mut pt = POINT { x: btn.left, y: btn.bottom };
                        unsafe {
                            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
                        }
                        let command = tray::show_format_menu(hwnd, pt.x, pt.y, format, &scp);
                        crate::app::dispatch_command(hwnd, command);
                    }
                }
                Some(HistoryAction::Copy(index)) => {
                    crate::with_app(|app| {
                        if let Some(entry) = app.history.entries.get(index) {
                            let path = entry.path.clone();
                            let format = app.settings.auto_copy_format.display_format();
                            app.copy_entry(&path, format);
                        }
                    });
                }
                Some(HistoryAction::OpenFolder) => {
                    crate::with_app(|app| open_selected_folder(app));
                }
                Some(HistoryAction::Card(_))
                | Some(HistoryAction::Context(_))
                | Some(HistoryAction::None)
                | None => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let index = crate::with_app(|app| double_click(app, x, y)).flatten();
            if let Some(index) = index {
                crate::with_app(|app| {
                    if let Some(entry) = app.history.entries.get(index) {
                        let path = entry.path.clone();
                        let format = app.settings.auto_copy_format.display_format();
                        app.copy_entry(&path, format);
                    }
                });
            }
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let index = crate::with_app(|app| context_at(app, x, y)).flatten();
            if let Some(index) = index {
                crate::with_app(|app| app.ui.selected = index);
                let mut pt = POINT { x, y };
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
                }
                let target = crate::with_app(|app| app.settings.scp_target().map(str::to_string))
                    .flatten();
                let command = show_context_menu(hwnd, pt.x, pt.y, target.as_deref());
                crate::with_app(|app| handle_context_command(app, command));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            crate::with_app(|app| wheel(app, delta));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match wparam.0 as u32 {
                0x1B => unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                },
                0x2E => {
                    crate::with_app(delete_selected);
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn mouse_move(app: &mut App, x: i32, y: i32) {
    let l = layout(app);
    let mut changed = false;

    let card = card_at(app, x, y);
    let card_index = card.map(|(index, _)| index);
    let copy_index = card.and_then(|(index, over_copy)| over_copy.then_some(index));

    if app.ui.hover_card != card_index {
        app.ui.hover_card = card_index;
        changed = true;
    }
    if app.ui.hover_copy != copy_index {
        app.ui.hover_copy = copy_index;
        changed = true;
    }

    let close = win::contains(l.close_btn, x, y);
    let clear = win::contains(l.clear_btn, x, y);
    let auto = win::contains(l.auto_btn, x, y);
    let folder = win::contains(l.open_folder, x, y);

    for (old, new) in [
        (&mut app.ui.hover_close, close),
        (&mut app.ui.hover_clear, clear),
        (&mut app.ui.hover_auto, auto),
        (&mut app.ui.hover_folder, folder),
    ] {
        if *old != new {
            *old = new;
            changed = true;
        }
    }

    let interactive = close || clear || auto || folder || card.is_some();
    unsafe {
        let cursor = if interactive {
            LoadCursorW(None, IDC_HAND).unwrap_or_default()
        } else {
            LoadCursorW(None, IDC_ARROW).unwrap_or_default()
        };
        SetCursor(Some(cursor));
    }

    if changed {
        app.invalidate_history();
    }
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);

        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, client.right, client.bottom);
        if !mem.0.is_null() && !bmp.0.is_null() {
            let old = SelectObject(mem, HGDIOBJ(bmp.0));
            crate::with_app(|app| draw(mem, app));
            let _ = BitBlt(hdc, 0, 0, client.right, client.bottom, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(mem);
        } else {
            crate::with_app(|app| draw(hdc, app));
        }

        let _ = EndPaint(hwnd, &ps);
    }
}

fn draw(hdc: HDC, app: &mut App) {
    let l = layout(app);
    unsafe {
        fill(hdc, win::rect(0, 0, 10000, 10000), bg());
    }

    let title = "Clipboard";
    win::text(
        hdc,
        title,
        l.title,
        app.fonts.title,
        text_primary(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    draw_pill(
        hdc,
        l.auto_btn,
        &format!("Auto-copy: {}  ▾", app.settings.auto_copy_label()),
        app.fonts.pill,
        app.ui.hover_auto,
    );
    draw_pill(hdc, l.clear_btn, "Clear all", app.fonts.pill, app.ui.hover_clear);

    if app.ui.hover_close {
        win::fill_round_rect(hdc, l.close_btn, scale(8, app.dpi), surface_hover());
    }
    draw_close(hdc, l.close_btn, if app.ui.hover_close { text_primary() } else { text_muted() });

    draw_preview(hdc, app, l.preview, l.meta);
    draw_list(hdc, app, &l);
    draw_footer(hdc, app, &l);
}

unsafe fn fill(hdc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        let brush: HBRUSH = CreateSolidBrush(color);
        let _ = FillRect(hdc, &rect, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

fn draw_pill(hdc: HDC, rect: RECT, label: &str, font: HFONT, hover: bool) {
    win::fill_round_rect(hdc, rect, scale(8, 96), if hover { surface_hover() } else { surface() });
    win::stroke_round_rect(hdc, rect, scale(8, 96), border());
    win::text(
        hdc,
        label,
        rect,
        font,
        text_primary(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

fn draw_close(hdc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        let pen: HPEN = CreatePen(PS_SOLID, scale(1, 96).max(1), color);
        let old = SelectObject(hdc, HGDIOBJ(pen.0));
        let pad = scale(9, 96);
        let _ = MoveToEx(hdc, rect.left + pad, rect.top + pad, None);
        let _ = LineTo(hdc, rect.right - pad, rect.bottom - pad);
        let _ = MoveToEx(hdc, rect.right - pad, rect.top + pad, None);
        let _ = LineTo(hdc, rect.left + pad, rect.bottom - pad);
        SelectObject(hdc, old);
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

fn draw_preview(hdc: HDC, app: &mut App, rect: RECT, meta_rect: RECT) {
    win::fill_round_rect(hdc, rect, scale(12, app.dpi), preview_bg());
    win::stroke_round_rect(hdc, rect, scale(12, app.dpi), border());

    if app.history.entries.is_empty() {
        win::text(
            hdc,
            "Take a screenshot with Win+Shift+S",
            rect,
            app.fonts.body,
            text_muted(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        return;
    }

    if app.ui.selected >= app.history.entries.len() {
        app.ui.selected = app.history.entries.len() - 1;
    }
    let entry = &app.history.entries[app.ui.selected];
    let path = entry.path.clone();
    let meta = format!(
        "{}   ·   {}×{}   ·   PNG {:.1} KB",
        entry.created.format("%Y-%m-%d %H:%M:%S"),
        entry.width,
        entry.height,
        entry.png_bytes as f64 / 1024.0
    );

    if app
        .ui
        .preview
        .as_ref()
        .is_none_or(|preview| preview.path != path)
    {
        app.ui.preview = PreviewImage::load(&path);
    }

    if let Some(preview) = app.ui.preview.as_ref() {
        let pad = scale(10, app.dpi);
        let avail_w = (rect.right - rect.left - 2 * pad).max(1);
        let avail_h = (rect.bottom - rect.top - 2 * pad).max(1);
        let scale_factor = (avail_w as f32 / preview.width as f32)
            .min(avail_h as f32 / preview.height as f32);
        let dw = (preview.width as f32 * scale_factor).round() as i32;
        let dh = (preview.height as f32 * scale_factor).round() as i32;
        let dx = rect.left + (rect.right - rect.left - dw) / 2;
        let dy = rect.top + (rect.bottom - rect.top - dh) / 2;

        unsafe {
            SetStretchBltMode(hdc, HALFTONE);
            let _ = StretchDIBits(
                hdc,
                dx,
                dy,
                dw,
                dh,
                0,
                0,
                preview.width,
                preview.height,
                Some(preview.bits),
                &preview.bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }

    win::text(
        hdc,
        &meta,
        meta_rect,
        app.fonts.small,
        text_muted(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

fn draw_list(hdc: HDC, app: &mut App, l: &Layout) {
    let list_h = l.list.bottom - l.list.top;
    let total = if app.history.entries.is_empty() {
        0
    } else {
        app.history.entries.len() as i32 * (l.card_h + l.gap) - l.gap
    };

    if app.history.entries.is_empty() {
        win::text(
            hdc,
            "No screenshots yet",
            l.list,
            app.fonts.body,
            text_muted(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        return;
    }

    let saved = unsafe { SaveDC(hdc) };
    unsafe {
        let _ = IntersectClipRect(hdc, l.list.left, l.list.top, l.list.right, l.list.bottom);
    }

    let display_format = app.settings.auto_copy_format.display_format();
    let scp_target = app.settings.scp_target();
    for (index, entry) in app.history.entries.iter().enumerate() {
        let top = l.list.top + index as i32 * (l.card_h + l.gap) - app.ui.scroll;
        if top + l.card_h <= l.list.top || top >= l.list.bottom {
            continue;
        }

        let card = win::rect(l.list.left, top, l.card_w, l.card_h);
        let selected = index == app.ui.selected;
        let hover = app.ui.hover_card == Some(index);
        let fill_color = if selected {
            surface_selected()
        } else if hover {
            surface_hover()
        } else {
            surface()
        };
        win::fill_round_rect(hdc, card, scale(10, app.dpi), fill_color);
        win::stroke_round_rect(hdc, card, scale(10, app.dpi), border());

        if selected {
            let accent = win::rect(card.left, card.top + scale(18, app.dpi), scale(3, app.dpi), card.bottom - card.top - scale(36, app.dpi));
            win::fill_round_rect(hdc, accent, scale(2, app.dpi), accent_color());
        }

        let time_rect = win::rect(card.right - scale(72, app.dpi), card.top + scale(8, app.dpi), scale(58, app.dpi), scale(14, app.dpi));
        win::text(
            hdc,
            &entry.created.format("%H:%M:%S").to_string(),
            time_rect,
            app.fonts.small,
            text_muted(),
            DT_RIGHT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
        );

        let text = entry.preview_text(display_format, scp_target).replace('\n', " ");
        let chars_per_line = 58;
        let max_lines = 3;
        let mut offset = 0;
        for line in 0..max_lines {
            if offset >= text.len() {
                break;
            }
            let end = (offset + chars_per_line).min(text.len());
            let mut chunk = text[offset..end].to_string();
            if line == max_lines - 1 && end < text.len() {
                chunk.push('…');
            }
            let text_rect = win::rect(
                card.left + scale(14, app.dpi),
                card.top + scale(10 + line as i32 * 19, app.dpi),
                card.right - card.left - scale(96, app.dpi),
                scale(16, app.dpi),
            );
            win::text(
                hdc,
                &chunk,
                text_rect,
                app.fonts.mono,
                text_primary(),
                DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
            );
            offset = end;
        }

        draw_copy_icon(
            hdc,
            &card,
            app.dpi,
            if app.ui.hover_copy == Some(index) {
                accent_color()
            } else {
                text_muted()
            },
        );
    }

    if total > list_h {
        unsafe {
            let _ = RestoreDC(hdc, saved);
        }
        draw_scrollbar(hdc, app, l, total);
    } else {
        unsafe {
            let _ = RestoreDC(hdc, saved);
        }
    }
}

fn draw_scrollbar(hdc: HDC, app: &App, l: &Layout, total: i32) {
    let list_h = l.list.bottom - l.list.top;
    let track = win::rect(l.list.right - scale(4, app.dpi), l.list.top, scale(3, app.dpi), list_h);
    win::fill_round_rect(hdc, track, scale(2, app.dpi), surface());
    let thumb_h = ((list_h * list_h) / total).max(scale(24, app.dpi));
    let max_scroll = (total - list_h).max(1);
    let thumb_y = l.list.top + ((l.list.bottom - l.list.top - thumb_h) as f32 * app.ui.scroll as f32 / max_scroll as f32) as i32;
    let thumb = win::rect(track.left, thumb_y, track.right - track.left, thumb_h);
    win::fill_round_rect(hdc, thumb, scale(2, app.dpi), scroll_thumb());
}

fn draw_copy_icon(hdc: HDC, card: &RECT, dpi: u32, color: COLORREF) {
    unsafe {
        let pen: HPEN = CreatePen(PS_SOLID, scale(1, dpi).max(1), color);
        let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        let x = card.right - scale(33, dpi);
        let y = card.bottom - scale(31, dpi);
        let size = scale(11, dpi);
        let back = win::rect(x + scale(4, dpi), y + scale(4, dpi), size, size);
        let front = win::rect(x, y, size, size);
        let _ = RoundRect(hdc, back.left, back.top, back.right, back.bottom, scale(3, dpi), scale(3, dpi));
        let _ = RoundRect(hdc, front.left, front.top, front.right, front.bottom, scale(3, dpi), scale(3, dpi));
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

fn draw_footer(hdc: HDC, app: &App, l: &Layout) {
    let text = if app.ui.status.is_empty() {
        format!(
            "{} screenshot(s)  ·  newest {} kept",
            app.history.entries.len(),
            crate::history::MAX_ITEMS
        )
    } else {
        app.ui.status.clone()
    };

    win::text(
        hdc,
        &text,
        win::rect(
            l.footer.left,
            l.footer.top,
            l.open_folder.left - l.footer.left - scale(8, app.dpi),
            l.footer.bottom - l.footer.top,
        ),
        app.fonts.small,
        text_muted(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    win::text(
        hdc,
        "Open folder",
        l.open_folder,
        app.fonts.small,
        if app.ui.hover_folder {
            text_primary()
        } else {
            text_muted()
        },
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}

fn bg() -> COLORREF {
    win::rgb(30, 30, 30)
}
fn surface() -> COLORREF {
    win::rgb(43, 43, 43)
}
fn surface_hover() -> COLORREF {
    win::rgb(53, 53, 53)
}
fn surface_selected() -> COLORREF {
    win::rgb(59, 59, 59)
}
fn preview_bg() -> COLORREF {
    win::rgb(22, 22, 22)
}
fn border() -> COLORREF {
    win::rgb(58, 58, 58)
}
fn text_primary() -> COLORREF {
    win::rgb(238, 238, 238)
}
fn text_muted() -> COLORREF {
    win::rgb(150, 150, 150)
}
fn accent_color() -> COLORREF {
    win::rgb(164, 132, 255)
}
fn scroll_thumb() -> COLORREF {
    win::rgb(95, 95, 95)
}
