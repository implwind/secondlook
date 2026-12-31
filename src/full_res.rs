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
        downsample_rgb16_to_rgba8(&self.rgb, self.w, self.h, max_side)
    }
}

pub fn downsample_rgb16_to_rgba8(src: &[u16], w: u32, h: u32, max_side: u32) -> RgbaImage {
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
    let rgb16 = if pw == wu && ph == hu {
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
                row[x * 4 + 3] = 255;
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
                            row[x * 4] = f16::from_f32(src[si] as f32 / 65535.0).to_bits();
                            row[x * 4 + 1] = f16::from_f32(src[si + 1] as f32 / 65535.0).to_bits();
                            row[x * 4 + 2] = f16::from_f32(src[si + 2] as f32 / 65535.0).to_bits();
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
                            row[x * 4] = f16::from_f32(lin_to_srgb(r * inv)).to_bits();
                            row[x * 4 + 1] = f16::from_f32(lin_to_srgb(g * inv)).to_bits();
                            row[x * 4 + 2] = f16::from_f32(lin_to_srgb(b * inv)).to_bits();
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
                let flut = f16_to_lin();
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
                            row[x * 4] = f16::from_f32(lin_to_srgb(r * inv)).to_bits();
                            row[x * 4 + 1] = f16::from_f32(lin_to_srgb(g * inv)).to_bits();
                            row[x * 4 + 2] = f16::from_f32(lin_to_srgb(b * inv)).to_bits();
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
                                    r += f16::from_bits(prev_data[i]).to_f32();
                                    g += f16::from_bits(prev_data[i + 1]).to_f32();
                                    b += f16::from_bits(prev_data[i + 2]).to_f32();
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
