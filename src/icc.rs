#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    type HProfile = *mut c_void;
    type HTransform = *mut c_void;

    #[repr(C)]
    struct RawProfile {
        dw_type: u32,
        data: *mut c_void,
        size: u32,
    }

    const PROFILE_MEMBUFFER: u32 = 2;
    const PROFILE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    const BM_16B_RGB: u32 = 0x000A;
    const INTENT_RELATIVE_COLORIMETRIC: u32 = 1;
    const BEST_MODE: u32 = 0x0003;

    #[link(name = "mscms")]
    unsafe extern "system" {
        fn OpenColorProfileW(
            profile: *mut RawProfile,
            desired_access: u32,
            share_mode: u32,
            creation_mode: u32,
        ) -> HProfile;
        fn CloseColorProfile(profile: HProfile) -> i32;
        fn CreateMultiProfileTransform(
            profiles: *const HProfile,
            count: u32,
            intents: *const u32,
            intent_count: u32,
            flags: u32,
            preferred_cmm: u32,
        ) -> HTransform;
        fn DeleteColorTransform(transform: HTransform) -> i32;
        fn TranslateBitmapBits(
            transform: HTransform,
            src: *mut c_void,
            src_format: u32,
            width: u32,
            height: u32,
            src_stride: u32,
            dst: *mut c_void,
            dst_format: u32,
            dst_stride: u32,
            callback: *const c_void,
            callback_data: isize,
        ) -> i32;
        fn GetColorDirectoryW(machine: *const u16, buffer: *mut u16, size: *mut u32) -> i32;
    }

    struct ProfileGuard(HProfile);
    impl Drop for ProfileGuard {
        fn drop(&mut self) {
            unsafe {
                CloseColorProfile(self.0);
            }
        }
    }

    struct TransformGuard(HTransform);
    impl Drop for TransformGuard {
        fn drop(&mut self) {
            unsafe {
                DeleteColorTransform(self.0);
            }
        }
    }

    fn srgb_profile_path() -> PathBuf {
        unsafe {
            let mut size: u32 = 0;
            GetColorDirectoryW(std::ptr::null(), std::ptr::null_mut(), &mut size);
            if size > 0 && size < 32768 {
                let mut buf = vec![0u16; size as usize];
                if GetColorDirectoryW(std::ptr::null(), buf.as_mut_ptr(), &mut size) != 0 {
                    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    let dir = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
                    let p = dir.join("sRGB Color Space Profile.icm");
                    if p.exists() {
                        return p;
                    }
                }
            }
        }
        PathBuf::from(r"C:\Windows\System32\spool\drivers\color\sRGB Color Space Profile.icm")
    }

    pub fn srgb_icc_bytes() -> Option<Vec<u8>> {
        static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();
        BYTES
            .get_or_init(|| std::fs::read(srgb_profile_path()).ok())
            .clone()
    }

    pub fn convert_rgb16_to_srgb(icc: &[u8], rgb: &[u16], w: u32, h: u32) -> Option<Vec<u16>> {
        if icc.len() < 128 || w == 0 || h == 0 {
            return None;
        }
        if icc.get(16..20) != Some(b"RGB ") {
            return None;
        }
        let count = (w as usize).checked_mul(h as usize)?.checked_mul(3)?;
        if rgb.len() < count || icc.len() > u32::MAX as usize || count > (u32::MAX as usize / 2) {
            return None;
        }
        let tight_stride = w.checked_mul(6)?;
        let stride_bytes = (tight_stride + 3) & !3;

        let mut src_desc = RawProfile {
            dw_type: PROFILE_MEMBUFFER,
            data: icc.as_ptr() as *mut c_void,
            size: icc.len() as u32,
        };
        let src_h = unsafe { OpenColorProfileW(&mut src_desc, PROFILE_READ, 0, OPEN_EXISTING) };
        if src_h.is_null() {
            return None;
        }
        let src_guard = ProfileGuard(src_h);

        let srgb_bytes = srgb_icc_bytes()?;
        if srgb_bytes.len() < 128 || srgb_bytes.len() > u32::MAX as usize {
            return None;
        }
        let mut dst_desc = RawProfile {
            dw_type: PROFILE_MEMBUFFER,
            data: srgb_bytes.as_ptr() as *mut c_void,
            size: srgb_bytes.len() as u32,
        };
        let dst_h = unsafe { OpenColorProfileW(&mut dst_desc, PROFILE_READ, 0, OPEN_EXISTING) };
        if dst_h.is_null() {
            return None;
        }
        let dst_guard = ProfileGuard(dst_h);

        let handles = [src_guard.0, dst_guard.0];
        let intents = [INTENT_RELATIVE_COLORIMETRIC];
        let xform = unsafe {
            CreateMultiProfileTransform(handles.as_ptr(), 2, intents.as_ptr(), 1, BEST_MODE, 0)
        };
        if xform.is_null() {
            return None;
        }
        let xform_guard = TransformGuard(xform);

        let mut out = vec![0u16; count];
        if stride_bytes == tight_stride {
            let ok = unsafe {
                TranslateBitmapBits(
                    xform_guard.0,
                    rgb.as_ptr() as *mut c_void,
                    BM_16B_RGB,
                    w,
                    h,
                    stride_bytes,
                    out.as_mut_ptr() as *mut c_void,
                    BM_16B_RGB,
                    stride_bytes,
                    std::ptr::null(),
                    0,
                )
            };
            return if ok == 0 { None } else { Some(out) };
        }

        let padded_row_u16 = (stride_bytes / 2) as usize;
        let tight_row_u16 = (tight_stride / 2) as usize;
        let mut src_padded = vec![0u16; padded_row_u16 * h as usize];
        let mut dst_padded = vec![0u16; padded_row_u16 * h as usize];
        for y in 0..h as usize {
            src_padded[y * padded_row_u16..y * padded_row_u16 + tight_row_u16]
                .copy_from_slice(&rgb[y * tight_row_u16..(y + 1) * tight_row_u16]);
        }
        let ok = unsafe {
            TranslateBitmapBits(
                xform_guard.0,
                src_padded.as_mut_ptr() as *mut c_void,
                BM_16B_RGB,
                w,
                h,
                stride_bytes,
                dst_padded.as_mut_ptr() as *mut c_void,
                BM_16B_RGB,
                stride_bytes,
                std::ptr::null(),
                0,
            )
        };
        if ok == 0 {
            return None;
        }
        for y in 0..h as usize {
            out[y * tight_row_u16..(y + 1) * tight_row_u16].copy_from_slice(
                &dst_padded[y * padded_row_u16..y * padded_row_u16 + tight_row_u16],
            );
        }
        Some(out)
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn srgb_icc_bytes() -> Option<Vec<u8>> {
        None
    }

    pub fn convert_rgb16_to_srgb(
        _icc: &[u8],
        _rgb: &[u16],
        _w: u32,
        _h: u32,
    ) -> Option<Vec<u16>> {
        None
    }
}

pub fn srgb_icc_bytes() -> Option<Vec<u8>> {
    platform::srgb_icc_bytes()
}

pub fn to_srgb_in_place(icc: &[u8], rgb: &mut Vec<u16>, w: u32, h: u32) -> bool {
    if icc.is_empty() || icc.get(16..20) != Some(b"RGB ") {
        return false;
    }
    if let Some(converted) = platform::convert_rgb16_to_srgb(icc, rgb, w, h) {
        *rgb = converted;
        true
    } else {
        false
    }
}
