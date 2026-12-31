use image::{DynamicImage, RgbaImage};

fn luma_gray(src: &RgbaImage, max_side: u32) -> (usize, usize, Vec<f32>) {
    let (tw, th) = crate::analysis::fit_within(src.width(), src.height(), max_side, max_side);
    let small = image::imageops::thumbnail(src, tw, th);
    let (w, h) = (tw as usize, th as usize);
    let mut v = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let p = small.get_pixel(x as u32, y as u32).0;
            v.push((0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0);
        }
    }
    (w, h, v)
}

fn radon(pts: &[(f32, f32)], deg: f32, cx: f32, cy: f32) -> u64 {
    let (sa, ca) = deg.to_radians().sin_cos();
    let mut bins = [0u32; 700];
    for &(x, y) in pts {
        let p = -(x - cx) * sa + (y - cy) * ca;
        let b = ((p / 2.0) as i32 + 350).clamp(0, 699) as usize;
        bins[b] += 1;
    }
    bins.iter().map(|&c| (c as u64) * (c as u64)).sum()
}

pub fn detect_horizon_tilt(src: &RgbaImage) -> Option<f32> {
    let (w, h, lum) = luma_gray(src, 800);
    if w < 64 || h < 64 {
        return None;
    }
    let mut edges: Vec<(f32, f32, f32)> = Vec::new();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let gx = (lum[y * w + x + 1] - lum[y * w + x - 1]).abs();
            let gy = (lum[(y + 1) * w + x] - lum[(y - 1) * w + x]).abs();
            if gy > gx * 1.2 {
                edges.push((x as f32, y as f32, gy));
            }
        }
    }
    if edges.len() < 300 {
        return None;
    }
    let mut st: Vec<f32> = edges.iter().map(|e| e.2).collect();
    st.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let thr = st[st.len() * 3 / 4].max(0.02);
    let pts: Vec<(f32, f32)> = edges.iter().filter(|e| e.2 >= thr).map(|e| (e.0, e.1)).collect();
    if pts.len() < 200 {
        return None;
    }
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    let mut best_a = 0.0f32;
    let mut best_s = 0u64;
    let mut sum_s = 0f64;
    let mut n_s = 0u64;
    let mut a = -12.0f32;
    while a <= 12.001 {
        let s = radon(&pts, a, cx, cy);
        sum_s += s as f64;
        n_s += 1;
        if s > best_s {
            best_s = s;
            best_a = a;
        }
        a += 0.2;
    }
    let mean_s = sum_s / n_s.max(1) as f64;
    let coarse = best_a;
    let mut r = coarse - 0.3;
    while r <= coarse + 0.3001 {
        let s = radon(&pts, r, cx, cy);
        if s > best_s {
            best_s = s;
            best_a = r;
        }
        r += 0.05;
    }
    if mean_s <= 0.0 || (best_s as f64) < mean_s * 1.08 {
        return None;
    }
    Some(best_a)
}

fn inner_wh(nw: u32, nh: u32, rad: f32) -> (u32, u32) {
    if rad.abs() < 1e-6 {
        return (nw, nh);
    }
    let (w, h) = (nw as f32, nh as f32);
    let c = rad.cos().abs();
    let s = rad.sin().abs();
    let d = c * c - s * s;
    let (mut ow, mut oh) = if d.abs() > 1e-4 {
        ((w * c - h * s) / d, (h * c - w * s) / d)
    } else {
        (w / (c + s), h / (c + s))
    };
    if ow <= 4.0 || oh <= 4.0 {
        ow = w / (c + s).max(1.0);
        oh = h / (c + s).max(1.0);
    }
    for _ in 0..8 {
        if c * ow + s * oh <= w && s * ow + c * oh <= h {
            break;
        }
        ow *= 0.999;
        oh *= 0.999;
    }
    let wi = (((ow - 0.5).max(2.0)).floor() as u32 & !1).min(nw);
    let hi = (((oh - 0.5).max(2.0)).floor() as u32 & !1).min(nh);
    (wi, hi)
}

fn sample_u8(src: &RgbaImage, sx: f32, sy: f32) -> [u8; 4] {
    let (w, h) = (src.width(), src.height());
    let sx = sx.clamp(0.0, (w - 1) as f32);
    let sy = sy.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
    let p00 = src.get_pixel(x0, y0).0;
    let p10 = src.get_pixel(x1, y0).0;
    let p01 = src.get_pixel(x0, y1).0;
    let p11 = src.get_pixel(x1, y1).0;
    let mut out = [0u8; 4];
    for c in 0..4 {
        let t = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
        let b = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
        out[c] = (t * (1.0 - fy) + b * fy).round().clamp(0.0, 255.0) as u8;
    }
    out
}

pub fn rotate_rgba_crop(src: &RgbaImage, deg: f32) -> RgbaImage {
    if deg.abs() < 1e-4 {
        return src.clone();
    }
    let (sw, sh) = (src.width(), src.height());
    let rad = deg.to_radians();
    let (ow, oh) = inner_wh(sw, sh, rad);
    let mut out = RgbaImage::new(ow, oh);
    let (c, s) = (rad.cos(), rad.sin());
    let (cxs, cys) = ((sw as f32 - 1.0) * 0.5, (sh as f32 - 1.0) * 0.5);
    let (cxd, cyd) = ((ow as f32 - 1.0) * 0.5, (oh as f32 - 1.0) * 0.5);
    for y in 0..oh {
        for x in 0..ow {
            let (dx, dy) = (x as f32 - cxd, y as f32 - cyd);
            let px = sample_u8(src, c * dx - s * dy + cxs, s * dx + c * dy + cys);
            out.put_pixel(x, y, image::Rgba(px));
        }
    }
    out
}

fn samp16(v: &[u16], w: u32, h: u32, ch: usize, chn: usize, sx: f32, sy: f32) -> f32 {
    let sx = sx.clamp(0.0, (w - 1) as f32);
    let sy = sy.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
    let at = |x: u32, y: u32| -> f32 { v.get(((y * w + x) as usize) * chn + ch).copied().unwrap_or(0) as f32 };
    let t = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let b = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    t * (1.0 - fy) + b * fy
}

pub fn rotate_rgb16(src: &[u16], w: u32, h: u32, deg: f32) -> (Vec<u16>, u32, u32) {
    if deg.abs() < 1e-4 {
        return (src.to_vec(), w, h);
    }
    let rad = deg.to_radians();
    let (ow, oh) = inner_wh(w, h, rad);
    let (c, s) = (rad.cos(), rad.sin());
    let (cxs, cys) = ((w as f32 - 1.0) * 0.5, (h as f32 - 1.0) * 0.5);
    let (cxd, cyd) = ((ow as f32 - 1.0) * 0.5, (oh as f32 - 1.0) * 0.5);
    let mut out = vec![0u16; (ow * oh * 3) as usize];
    for y in 0..oh {
        for x in 0..ow {
            let (dx, dy) = (x as f32 - cxd, y as f32 - cyd);
            let (sx, sy) = (c * dx - s * dy + cxs, s * dx + c * dy + cys);
            for ch in 0..3 {
                let val = samp16(src, w, h, ch, 3, sx, sy);
                out[((y * ow + x) * 3 + ch as u32) as usize] = val.round().clamp(0.0, 65535.0) as u16;
            }
        }
    }
    (out, ow, oh)
}

pub fn rotate_hi(src: &crate::full_res::HiBuf, deg: f32) -> crate::full_res::HiBuf {
    let (rgb, ow, oh) = rotate_rgb16(&src.rgb, src.w, src.h, deg);
    let alpha = src.alpha.as_ref().map(|al| {
        let mut out = vec![0u16; (ow * oh) as usize];
        let rad = deg.to_radians();
        let (c, s) = (rad.cos(), rad.sin());
        let (cxs, cys) = ((src.w as f32 - 1.0) * 0.5, (src.h as f32 - 1.0) * 0.5);
        let (cxd, cyd) = ((ow as f32 - 1.0) * 0.5, (oh as f32 - 1.0) * 0.5);
        for y in 0..oh {
            for x in 0..ow {
                let (dx, dy) = (x as f32 - cxd, y as f32 - cyd);
                let (sx, sy) = (c * dx - s * dy + cxs, s * dx + c * dy + cys);
                out[(y * ow + x) as usize] = samp16(al, src.w, src.h, 0, 1, sx, sy).round().clamp(0.0, 65535.0) as u16;
            }
        }
        out
    });
    crate::full_res::HiBuf { w: ow, h: oh, rgb, alpha }
}

pub fn straighten_dynamic(img: &DynamicImage, deg: f32) -> DynamicImage {
    if deg.abs() < 1e-4 {
        return img.clone();
    }
    match img {
        DynamicImage::ImageRgb16(buf) => {
            let hi = crate::full_res::HiBuf { w: buf.width(), h: buf.height(), rgb: buf.as_raw().clone(), alpha: None };
            let r = rotate_hi(&hi, deg);
            image::ImageBuffer::from_raw(r.w, r.h, r.rgb).map(DynamicImage::ImageRgb16).unwrap_or_else(|| img.clone())
        }
        DynamicImage::ImageRgba16(buf) => {
            let raw = buf.as_raw();
            let mut rgb = Vec::with_capacity((buf.width() * buf.height() * 3) as usize);
            let mut al = Vec::with_capacity((buf.width() * buf.height()) as usize);
            for p in raw.chunks_exact(4) {
                rgb.extend_from_slice(&p[..3]);
                al.push(p[3]);
            }
            let hi = crate::full_res::HiBuf { w: buf.width(), h: buf.height(), rgb, alpha: Some(al) };
            let r = rotate_hi(&hi, deg);
            let mut out = Vec::with_capacity(r.rgb.len() / 3 * 4);
            if let Some(al) = &r.alpha {
                for i in 0..al.len() {
                    out.extend_from_slice(&[r.rgb[i * 3], r.rgb[i * 3 + 1], r.rgb[i * 3 + 2], al[i]]);
                }
            }
            image::ImageBuffer::from_raw(r.w, r.h, out).map(DynamicImage::ImageRgba16).unwrap_or_else(|| img.clone())
        }
        other => DynamicImage::ImageRgba8(rotate_rgba_crop(&other.to_rgba8(), deg)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_straightens_tilted_horizon() {
        for &tilt in &[4.2f32, -3.5f32] {
            let mut img = RgbaImage::from_pixel(800, 500, image::Rgba([30, 40, 210, 255]));
            let slope = tilt.to_radians().tan();
            for y in 0..500 {
                for x in 0..800u32 {
                    if y as f32 > 250.0 + (x as f32 - 400.0) * slope {
                        img.put_pixel(x, y, image::Rgba([215, 210, 30, 255]));
                    }
                }
            }
            let d = detect_horizon_tilt(&img).expect("horizon must be found");
            assert!((d - tilt).abs() < 0.4, "expected {}, got {}", tilt, d);
            let out = rotate_rgba_crop(&img, d);
            let edge_y = |x: u32| -> f32 {
                for y in 1..out.height() {
                    if out.get_pixel(x, y - 1)[0].abs_diff(out.get_pixel(x, y)[0]) > 60 {
                        return y as f32;
                    }
                }
                -1.0
            };
            let (ly, ry) = (edge_y(60), edge_y(out.width() - 60));
            assert!(ly > 0.0 && (ly - ry).abs() < 4.0, "ly={} ry={}", ly, ry);
        }
    }
}

#[cfg(test)]
mod repeat_cycle_tests {
    use super::*;

    #[test]
    fn ten_straighten_reset_cycles_never_crop_or_degrade_original() {
        let clean = RgbaImage::from_fn(800, 500, |x, y| {
            image::Rgba([(x % 251) as u8, (y % 251) as u8, ((x + y) % 251) as u8, 255])
        });
        let mut expected_rot_size = None;
        for _cycle in 0..10 {
            let rot = rotate_rgba_crop(&clean, 5.0);
            let sz = (rot.width(), rot.height());
            if let Some(prev) = expected_rot_size {
                assert_eq!(sz, prev, "straighten output size must be constant from clean source");
            }
            expected_rot_size = Some(sz);
            let reset = rotate_rgba_crop(&clean, 0.0);
            assert_eq!((reset.width(), reset.height()), (800, 500));
            assert_eq!(reset, clean, "reset pixels must equal original bit-for-bit");
        }
        let src16 = vec![12345u16; 800 * 500 * 3];
        let (out16, w16, h16) = rotate_rgb16(&src16, 800, 500, 0.0);
        assert_eq!((w16, h16), (800, 500));
        assert_eq!(out16, src16);
    }
}
