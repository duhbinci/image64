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
