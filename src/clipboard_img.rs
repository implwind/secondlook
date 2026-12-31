use image::RgbaImage;

#[cfg(windows)]
pub fn copy_rgba_to_clipboard(img: &RgbaImage) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    }

    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return Err("empty image".to_string());
    }
    let stride = ((w * 3 + 3) / 4) * 4;
    let total = 40 + stride * h;
    let mut buf = vec![0u8; total];
    buf[0..4].copy_from_slice(&40u32.to_le_bytes());
    buf[4..8].copy_from_slice(&(w as i32).to_le_bytes());
    buf[8..12].copy_from_slice(&(h as i32).to_le_bytes());
    buf[12..14].copy_from_slice(&1u16.to_le_bytes());
    buf[14..16].copy_from_slice(&24u16.to_le_bytes());
    buf[20..24].copy_from_slice(&((stride * h) as u32).to_le_bytes());
    for src_y in 0..h {
        let dst_row = 40 + (h - 1 - src_y) * stride;
        for x in 0..w {
            let p = img.get_pixel(x as u32, src_y as u32).0;
            let o = dst_row + x * 3;
            buf[o] = p[2];
            buf[o + 1] = p[1];
            buf[o + 2] = p[0];
        }
    }
    unsafe {
        let mem = GlobalAlloc(0x0042, total);
        if mem.is_null() {
            return Err("GlobalAlloc failed".into());
        }
        let dst = GlobalLock(mem);
        if dst.is_null() {
            GlobalFree(mem);
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(buf.as_ptr(), dst as *mut u8, total);
        GlobalUnlock(mem);
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(mem);
            return Err("OpenClipboard failed".into());
        }
        EmptyClipboard();
        let prev = SetClipboardData(8, mem);
        CloseClipboard();
        if prev.is_null() {
            GlobalFree(mem);
            return Err("SetClipboardData failed".into());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn copy_rgba_to_clipboard(_img: &RgbaImage) -> Result<(), String> {
    Err("clipboard image copy is Windows-only".to_string())
}

#[cfg(windows)]
#[cfg(test)]
pub fn has_clipboard_dib() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsClipboardFormatAvailable(format: u32) -> i32;
    }
    unsafe { IsClipboardFormatAvailable(8) != 0 }
}

#[cfg(not(windows))]
#[cfg(test)]
pub fn has_clipboard_dib() -> bool {
    false
}
