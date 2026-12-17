use arboard::Clipboard;
use std::thread;
use std::time::Duration;

pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

pub fn read_image(clipboard: &mut Option<Clipboard>) -> Option<CapturedImage> {
    for attempt in 0..5 {
        if clipboard.is_none() {
            *clipboard = Clipboard::new().ok();
        }

        if let Some(cb) = clipboard.as_mut() {
            match cb.get_image() {
                Ok(image) => {
                    let width = image.width as u32;
                    let height = image.height as u32;
                    let png = crate::history::encode_png(&image.bytes, width, height).ok()?;
                    return Some(CapturedImage { width, height, png });
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(40));
                }
            }
        } else if attempt < 4 {
            thread::sleep(Duration::from_millis(40));
        }
    }
    None
}

pub fn set_text(clipboard: &mut Option<Clipboard>, text: &str) -> bool {
    for _ in 0..5 {
        if clipboard.is_none() {
            *clipboard = Clipboard::new().ok();
        }

        if let Some(cb) = clipboard.as_mut() {
            if cb.set_text(text).is_ok() {
                return true;
            }
        }
        thread::sleep(Duration::from_millis(40));
    }
    false
}

/// Where the image on the clipboard came from, judged by the program that put it there.
#[derive(Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// A screenshot tool, or no owner at all (the Print Screen key).
    Screenshot,
    /// Any other program, e.g. a browser or an image viewer. Holds its exe name if known.
    Copied(Option<String>),
}

/// Programs whose clipboard images count as screenshots (lowercase exe names).
const SCREENSHOT_TOOLS: &[&str] = &[
    "snippingtool.exe",
    "screenclippinghost.exe",
    "screensketch.exe",
    "sharex.exe",
    "greenshot.exe",
    "lightshot.exe",
    "flameshot.exe",
    "snagit32.exe",
    "snagit.exe",
    "snagiteditor.exe",
    "picpick.exe",
    "screenpresso.exe",
];

/// Classifies a clipboard owner: `None` means the clipboard has no owner window.
pub fn classify_owner(owner: Option<Option<String>>) -> ImageSource {
    match owner {
        None => ImageSource::Screenshot,
        Some(Some(exe)) if SCREENSHOT_TOOLS.contains(&exe.as_str()) => ImageSource::Screenshot,
        Some(exe) => ImageSource::Copied(exe),
    }
}

/// The current clipboard owner: `None` if there is no owner window, otherwise the owning
/// program's lowercase exe name if it can be read.
#[cfg(windows)]
pub fn owner_exe() -> Option<Option<String>> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::DataExchange::GetClipboardOwner;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    use windows::core::PWSTR;

    let hwnd = unsafe { GetClipboardOwner() }.ok()?;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return Some(None);
    }
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return Some(None);
    };
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let read = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    let _ = unsafe { CloseHandle(process) };
    if read.is_err() {
        return Some(None);
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    let exe = path.rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
    Some(Some(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_tools_and_print_screen_count() {
        assert_eq!(classify_owner(None), ImageSource::Screenshot);
        assert_eq!(
            classify_owner(Some(Some("snippingtool.exe".into()))),
            ImageSource::Screenshot
        );
        assert_eq!(classify_owner(Some(Some("sharex.exe".into()))), ImageSource::Screenshot);
    }

    #[test]
    fn other_programs_are_copied_images() {
        assert_eq!(
            classify_owner(Some(Some("chrome.exe".into()))),
            ImageSource::Copied(Some("chrome.exe".into()))
        );
        assert_eq!(classify_owner(Some(None)), ImageSource::Copied(None));
    }
}
