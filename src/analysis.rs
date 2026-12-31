use std::sync::LazyLock;

use eframe::egui::{self, Color32, Rect, Stroke, Vec2, pos2};
use image::RgbaImage;

use crate::glass;
use crate::tips::SlTip;
use crate::i18n::{tr, trf};
use crate::settings::Language;

pub const HIST_BINS: usize = 64;
pub const SHADOW_CLIP_LEVEL: u8 = 5;
pub const HIGHLIGHT_CLIP_LEVEL: u8 = 250;

static LIVE_ACCENT: std::sync::OnceLock<std::sync::RwLock<Color32>> = std::sync::OnceLock::new();

pub fn accent() -> Color32 {
    match LIVE_ACCENT.get() {
        Some(lock) => *lock.read().unwrap_or_else(|e| e.into_inner()),
        None => Color32::from_rgb(0xcd, 0xbd, 0xf0),
    }
}

pub fn set_accent(c: Color32) {
    if let Some(lock) = LIVE_ACCENT.get() {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = c;
    } else {
        let _ = LIVE_ACCENT.set(std::sync::RwLock::new(c));
    }
}

fn srgb_rel_luma(c: f32) -> f32 {
    let v = c / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn contrast_ink_for(bg: Color32) -> Color32 {
    let l_bg = 0.2126 * srgb_rel_luma(bg.r() as f32)
        + 0.7152 * srgb_rel_luma(bg.g() as f32)
        + 0.0722 * srgb_rel_luma(bg.b() as f32);
    let dark = Color32::from_rgb(0x1b, 0x14, 0x26);
    let l_dark = 0.2126 * srgb_rel_luma(dark.r() as f32)
        + 0.7152 * srgb_rel_luma(dark.g() as f32)
        + 0.0722 * srgb_rel_luma(dark.b() as f32);
    let cr_dark = (l_bg + 0.05) / (l_dark + 0.05);
    let cr_white = 1.05 / (l_bg + 0.05);
    if cr_dark >= cr_white {
        dark
    } else {
        Color32::from_rgb(0xff, 0xff, 0xff)
    }
}

pub fn accent_ink_for(bg: Color32) -> Color32 {
    contrast_ink_for(bg)
}
pub const GOOD: Color32 = Color32::from_rgb(0x7b, 0xc9, 0x96);
pub const WARN: Color32 = Color32::from_rgb(0xe0, 0xb3, 0x5c);
pub const ALERT: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x75);
pub const COOL: Color32 = Color32::from_rgb(0x6f, 0xb3, 0xe8);
pub const INK: Color32 = Color32::from_rgb(232, 234, 238);
pub const MUTED: Color32 = Color32::from_rgb(142, 150, 160);
pub const CARD_BG: Color32 = Color32::from_rgb(24, 25, 28);

const MID_GRAY_LINEAR: f32 = 0.18;

static SRGB_TO_LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let mut lut = [0.0f32; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let c = i as f32 / 255.0;
        *slot = if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        };
    }
    lut
});

#[derive(Clone)]
pub struct Feedback {
    pub luma_mean_linear: f32,
    pub luma_median: f32,
    pub contrast_std: f32,
    pub warmth: f32,
    pub wb_sample_share: f32,
    pub saturation_mean: f32,
    pub clipped_highlights: f32,
    pub crushed_shadows: f32,
    pub hist_r: [f32; HIST_BINS],
    pub hist_g: [f32; HIST_BINS],
    pub hist_b: [f32; HIST_BINS],
}

impl Feedback {
    pub fn from_rgba(rgba: &RgbaImage) -> Self {
        let (tw, th) = fit_within(rgba.width(), rgba.height(), 512, 512);
        let small = image::imageops::thumbnail(rgba, tw, th);
        let total = (small.width() * small.height()).max(1) as usize;

        let mut luma_values = Vec::with_capacity(total);
        let mut sum_lin_luma = 0.0f32;
        let mut sum_sat = 0.0f32;
        let mut wb_r = 0.0f32;
        let mut wb_b = 0.0f32;
        let mut wb_count = 0usize;
        let mut hi_clip = 0usize;
        let mut sh_clip = 0usize;

        let mut bins_r = [0u32; HIST_BINS];
        let mut bins_g = [0u32; HIST_BINS];
        let mut bins_b = [0u32; HIST_BINS];

        for px in small.pixels() {
            if px[3] < 16 {
                continue;
            }
            let r8 = px[0] as usize;
            let g8 = px[1] as usize;
            let b8 = px[2] as usize;

            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;

            let lr = SRGB_TO_LINEAR[r8];
            let lg = SRGB_TO_LINEAR[g8];
            let lb = SRGB_TO_LINEAR[b8];
            sum_lin_luma += 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
            luma_values.push(luma);

            let sat = if max_c > 1e-4 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            sum_sat += sat;

            if sat < 0.24 && (0.25..=0.92).contains(&luma) {
                wb_r += lr;
                wb_b += lb;
                wb_count += 1;
            }

            let max8 = px[0].max(px[1]).max(px[2]);
            let min8 = px[0].min(px[1]).min(px[2]);
            if min8 >= HIGHLIGHT_CLIP_LEVEL {
                hi_clip += 1;
            }
            if max8 <= SHADOW_CLIP_LEVEL {
                sh_clip += 1;
            }

            bins_r[r8 * HIST_BINS / 256] += 1;
            bins_g[g8 * HIST_BINS / 256] += 1;
            bins_b[b8 * HIST_BINS / 256] += 1;
        }

        let n_eff = luma_values.len().max(1);
        if luma_values.is_empty() {
            luma_values.push(0.0);
        }
        let inv_n = 1.0 / n_eff as f32;
        let luma_mean_linear = sum_lin_luma * inv_n;
        let contrast_std = {
            let mean_srgb = luma_values.iter().sum::<f32>() * inv_n;
            (luma_values.iter().map(|v| (v - mean_srgb).powi(2)).sum::<f32>() * inv_n).sqrt()
        };
        luma_values.select_nth_unstable_by(n_eff / 2, |a, b| {
            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
        });
        let luma_median = luma_values[n_eff / 2];

        let warmth = if wb_count > 0 {
            (wb_r / wb_count as f32) / (wb_b / wb_count as f32).max(1e-5)
        } else {
            1.0
        };

        Self {
            luma_mean_linear,
            luma_median,
            contrast_std,
            warmth,
            wb_sample_share: wb_count as f32 * inv_n,
            saturation_mean: sum_sat * inv_n,
            clipped_highlights: hi_clip as f32 * inv_n,
            crushed_shadows: sh_clip as f32 * inv_n,
            hist_r: normalize_bins(&bins_r, n_eff as u32),
            hist_g: normalize_bins(&bins_g, n_eff as u32),
            hist_b: normalize_bins(&bins_b, n_eff as u32),
        }
    }

    pub fn ev_offset(&self) -> f32 {
        (self.luma_mean_linear / MID_GRAY_LINEAR).max(1e-4).log2()
    }

    pub fn exposure_tag(&self, lang: Language) -> (&'static str, Color32) {
        let ev = self.ev_offset();
        if ev < -1.0 {
            (tr(lang, "tag_dark"), COOL)
        } else if ev > 1.0 {
            (tr(lang, "tag_bright"), WARN)
        } else {
            (tr(lang, "tag_ok"), GOOD)
        }
    }

    pub fn wb_tag(&self, lang: Language) -> (&'static str, Color32) {
        if self.warmth > 1.25 {
            (tr(lang, "tag_warm"), WARN)
        } else if self.warmth < 0.80 {
            (tr(lang, "tag_cool"), COOL)
        } else {
            (tr(lang, "tag_neutral"), GOOD)
        }
    }

    pub fn contrast_tag(&self, lang: Language) -> (&'static str, Color32) {
        if self.contrast_std < 0.12 {
            (tr(lang, "tag_soft"), MUTED)
        } else if self.contrast_std > 0.24 {
            (tr(lang, "tag_hard"), WARN)
        } else {
            (tr(lang, "tag_norm"), GOOD)
        }
    }

    pub fn card_tips(&self, lang: Language) -> Vec<String> {
        let mut tips = Vec::new();
        let ev = self.ev_offset();
        let hi_pct = self.clipped_highlights * 100.0;
        let sh_pct = self.crushed_shadows * 100.0;

        if ev < -1.0 && hi_pct > 1.5 {
            tips.push(trf(
                lang,
                "ct_dark_hi",
                &[("hi", &format!("{hi_pct:.1}"))],
            ));
        } else if ev < -1.0 {
            let ev_str = format!("{:.1}", (-ev * 0.5).clamp(0.3, 2.0));
            tips.push(if sh_pct > 8.0 {
                trf(lang, "ct_dark_sh", &[("ev", &ev_str)])
            } else {
                trf(lang, "ct_dark", &[("ev", &ev_str)])
            });
        } else if ev > 1.0 && hi_pct > 1.0 {
            tips.push(trf(
                lang,
                "ct_bright_hi",
                &[
                    ("hi", &format!("{hi_pct:.1}")),
                    ("ev", &format!("{:.1}", -ev * 0.5)),
                ],
            ));
        } else if hi_pct > 3.0 {
            tips.push(trf(
                lang,
                "ct_hi_only",
                &[("hi", &format!("{hi_pct:.1}"))],
            ));
        } else if sh_pct > 10.0 {
            tips.push(trf(
                lang,
                "ct_sh_only",
                &[("sh", &format!("{sh_pct:.1}"))],
            ));
        } else {
            tips.push(tr(lang, "ct_neutral_exp").to_string());
        }

        if self.wb_sample_share < 0.03 {
            tips.push(tr(lang, "ct_wb_approx").to_string());
        } else if self.warmth > 1.25 {
            tips.push(tr(lang, "ct_wb_warm").to_string());
        } else if self.warmth < 0.80 {
            tips.push(tr(lang, "ct_wb_cool").to_string());
        } else {
            tips.push(tr(lang, "ct_wb_neutral").to_string());
        }
        tips
    }

    pub fn full_advice(&self, lang: Language) -> Vec<String> {
        let mut lines = self.card_tips(lang);
        if self.contrast_std < 0.12 {
            lines.push(tr(lang, "ct_contrast_soft").to_string());
        } else if self.contrast_std > 0.24 {
            lines.push(tr(lang, "ct_contrast_hard").to_string());
        } else {
            lines.push(trf(
                lang,
                "ct_contrast_ok",
                &[("sat", &format!("{:.0}", self.saturation_mean * 100.0))],
            ));
        }
        lines
    }
}

fn normalize_bins(bins: &[u32; HIST_BINS], total: u32) -> [f32; HIST_BINS] {
    let mut out = [0.0f32; HIST_BINS];
    let denom = total.max(1) as f32;
    for (slot, &b) in out.iter_mut().zip(bins.iter()) {
        *slot = b as f32 / denom;
    }
    out
}


pub struct ClipMasks {
    pub shadow: RgbaImage,
    pub highlight: RgbaImage,
}

pub fn build_clip_masks(rgba: &RgbaImage) -> ClipMasks {
    let (w, h) = rgba.dimensions();
    let n = (w as usize) * (h as usize);
    let mut shadow_buf = vec![0u8; n * 4];
    let mut hi_buf = vec![0u8; n * 4];

    for (idx, px) in rgba.pixels().enumerate() {
        if px[3] < 128 {
            continue;
        }
        let r = px[0];
        let g = px[1];
        let b = px[2];
        let max8 = r.max(g).max(b);
        let min8 = r.min(g).min(b);
        let o = idx * 4;
        if max8 <= SHADOW_CLIP_LEVEL {
            shadow_buf[o] = 25;
            shadow_buf[o + 1] = 115;
            shadow_buf[o + 2] = 255;
            shadow_buf[o + 3] = 225;
        }
        if min8 >= HIGHLIGHT_CLIP_LEVEL {
            hi_buf[o] = 255;
            hi_buf[o + 1] = 45;
            hi_buf[o + 2] = 45;
            hi_buf[o + 3] = 220;
        }
    }

    ClipMasks {
        shadow: RgbaImage::from_raw(w, h, shadow_buf).expect("mask size matches"),
        highlight: RgbaImage::from_raw(w, h, hi_buf).expect("mask size matches"),
    }
}

pub fn fit_within(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1, 1);
    }
    let scale = (max_w as f64 / width as f64)
        .min(max_h as f64 / height as f64)
        .min(1.0);
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

pub fn paint_histogram(painter: &egui::Painter, rect: Rect, fb: &Feedback, alpha: f32) {
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let a = |c: Color32, k: f32| {
        Color32::from_rgba_unmultiplied(
            c.r(),
            c.g(),
            c.b(),
            (k * alpha * 255.0).clamp(0.0, 255.0) as u8,
        )
    };
    painter.rect_filled(rect, 6.0, a(Color32::from_rgb(14, 15, 18), 0.95));
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, a(MUTED, 0.22)),
        egui::StrokeKind::Middle,
    );

    let inner = rect.shrink2(Vec2::new(4.0, 5.0));
    for frac in [0.25, 0.5, 0.75] {
        let x = inner.left() + inner.width() * frac;
        painter.line_segment(
            [pos2(x, inner.top()), pos2(x, inner.bottom())],
            Stroke::new(1.0, a(MUTED, 0.12)),
        );
    }

    let peak = fb
        .hist_r
        .iter()
        .chain(fb.hist_g.iter())
        .chain(fb.hist_b.iter())
        .copied()
        .fold(0.0f32, f32::max)
        .max(1e-5);
    let y_of = |v: f32| -> f32 {
        let h = (v / peak).max(0.0).sqrt().clamp(0.0, 1.0);
        inner.bottom() - h * inner.height()
    };

    let channels: [(&[f32; HIST_BINS], Color32); 3] = [
        (&fb.hist_r, Color32::from_rgb(242, 92, 96)),
        (&fb.hist_g, Color32::from_rgb(110, 222, 134)),
        (&fb.hist_b, Color32::from_rgb(105, 158, 255)),
    ];

    for (bins, color) in channels {
        let step = inner.width() / HIST_BINS as f32;
        let mut top_points = Vec::with_capacity(HIST_BINS);
        for (i, &v) in bins.iter().enumerate() {
            top_points.push(pos2(inner.left() + (i as f32 + 0.5) * step, y_of(v)));
        }
        let mut poly = Vec::with_capacity(top_points.len() + 2);
        poly.push(pos2(top_points[0].x, inner.bottom()));
        poly.extend_from_slice(&top_points);
        poly.push(pos2(top_points[top_points.len() - 1].x, inner.bottom()));
        painter.add(egui::Shape::convex_polygon(
            poly,
            a(color, 0.16),
            Stroke::NONE,
        ));
        painter.add(egui::Shape::line(
            top_points,
            Stroke::new(1.1, a(color, 0.72)),
        ));
    }

    let tri_size = 7.0;
    if fb.crushed_shadows > 0.004 {
        let cx = rect.left() + 4.0;
        let cy = rect.bottom() - 4.0;
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(cx, cy),
                pos2(cx + tri_size, cy),
                pos2(cx + tri_size * 0.5, cy - tri_size * 0.85),
            ],
            a(ALERT, 0.9),
            Stroke::NONE,
        ));
    }
    if fb.clipped_highlights > 0.004 {
        let cx = rect.right() - 4.0 - tri_size;
        let cy = rect.bottom() - 4.0;
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(cx, cy),
                pos2(cx + tri_size, cy),
                pos2(cx + tri_size * 0.5, cy - tri_size * 0.85),
            ],
            a(ALERT, 0.9),
            Stroke::NONE,
        ));
    }
}

pub fn draw_metric_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    value_color: Color32,
    tag: Option<(&str, Color32)>,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(egui::RichText::new(label).size(11.5).color(MUTED));
        ui.label(egui::RichText::new(value).size(11.5).color(value_color));
        if let Some((tag_text, tag_color)) = tag {
            ui.label(egui::RichText::new(tag_text).size(11.5).color(tag_color));
        }
    })
    .response
}

pub fn draw_analysis_card(
    ui: &mut egui::Ui,
    rect: Rect,
    badge: &str,
    badge_color: Color32,
    name: &str,
    size: (u32, u32),
    fb: &Feedback,
    lang: Language,
    glass_scene: Option<&glass::GlassScene>,
) {
    let painter = ui.painter();
    if glass::is_enabled() {
        let over = glass::ShapeOverrides {
            brightness: Some(0.60),
            ..glass::ShapeOverrides::default()
        };
        painter.add(glass::make_shape_over(
            rect,
            glass_scene,
            egui::Id::unique("analysis_card_glass").with(badge),
            1.0,
            over,
        ));
    } else {
        painter.rect_filled(rect, 10.0, CARD_BG);
        painter.rect_stroke(
            rect,
            10.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
            egui::StrokeKind::Inside,
        );
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(9.0)), |ui| {
        ui.set_clip_rect(rect.shrink(3.0));
        ui.spacing_mut().item_spacing.y = 2.5;

        ui.horizontal(|ui| {
            let (brect, _) = ui.allocate_exact_size(Vec2::new(22.0, 19.0), egui::Sense::hover());
            ui.painter().rect_filled(brect, 5.0, badge_color);
            ui.painter().text(
                brect.center(),
                egui::Align2::CENTER_CENTER,
                badge,
                egui::FontId::proportional(12.0),
                Color32::from_rgb(16, 17, 20),
            );
            let title = format!("{name} · {}×{}", size.0, size.1);
            ui.add(
                egui::Label::new(egui::RichText::new(title).size(12.5).color(INK).strong()).truncate(),
            );
        });

        let hist_h = 100.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let hist_w = (ui.available_width() * 0.34).clamp(96.0, 240.0);
            let (hist_rect, _) =
                ui.allocate_exact_size(Vec2::new(hist_w, hist_h), egui::Sense::hover());
            paint_histogram(ui.painter(), hist_rect, fb, 1.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.5;
                let (etag, ecol) = fb.exposure_tag(lang);
                draw_metric_row(
                    ui,
                    tr(lang, "m_exposure"),
                    &format!("{:+.2} EV", fb.ev_offset()),
                    INK,
                    Some((etag, ecol)),
                )
                .sl_tip(tr(lang, "tip_exposure"));

                let sh_col = if fb.crushed_shadows > 0.05 { ALERT } else { INK };
                draw_metric_row(
                    ui,
                    tr(lang, "m_shadows"),
                    &format!("{:.1}%", fb.crushed_shadows * 100.0),
                    sh_col,
                    None,
                )
                .sl_tip(tr(lang, "tip_shadows"));

                let hi_col = if fb.clipped_highlights > 0.02 { ALERT } else { INK };
                draw_metric_row(
                    ui,
                    tr(lang, "m_highlights"),
                    &format!("{:.1}%", fb.clipped_highlights * 100.0),
                    hi_col,
                    None,
                )
                .sl_tip(tr(lang, "tip_highlights"));

                let (wtag, wcol) = fb.wb_tag(lang);
                draw_metric_row(ui, tr(lang, "m_wb"), wtag, wcol, None).sl_tip(trf(
                    lang,
                    "tip_wb_fmt",
                    &[("w", &format!("{:.2}", fb.warmth))],
                ));

                let (ctag, ccol) = fb.contrast_tag(lang);
                draw_metric_row(
                    ui,
                    tr(lang, "m_contrast"),
                    &format!("{:.2}", fb.contrast_std),
                    INK,
                    Some((ctag, ccol)),
                )
                .sl_tip(tr(lang, "tip_contrast"));

                draw_metric_row(
                    ui,
                    tr(lang, "m_sat"),
                    &format!("{:.0}%", fb.saturation_mean * 100.0),
                    INK,
                    None,
                )
                .sl_tip(tr(lang, "tip_sat"));
            });
        });

        ui.add_space(3.0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for tip in fb.card_tips(lang).iter().take(2) {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(tip).size(11.5).color(INK.gamma_multiply(0.88)),
                    )
                    .wrap(),
                );
            }
        });
    });
}

pub fn draw_delta_panel(
    ui: &mut egui::Ui,
    rect: Rect,
    a: &Feedback,
    b: &Feedback,
    lang: Language,
    glass_scene: Option<&glass::GlassScene>,
) {
    let painter = ui.painter();
    if glass::is_enabled() {
        let over = glass::ShapeOverrides {
            brightness: Some(0.60),
            ..glass::ShapeOverrides::default()
        };
        painter.add(glass::make_shape_over(
            rect,
            glass_scene,
            egui::Id::unique("delta_card_glass"),
            1.0,
            over,
        ));
    } else {
        painter.rect_filled(rect, 10.0, Color32::from_rgb(21, 22, 25));
        painter.rect_stroke(
            rect,
            10.0,
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(accent().r(), accent().g(), accent().b(), 45),
            ),
            egui::StrokeKind::Inside,
        );
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(10.0)), |ui| {
        ui.set_clip_rect(rect.shrink(4.0));
        ui.spacing_mut().item_spacing.y = 1.5;
        ui.label(
            egui::RichText::new(tr(lang, "delta_title"))
                .size(12.0)
                .color(accent())
                .strong(),
        );

        let d_ev = b.ev_offset() - a.ev_offset();
        let d_warm_log = (b.warmth / a.warmth.max(0.01)).log2();
        let d_contrast = b.contrast_std - a.contrast_std;
        let d_sat = (b.saturation_mean - a.saturation_mean) * 100.0;
        let d_hi = (b.clipped_highlights - a.clipped_highlights) * 100.0;
        let d_sh = (b.crushed_shadows - a.crushed_shadows) * 100.0;

        delta_row(
            ui,
            tr(lang, "m_exposure"),
            &format!("{d_ev:+.2} EV"),
            if d_ev.abs() > 0.12 { accent() } else { MUTED },
        )
        .sl_tip(tr(lang, "d_tip_ev"));
        let (wb_txt, wb_col) = if d_warm_log > 0.05 {
            (tr(lang, "delta_warmer"), WARN)
        } else if d_warm_log < -0.05 {
            (tr(lang, "delta_cooler"), COOL)
        } else {
            (tr(lang, "delta_same"), MUTED)
        };
        delta_row(ui, tr(lang, "m_wb"), wb_txt, wb_col)
            .sl_tip(tr(lang, "d_tip_wb"));
        delta_row(
            ui,
            tr(lang, "m_contrast"),
            &format!("{d_contrast:+.3}"),
            if d_contrast.abs() > 0.015 { INK } else { MUTED },
        )
        .sl_tip(tr(lang, "d_tip_contrast"));
        delta_row(
            ui,
            tr(lang, "m_sat"),
            &format!("{d_sat:+.1}%"),
            if d_sat.abs() > 1.0 { INK } else { MUTED },
        )
        .sl_tip(trf(
            lang,
            "d_tip_sat",
            &[
                ("a", &format!("{:.1}", a.saturation_mean * 100.0)),
                ("b", &format!("{:.1}", b.saturation_mean * 100.0)),
            ],
        ));
        let sh_col = if d_sh < -0.05 {
            GOOD
        } else if d_sh > 0.05 {
            ALERT
        } else {
            MUTED
        };
        delta_row(
            ui,
            tr(lang, "m_shadows"),
            &format!("{d_sh:+.2}%"),
            sh_col,
        )
        .sl_tip(tr(lang, "d_tip_sh"));
        let hi_col = if d_hi < -0.05 {
            GOOD
        } else if d_hi > 0.05 {
            ALERT
        } else {
            MUTED
        };
        delta_row(
            ui,
            tr(lang, "m_highlights"),
            &format!("{d_hi:+.2}%"),
            hi_col,
        )
        .sl_tip(tr(lang, "d_tip_hi"));

        ui.add_space(5.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(overall_phrase(
                    lang,
                    d_ev, d_warm_log, d_contrast, d_sat, d_hi, d_sh,
                ))
                .size(11.5)
                .color(INK.gamma_multiply(0.9)),
            )
            .wrap(),
        );
    });
}

fn delta_row(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(label).size(11.5).color(MUTED));
        ui.label(egui::RichText::new(value).size(11.5).color(color));
    })
    .response
}

fn overall_phrase(
    lang: Language,
    d_ev: f32,
    d_warm_log: f32,
    d_contrast: f32,
    d_sat: f32,
    d_hi: f32,
    d_sh: f32,
) -> String {
    let mut candidates: Vec<(f32, String)> = Vec::new();

    if d_ev.abs() >= 0.15 {
        let key = if d_ev > 0.0 {
            if d_ev < 0.35 {
                "ph_ev_slight_pos"
            } else if d_ev >= 0.8 {
                "ph_ev_strong_pos"
            } else {
                "ph_ev_pos"
            }
        } else if d_ev.abs() < 0.35 {
            "ph_ev_slight_neg"
        } else if d_ev.abs() >= 0.8 {
            "ph_ev_strong_neg"
        } else {
            "ph_ev_neg"
        };
        candidates.push((d_ev.abs() / 0.5, tr(lang, key).to_string()));
    }
    if d_warm_log.abs() >= 0.05 {
        let key = if d_warm_log > 0.0 {
            if d_warm_log < 0.12 { "ph_wb_slight_w" } else { "ph_wb_w" }
        } else if d_warm_log.abs() < 0.12 {
            "ph_wb_slight_c"
        } else {
            "ph_wb_c"
        };
        candidates.push((d_warm_log.abs() / 0.2, tr(lang, key).to_string()));
    }
    if d_contrast.abs() > 0.015 {
        let key = if d_contrast > 0.0 {
            if d_contrast < 0.04 { "ph_c_slight_hi" } else { "ph_c_hi" }
        } else if d_contrast.abs() < 0.04 {
            "ph_c_slight_lo"
        } else {
            "ph_c_lo"
        };
        candidates.push((d_contrast.abs() / 0.05, tr(lang, key).to_string()));
    }
    if d_sat.abs() > 1.0 {
        let key = if d_sat > 0.0 {
            if d_sat < 3.0 { "ph_sat_slight_hi" } else { "ph_sat_hi" }
        } else if d_sat.abs() < 3.0 {
            "ph_sat_slight_lo"
        } else {
            "ph_sat_lo"
        };
        candidates.push((d_sat.abs() / 12.0, tr(lang, key).to_string()));
    }
    if d_sh.abs() >= 0.2 {
        let key = if d_sh < 0.0 {
            if d_sh.abs() < 0.8 {
                "ph_sh_less_slight"
            } else if d_sh <= -2.5 {
                "ph_sh_less_strong"
            } else {
                "ph_sh_less"
            }
        } else if d_sh < 0.8 {
            "ph_sh_more_slight"
        } else if d_sh >= 2.5 {
            "ph_sh_more_strong"
        } else {
            "ph_sh_more"
        };
        candidates.push((d_sh.abs() / 2.0, tr(lang, key).to_string()));
    }
    if d_hi.abs() >= 0.15 {
        let key = match (d_hi < 0.0, d_hi.abs() < 0.5) {
            (true, true) => "ph_hi_less_slight",
            (true, false) => "ph_hi_less",
            (false, true) => "ph_hi_more_slight",
            (false, false) => "ph_hi_more",
        };
        candidates.push((d_hi.abs() / 1.5, tr(lang, key).to_string()));
    }

    if candidates.is_empty() {
        return tr(lang, "ph_none").to_string();
    }
    candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let top: Vec<String> = candidates
        .into_iter()
        .take(3)
        .map(|(_, s)| s)
        .collect();
    top.join(" ")
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_pixels_not_counted_as_shadows_or_luma() {
        let mut img = RgbaImage::from_pixel(80, 80, image::Rgba([0, 0, 0, 0]));
        for y in 0..40 {
            for x in 0..40 {
                img.put_pixel(x + 20, y + 20, image::Rgba([128, 128, 128, 255]));
            }
        }
        let fb = Feedback::from_rgba(&img);
        assert!(fb.crushed_shadows < 0.02, "transparent bg counted as shadows: {}", fb.crushed_shadows);
        assert!((fb.luma_mean_linear - 0.215).abs() < 0.02, "mean linear luma off: {}", fb.luma_mean_linear);
        let m = build_clip_masks(&img);
        assert_eq!(m.shadow.get_pixel(0, 0)[3], 0, "shadow overlay painted on transparent pixel");
    }
}
