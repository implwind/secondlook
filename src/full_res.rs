use std::sync::{Arc, OnceLock};

use eframe::egui::TextureId;
use eframe::egui::epaint::mutex::RwLock;
use eframe::egui_wgpu::{self, RenderState, wgpu};
use half::f16;
use image::RgbaImage;
use rayon::prelude::*;

fn u16_to_lin() -> &'static [f32; 65536] {
    static LUT: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut lut = Box::new([0.0f32; 65536]);
        for (i, v) in lut.iter_mut().enumerate() {
            let s = i as f32 / 65535.0;
            *v = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
        }
        lut
    })
    .as_ref()
}

fn f16_to_lin() -> &'static [f32; 65536] {
    static LUT: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut lut = Box::new([0.0f32; 65536]);
        for (i, v) in lut.iter_mut().enumerate() {
            let g = f16::from_bits(i as u16).to_f32().clamp(0.0, 1.0);
            *v = if g <= 0.04045 {
                g / 12.92
            } else {
                ((g + 0.055) / 1.055).powf(2.4)
            };
        }
        lut
    })
    .as_ref()
}

fn lin_to_srgb(lin: f32) -> f32 {
    let v = lin.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn u16_to_f16_lut() -> &'static [u16; 65536] {
    static LUT: OnceLock<Box<[u16; 65536]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut lut = Box::new([0u16; 65536]);
        for (i, v) in lut.iter_mut().enumerate() {
            *v = f16::from_f32(i as f32 / 65535.0).to_bits();
        }
        lut
    })
    .as_ref()
}

fn lin_to_srgb_f16_lut() -> &'static [u16; 16385] {
    static LUT: OnceLock<Box<[u16; 16385]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut lut = Box::new([0u16; 16385]);
        for (idx, v) in lut.iter_mut().enumerate() {
            let lin = idx as f32 / 16384.0;
            *v = f16::from_f32(lin_to_srgb(lin)).to_bits();
        }
        lut
    })
    .as_ref()
}

fn f16_to_f32_lut() -> &'static [f32; 65536] {
    static LUT: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut lut = Box::new([0.0f32; 65536]);
        for (i, v) in lut.iter_mut().enumerate() {
            *v = f16::from_bits(i as u16).to_f32();
        }
        lut
    })
    .as_ref()
}

#[inline(always)]
fn pack_lins(lut: &[u16], lin: f32) -> u16 {
    let idx = (lin.max(0.0).min(1.0) * 16384.0 + 0.5) as usize;
    lut[idx]
}

pub fn fit_dims(w: u32, h: u32, max_side: u32) -> (u32, u32) {
    if w == 0 || h == 0 || max_side == 0 {
        return (1, 1);
    }
    if w <= max_side && h <= max_side {
        return (w, h);
    }
    let scale = (max_side as f64 / w as f64).min(max_side as f64 / h as f64);
    let tw = ((w as f64 * scale).round() as u32).clamp(1, max_side);
    let th = ((h as f64 * scale).round() as u32).clamp(1, max_side);
    (tw, th)
}

pub struct HiBuf {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u16>,
    pub alpha: Option<Vec<u16>>,
}

impl HiBuf {
    pub fn sample_u8(&self, u: f32, v: f32) -> [u8; 3] {
        let w = self.w.max(1);
        let h = self.h.max(1);
        let x = ((u * w as f32) as i64).clamp(0, w as i64 - 1) as usize;
        let y = ((v * h as f32) as i64).clamp(0, h as i64 - 1) as usize;
        let idx = (y * w as usize + x) * 3;
        if idx + 2 >= self.rgb.len() {
            return [0, 0, 0];
        }
        [
            ((self.rgb[idx] as u32 * 255 + 32767) / 65535) as u8,
            ((self.rgb[idx + 1] as u32 * 255 + 32767) / 65535) as u8,
            ((self.rgb[idx + 2] as u32 * 255 + 32767) / 65535) as u8,
        ]
    }

    pub fn rgba8_preview(&self, max_side: u32) -> RgbaImage {
        match self.alpha.as_deref() {
            None => downsample_rgb16_to_rgba8(&self.rgb, self.w, self.h, max_side),
            Some(a) => rgba8_preview_impl(&self.rgb, Some(a), self.w, self.h, max_side),
        }
    }
}

pub fn downsample_rgb16_to_rgba8(src: &[u16], w: u32, h: u32, max_side: u32) -> RgbaImage {
    rgba8_preview_impl(src, None, w, h, max_side)
}

fn rgba8_preview_impl(
    src: &[u16],
    alpha: Option<&[u16]>,
    w: u32,
    h: u32,
    max_side: u32,
) -> RgbaImage {
    let wu = w.max(1);
    let hu = h.max(1);
    let expected = (wu as usize) * (hu as usize) * 3;
    if src.len() < expected {
        return RgbaImage::new(wu, hu);
    }
    let Some(buf) = image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_raw(wu, hu, src[..expected].to_vec())
    else {
        return RgbaImage::new(wu, hu);
    };
    let (pw, ph) = fit_dims(wu, hu, max_side);
    let direct = pw == wu && ph == hu;
    let rgb16 = if direct {
        buf.into_raw()
    } else {
        image::imageops::resize(&buf, pw, ph, image::imageops::FilterType::Triangle).into_raw()
    };
    let (pwu, phu) = (pw as usize, ph as usize);
    let mut out = vec![0u8; pwu * phu * 4];
    out.par_chunks_exact_mut(pwu * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..pwu {
                let si = (y * pwu + x) * 3;
                row[x * 4] = ((rgb16[si] as u32 * 255 + 32767) / 65535) as u8;
                row[x * 4 + 1] = ((rgb16[si + 1] as u32 * 255 + 32767) / 65535) as u8;
                row[x * 4 + 2] = ((rgb16[si + 2] as u32 * 255 + 32767) / 65535) as u8;
                row[x * 4 + 3] = match alpha {
                    Some(al) => {
                        let a16 = if direct {
                            let i = y * wu as usize + x;
                            if i < al.len() { Some(al[i]) } else { None }
                        } else {
                            let wu_us = wu as usize;
                            let hu_us = hu as usize;
                            let y0 = (y * hu_us) / phu;
                            let y1 = (((y + 1) * hu_us + phu - 1) / phu).max(y0 + 1).min(hu_us);
                            let x0 = (x * wu_us) / pwu;
                            let x1 = (((x + 1) * wu_us + pwu - 1) / pwu).max(x0 + 1).min(wu_us);
                            let mut sum = 0u64;
                            let mut cnt = 0u64;
                            for yy in y0..y1 {
                                for xx in x0..x1 {
                                    let i = yy * wu_us + xx;
                                    if i < al.len() {
                                        sum += al[i] as u64;
                                        cnt += 1;
                                    }
                                }
                            }
                            if cnt > 0 { Some((sum / cnt) as u16) } else { None }
                        };
                        match a16 {
                            Some(a) => ((a as u32 * 255 + 32767) / 65535) as u8,
                            None => 255,
                        }
                    }
                    None => 255,
                };
            }
        });
    RgbaImage::from_raw(pw, ph, out).unwrap_or_else(|| RgbaImage::new(pw.max(1), ph.max(1)))
}

pub struct MipLevel {
    pub w: u32,
    pub h: u32,
    pub pitch_bytes: u32,
    pub data: Vec<u16>,
}

pub struct CpuMipChain {
    pub levels: Vec<MipLevel>,
}

impl CpuMipChain {
    pub fn from_rgb16(
        src: &[u16],
        w: u32,
        h: u32,
        max_tex: u32,
        average_linear: bool,
    ) -> Self {
        let max_tex = max_tex.max(1);
        let (mw0, mh0) = fit_dims(w, h, max_tex);
        let wu = w.max(1) as usize;
        let hu = h.max(1) as usize;
        let mut levels: Vec<MipLevel> = Vec::new();
        let alpha_f16 = f16::from_f32(1.0).to_bits();
        let lut = u16_to_lin();
        let u16_f16 = u16_to_f16_lut();
        let slut = lin_to_srgb_f16_lut();
        let flut = f16_to_lin();
        let f2f = f16_to_f32_lut();

        let pitch0 = ((mw0 * 8 + 255) & !255).max(8);
        let u16_stride0 = (pitch0 / 2) as usize;
        let mut data0 = vec![0u16; u16_stride0 * mh0 as usize];
        let mwu = mw0 as usize;
        let mhu = mh0 as usize;
        let direct = mw0 == w.max(1) && mh0 == h.max(1);
        let src_len = src.len();
        data0
            .par_chunks_mut(u16_stride0)
            .enumerate()
            .for_each(|(y, row)| {
                if direct {
                    let sy = y.min(hu.saturating_sub(1));
                    for x in 0..mwu {
                        let sx = x.min(wu.saturating_sub(1));
                        let si = (sy * wu + sx) * 3;
                        if si + 2 < src_len {
                            row[x * 4] = u16_f16[src[si] as usize];
                            row[x * 4 + 1] = u16_f16[src[si + 1] as usize];
                            row[x * 4 + 2] = u16_f16[src[si + 2] as usize];
                        }
                        row[x * 4 + 3] = alpha_f16;
                    }
                } else {
                    let y0 = (y * hu) / mhu;
                    let y1 = (((y + 1) * hu + mhu - 1) / mhu).max(y0 + 1).min(hu);
                    for x in 0..mwu {
                        let x0 = (x * wu) / mwu;
                        let x1 = (((x + 1) * wu + mwu - 1) / mwu).max(x0 + 1).min(wu);
                        let mut r = 0.0f32;
                        let mut g = 0.0f32;
                        let mut b = 0.0f32;
                        let mut n = 0.0f32;
                        for yy in y0..y1 {
                            for xx in x0..x1 {
                                let si = (yy * wu + xx) * 3;
                                if si + 2 < src_len {
                                    r += lut[src[si] as usize];
                                    g += lut[src[si + 1] as usize];
                                    b += lut[src[si + 2] as usize];
                                    n += 1.0;
                                }
                            }
                        }
                        if n > 0.0 {
                            let inv = 1.0 / n;
                            row[x * 4] = pack_lins(slut, r * inv);
                            row[x * 4 + 1] = pack_lins(slut, g * inv);
                            row[x * 4 + 2] = pack_lins(slut, b * inv);
                        }
                        row[x * 4 + 3] = alpha_f16;
                    }
                }
            });
        levels.push(MipLevel {
            w: mw0,
            h: mh0,
            pitch_bytes: pitch0,
            data: data0,
        });

        while levels.last().map(|l| l.w > 1 || l.h > 1).unwrap_or(false) {
            let prev = levels.last().unwrap();
            let (pw, ph) = (prev.w, prev.h);
            let nw = (pw / 2).max(1);
            let nh = (ph / 2).max(1);
            let pitch = ((nw * 8 + 255) & !255).max(8);
            let u16_stride = (pitch / 2) as usize;
            let mut next_data = vec![0u16; u16_stride * nh as usize];
            let prev_data = &prev.data;
            let prev_stride = (prev.pitch_bytes / 2) as usize;
            let nwu = nw as usize;
            let nhu = nh as usize;
            let ppu = pw as usize;
            let phu = ph as usize;
            if average_linear {
                next_data
                    .par_chunks_mut(u16_stride)
                    .enumerate()
                    .for_each(|(y, row)| {
                        let y0 = (y * phu) / nhu;
                        let y1 = (((y + 1) * phu + nhu - 1) / nhu).max(y0 + 1).min(phu);
                        for x in 0..nwu {
                            let x0 = (x * ppu) / nwu;
                            let x1 = (((x + 1) * ppu + nwu - 1) / nwu).max(x0 + 1).min(ppu);
                            let mut r = 0.0f32;
                            let mut g = 0.0f32;
                            let mut b = 0.0f32;
                            let mut n = 0.0f32;
                            for yy in y0..y1 {
                                let base = yy * prev_stride;
                                for xx in x0..x1 {
                                    let i = base + xx * 4;
                                    r += flut[prev_data[i] as usize];
                                    g += flut[prev_data[i + 1] as usize];
                                    b += flut[prev_data[i + 2] as usize];
                                    n += 1.0;
                                }
                            }
                            let inv = if n > 0.0 { 1.0 / n } else { 1.0 };
                            row[x * 4] = pack_lins(slut, r * inv);
                            row[x * 4 + 1] = pack_lins(slut, g * inv);
                            row[x * 4 + 2] = pack_lins(slut, b * inv);
                            row[x * 4 + 3] = alpha_f16;
                        }
                    });
            } else {
                next_data
                    .par_chunks_mut(u16_stride)
                    .enumerate()
                    .for_each(|(y, row)| {
                        let y0 = (y * phu) / nhu;
                        let y1 = (((y + 1) * phu + nhu - 1) / nhu).max(y0 + 1).min(phu);
                        for x in 0..nwu {
                            let x0 = (x * ppu) / nwu;
                            let x1 = (((x + 1) * ppu + nwu - 1) / nwu).max(x0 + 1).min(ppu);
                            let mut r = 0.0f32;
                            let mut g = 0.0f32;
                            let mut b = 0.0f32;
                            let mut n = 0.0f32;
                            for yy in y0..y1 {
                                let base = yy * prev_stride;
                                for xx in x0..x1 {
                                    let i = base + xx * 4;
                                    r += f2f[prev_data[i] as usize];
                                    g += f2f[prev_data[i + 1] as usize];
                                    b += f2f[prev_data[i + 2] as usize];
                                    n += 1.0;
                                }
                            }
                            let inv = if n > 0.0 { 1.0 / n } else { 1.0 };
                            row[x * 4] = f16::from_f32((r * inv).clamp(0.0, 1.0)).to_bits();
                            row[x * 4 + 1] = f16::from_f32((g * inv).clamp(0.0, 1.0)).to_bits();
                            row[x * 4 + 2] = f16::from_f32((b * inv).clamp(0.0, 1.0)).to_bits();
                            row[x * 4 + 3] = alpha_f16;
                        }
                    });
            }
            levels.push(MipLevel {
                w: nw,
                h: nh,
                pitch_bytes: pitch,
                data: next_data,
            });
        }

        Self { levels }
    }
}

type RendererHandle = Arc<RwLock<egui_wgpu::Renderer>>;

pub struct NativeTex {
    pub linear_id: TextureId,
    pub nearest_id: TextureId,
    pub w: u32,
    pub h: u32,
    _tex: wgpu::Texture,
    renderer: RendererHandle,
}

impl NativeTex {
    pub fn from_mips(rs: &RenderState, chain: &CpuMipChain) -> Option<Self> {
        let first = chain.levels.first()?;
        if first.w == 0 || first.h == 0 {
            return None;
        }
        let max_dim = first.w.max(first.h);
        let max_mips = (32 - max_dim.leading_zeros()).max(1);
        let mip_count = (chain.levels.len() as u32).min(max_mips);

        let tex = rs.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("secondlook_fullres_tex"),
            size: wgpu::Extent3d {
                width: first.w,
                height: first.h,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        for (level, m) in chain.levels.iter().take(mip_count as usize).enumerate() {
            if m.pitch_bytes % 256 != 0 {
                return None;
            }
            rs.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&m.data),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(m.pitch_bytes),
                    rows_per_image: Some(m.h),
                },
                wgpu::Extent3d {
                    width: m.w,
                    height: m.h,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            label: Some("secondlook_fullres_view"),
            format: Some(wgpu::TextureFormat::Rgba16Float),
            dimension: Some(wgpu::TextureViewDimension::D2),
            mip_level_count: Some(mip_count),
            ..Default::default()
        });

        let mut renderer = rs.renderer.write();
        let linear_id = renderer.register_native_texture_with_sampler_options(
            &rs.device,
            &view,
            wgpu::SamplerDescriptor {
                label: Some("secondlook_fullres_linear"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                lod_min_clamp: 0.0,
                lod_max_clamp: 32.0,
                ..Default::default()
            },
        );
        let nearest_id = renderer.register_native_texture_with_sampler_options(
            &rs.device,
            &view,
            wgpu::SamplerDescriptor {
                label: Some("secondlook_fullres_nearest"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Nearest,
                min_filter: wgpu::FilterMode::Nearest,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                lod_min_clamp: 0.0,
                lod_max_clamp: 0.0,
                ..Default::default()
            },
        );
        drop(renderer);
        drop(view);

        Some(Self {
            linear_id,
            nearest_id,
            w: first.w,
            h: first.h,
            _tex: tex,
            renderer: rs.renderer.clone(),
        })
    }
}

impl Drop for NativeTex {
    fn drop(&mut self) {
        let mut r = self.renderer.write();
        r.free_texture(&self.linear_id);
        r.free_texture(&self.nearest_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hi_buf_preview_keeps_alpha() {
        let buf = HiBuf {
            w: 1,
            h: 2,
            rgb: vec![1000, 2000, 3000, 4000, 5000, 6000],
            alpha: Some(vec![0, 65535]),
        };
        let img = buf.rgba8_preview(16);
        assert_eq!((img.width(), img.height()), (1, 2));
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(0, 1).0[3], 255);

        let buf_none = HiBuf {
            w: 1,
            h: 2,
            rgb: vec![1000, 2000, 3000, 4000, 5000, 6000],
            alpha: None,
        };
        let img_none = buf_none.rgba8_preview(16);
        assert_eq!(img_none.get_pixel(0, 0).0[3], 255);
        assert_eq!(img_none.get_pixel(0, 1).0[3], 255);

        let small_alpha = HiBuf {
            w: 2,
            h: 2,
            rgb: vec![1000u16; 12],
            alpha: Some(vec![0, 65535, 65535, 0]),
        };
        let scaled = small_alpha.rgba8_preview(1);
        assert_eq!((scaled.width(), scaled.height()), (1, 1));
        assert!((scaled.get_pixel(0, 0).0[3] as i32 - 127).abs() <= 1);
    }

    #[test]
    fn mip_chain_alpha_and_shape() {
        let src: Vec<u16> = vec![
            32768, 16384, 49152, 65535, 0, 32768, 10000, 20000, 30000,
            50000, 40000, 20000, 12345, 23456, 34567, 45678, 56789, 60000,
            1111, 2222, 3333, 4444, 5555, 60000, 65000, 64000, 63000,
        ];
        assert_eq!(src.len(), 3 * 3 * 3);
        let chain = CpuMipChain::from_rgb16(&src, 3, 3, 3, true);
        let level = &chain.levels[0];
        assert_eq!((level.w, level.h), (3, 3));
        assert_eq!(level.pitch_bytes % 256, 0);
        assert!(level.pitch_bytes >= 3 * 8);

        let r0 = f16::from_bits(level.data[0]).to_f32();
        let g0 = f16::from_bits(level.data[1]).to_f32();
        let b0 = f16::from_bits(level.data[2]).to_f32();
        assert!((r0 - 32768.0 / 65535.0).abs() < 0.01);
        assert!((g0 - 16384.0 / 65535.0).abs() < 0.01);
        assert!((b0 - 49152.0 / 65535.0).abs() < 0.01);
        assert!((f16::from_bits(level.data[3]).to_f32() - 1.0).abs() < 1e-3);

        let small = CpuMipChain::from_rgb16(&src, 3, 3, 2, false);
        assert!(!small.levels.is_empty());
        for l in &small.levels {
            assert_eq!(l.pitch_bytes % 256, 0);
            assert_eq!(l.data.len() * 2, (l.pitch_bytes * l.h) as usize);
        }
    }

    #[test]
    #[ignore]
    fn bench_mip_chain_45mp() {
        let (w, h) = (6000u32, 7500u32);
        let src = vec![32768u16; (w as usize) * (h as usize) * 3];
        for (max_tex, average_linear) in [(8192u32, true), (8192u32, false), (4096u32, true)] {
            let t0 = std::time::Instant::now();
            let chain = CpuMipChain::from_rgb16(&src, w, h, max_tex, average_linear);
            eprintln!(
                "from_rgb16 6000x7500 max_tex={max_tex} average_linear={average_linear}: {:?} ({} levels)",
                t0.elapsed(),
                chain.levels.len()
            );
        }
    }
}
