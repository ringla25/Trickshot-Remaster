//! The desktop's clipboard, for room codes.

#[cfg(not(windows))]
mod system {
    use std::io::Write;
    use std::process::{Command, Stdio};

    pub fn copy(s: &str) -> bool {
        [&["wl-copy"][..], &["xclip", "-selection", "clipboard"], &["xsel", "-ib"]].iter().any(|c| {
            let Ok(mut p) = Command::new(c[0]).args(&c[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
            let sent = p.stdin.take().is_some_and(|mut i| i.write_all(s.as_bytes()).is_ok());
            // The tool goes to the background by itself once it holds the text.
            sent && p.wait().is_ok_and(|s| s.success())
        })
    }
    pub fn paste() -> Option<String> {
        [&["wl-paste", "-n"][..], &["xclip", "-selection", "clipboard", "-o"], &["xsel", "-ob"]].iter().find_map(|c| {
            let o = Command::new(c[0]).args(&c[1..]).stderr(Stdio::null()).output().ok()?;
            o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
        })
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(w: Handle) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(kind: u32, h: Handle) -> Handle;
        fn GetClipboardData(kind: u32) -> Handle;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, n: usize) -> Handle;
        fn GlobalLock(h: Handle) -> *mut u16;
        fn GlobalUnlock(h: Handle) -> i32;
        fn GlobalSize(h: Handle) -> usize;
    }
    const UNICODE: u32 = 13;
    const MOVEABLE: u32 = 2;

    pub fn copy(s: &str) -> bool {
        let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
        // SAFETY: the block is as long as `w`; after SetClipboardData Windows owns it.
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let h = GlobalAlloc(MOVEABLE, w.len() * 2);
            let p = GlobalLock(h);
            let ok = !p.is_null() && {
                p.copy_from_nonoverlapping(w.as_ptr(), w.len());
                GlobalUnlock(h);
                !SetClipboardData(UNICODE, h).is_null()
            };
            CloseClipboard();
            ok
        }
    }
    pub fn paste() -> Option<String> {
        // SAFETY: reads no further than the block's own size, while the clipboard is held open.
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let h = GetClipboardData(UNICODE);
            let p = if h.is_null() { std::ptr::null_mut() } else { GlobalLock(h) };
            let s = (!p.is_null()).then(|| {
                let all = std::slice::from_raw_parts(p, (GlobalSize(h) / 2).min(4096));
                let s = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or_default());
                GlobalUnlock(h);
                s
            });
            CloseClipboard();
            s
        }
    }
}
pub use system::{copy, paste};
