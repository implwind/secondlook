use std::f32::consts::TAU;

use eframe::egui::{
    self, Align2, Color32, FontId, IconData, Painter, Pos2, Rect, Sense, Stroke, Vec2, pos2,
};

pub const SPLASH_HOLD_SECONDS: f32 = 1.15;
pub const SPLASH_DURATION_SECONDS: f32 = 1.5;

const BACKGROUND: Color32 = Color32::from_rgb(11, 15, 21);
const INK: Color32 = Color32::from_rgb(245, 245, 245);
const MUTED: Color32 = Color32::from_rgb(125, 140, 151);
const ACCENT: Color32 = Color32::from_rgb(0xa2, 0x84, 0xdb);
const TILE_BG: Color32 = Color32::from_rgb(0x21, 0x16, 0x2f);
const GLYPH_STROKE_WIDTH: f32 = 9.8;
const TITLE: &str = "secondlook";

fn smoothstep(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn smootherstep(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * value * (value * (value * 6.0 - 15.0) + 10.0)
}

fn point(rect: Rect, x: f32, y: f32, scale: f32) -> Pos2 {
    let origin = rect.center() - Vec2::splat(56.0 * scale);
    origin + Vec2::new(x * scale, y * scale)
}

fn cubic_point(points: [Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let coordinate = |a: f32, b: f32, c: f32, d: f32| {
        u.powi(3) * a + 3.0 * u.powi(2) * t * b + 3.0 * u * t.powi(2) * c + t.powi(3) * d
    };
    pos2(
        coordinate(points[0].x, points[1].x, points[2].x, points[3].x),
        coordinate(points[0].y, points[1].y, points[2].y, points[3].y),
    )
}

fn append_cubic(path: &mut Vec<Pos2>, points: [Pos2; 4]) {
    let first = usize::from(!path.is_empty());
    for step in first..=20 {
        path.push(cubic_point(points, step as f32 / 20.0));
    }
}

fn glyph_paths(rect: Rect, scale: f32) -> [Vec<Pos2>; 2] {
    let p = |x, y| point(rect, x, y, scale);
    let sp = |x: f32, y: f32| {
        point(
            rect,
            42.5 + (x - 44.0) * 0.80,
            79.0 + (y - 79.0) * 0.72,
            scale,
        )
    };
    let mut s = Vec::new();
    append_cubic(
        &mut s,
        [
            sp(62.0, 25.0),
            sp(57.0, 15.0),
            sp(35.0, 14.0),
            sp(26.0, 23.0),
        ],
    );
    append_cubic(
        &mut s,
        [
            sp(26.0, 23.0),
            sp(14.0, 34.0),
            sp(29.0, 39.0),
            sp(44.0, 43.0),
        ],
    );
    append_cubic(
        &mut s,
        [
            sp(44.0, 43.0),
            sp(61.0, 47.0),
            sp(68.0, 55.0),
            sp(60.0, 66.0),
        ],
    );
    append_cubic(
        &mut s,
        [
            sp(60.0, 66.0),
            sp(50.0, 80.0),
            sp(27.0, 77.0),
            sp(19.0, 68.0),
        ],
    );

    let mut l = Vec::new();
    append_cubic(
        &mut l,
        [p(83.0, 13.0), p(81.0, 29.0), p(80.0, 51.0), p(82.0, 66.0)],
    );
    append_cubic(
        &mut l,
        [p(82.0, 66.0), p(83.0, 78.0), p(89.0, 79.0), p(96.0, 70.0)],
    );
    [s, l]
}

fn partial_path(points: &[Pos2], progress: f32) -> Vec<Pos2> {
    if progress <= 0.0 || points.is_empty() {
        return Vec::new();
    }
    if progress >= 1.0 {
        return points.to_vec();
    }

    let total: f32 = points
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum();
    let target = total * progress;
    let mut traversed = 0.0;
    let mut result = vec![points[0]];
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        if traversed + length <= target {
            result.push(pair[1]);
        } else {
            let t = ((target - traversed) / length).clamp(0.0, 1.0);
            result.push(pair[0] + (pair[1] - pair[0]) * t);
            break;
        }
        traversed += length;
    }
    result
}

fn paint_path(painter: &Painter, points: &[Pos2], progress: f32, width: f32, color: Color32) {
    let path = partial_path(points, progress);
    if path.len() >= 2 {
        painter.add(egui::Shape::line(path, Stroke::new(width, color)));
    }
}

pub fn paint_mark(painter: &Painter, rect: Rect, opacity: f32, assembly: f32) {
    let scale = rect.width().min(rect.height()) / 112.0;
    let is_pro = cfg!(feature = "pro");
    let tl = (0.2126 * TILE_BG.r() as f32 + 0.7152 * TILE_BG.g() as f32 + 0.0722 * TILE_BG.b() as f32)
        .round()
        .clamp(0.0, 255.0) as u8;
    let tile_c = if is_pro { Color32::from_rgb(tl, tl, tl) } else { TILE_BG };
    let border_c = if is_pro { Color32::from_rgb(210, 210, 210) } else { ACCENT };
    let glyph_c = if is_pro { Color32::WHITE } else { ACCENT };
    let glyph_w = if is_pro { 12.8 } else { GLYPH_STROKE_WIDTH };
    let tile_in = smoothstep(assembly / 0.35);
    painter.rect_filled(
        rect,
        22.0 * scale,
        tile_c.gamma_multiply(opacity * tile_in),
    );
    painter.rect_stroke(
        rect.shrink(3.0 * scale),
        19.0 * scale,
        Stroke::new(1.5 * scale, border_c.gamma_multiply(opacity * 0.85 * tile_in)),
        egui::StrokeKind::Inside,
    );
    let [s, l] = glyph_paths(rect, scale);
    paint_path(
        painter,
        &s,
        smoothstep(assembly / 0.68),
        glyph_w * scale,
        glyph_c.gamma_multiply(opacity),
    );
    paint_path(
        painter,
        &l,
        smoothstep((assembly - 0.35) / 0.65),
        glyph_w * scale,
        glyph_c.gamma_multiply(opacity),
    );
}

pub fn paint_arc(painter: &Painter, center: Pos2, radius: f32, start: f32, sweep: f32, stroke: Stroke) {
    let points = (0..=80)
        .map(|step| {
            let angle = start + sweep * step as f32 / 80.0;
            center + Vec2::angled(angle) * radius
        })
        .collect();
    painter.add(egui::Shape::line(points, stroke));
}

pub fn paint_background_details(painter: &Painter, screen: Rect, elapsed: f32, opacity: f32) {
    for row in 0..7 {
        for column in 0..10 {
            let index = row * 10 + column;
            let base = pos2(
                screen.left() + (column as f32 + 0.5) * screen.width() / 10.0,
                screen.top() + (row as f32 + 0.5) * screen.height() / 7.0,
            );
            let drift = Vec2::new(
                (elapsed * 0.32 + index as f32 * 1.7).sin() * 9.0,
                (elapsed * 0.27 + index as f32 * 0.8).cos() * 6.0,
            );
            let position = base + drift;
            let pulse = (elapsed * 0.8 + index as f32 * 0.6).sin() * 0.5 + 0.5;
            let color = if index % 6 == 0 { ACCENT } else { MUTED };
            let color = color.gamma_multiply(opacity * (0.035 + 0.065 * pulse));
            match index % 4 {
                0 => {
                    painter.line_segment(
                        [
                            position - Vec2::new(4.0, 0.0),
                            position + Vec2::new(4.0, 0.0),
                        ],
                        Stroke::new(1.0, color),
                    );
                    painter.line_segment(
                        [
                            position - Vec2::new(0.0, 4.0),
                            position + Vec2::new(0.0, 4.0),
                        ],
                        Stroke::new(1.0, color),
                    );
                }
                1 => {
                    painter.rect_stroke(
                        Rect::from_center_size(position, Vec2::splat(5.0)),
                        0.0,
                        Stroke::new(1.0, color),
                        egui::StrokeKind::Middle,
                    );
                }
                2 => {
                    let label = ["01", "10", "<>", "//"][(index / 4) % 4];
                    painter.text(
                        position,
                        Align2::CENTER_CENTER,
                        label,
                        FontId::monospace(8.0),
                        color,
                    );
                }
                _ => {
                    painter.line_segment(
                        [
                            position - Vec2::new(3.0, 5.0),
                            position + Vec2::new(3.0, 5.0),
                        ],
                        Stroke::new(1.0, color),
                    );
                }
            }
        }
    }
}

pub fn paint_splash(ctx: &egui::Context, elapsed: f32, lang: crate::settings::Language) {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("secondlook_splash"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .default_size(screen.size())
        .fade_in(false)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click());
            let painter = ui.painter();
            let opacity = 1.0
                - smoothstep(
                    (elapsed - SPLASH_HOLD_SECONDS)
                        / (SPLASH_DURATION_SECONDS - SPLASH_HOLD_SECONDS),
                );
            let intro = smoothstep(elapsed / 0.55);
            let center = screen.center();
            let unit = (screen.width().min(screen.height()) / 700.0).clamp(0.72, 1.2);
            let mark_center = pos2(center.x, center.y - 73.0 * unit);

            painter.rect_filled(screen, 0.0, BACKGROUND.gamma_multiply(opacity));
            paint_background_details(painter, screen, elapsed, opacity * intro);

            let raw_p = (elapsed / SPLASH_HOLD_SECONDS).clamp(0.0, 1.0);
            let progress = 0.35 * raw_p + 0.65 * smootherstep(raw_p);
            let ring_radius = 100.0 * unit;
            let ring_start = -TAU * 0.25;
            let ring_in = smoothstep(elapsed / 0.25);

            painter.circle_stroke(
                mark_center,
                ring_radius,
                Stroke::new(2.0, MUTED.gamma_multiply(opacity * ring_in * 0.14)),
            );
            if progress > 0.002 {
                paint_arc(
                    painter,
                    mark_center,
                    ring_radius,
                    ring_start,
                    TAU * progress,
                    Stroke::new(6.0, ACCENT.gamma_multiply(opacity * ring_in * 0.09)),
                );
                paint_arc(
                    painter,
                    mark_center,
                    ring_radius,
                    ring_start,
                    TAU * progress,
                    Stroke::new(2.5, ACCENT.gamma_multiply(opacity * ring_in * 0.95)),
                );
            }
            let tip_visibility = smoothstep(progress / 0.03) * (1.0 - smoothstep((progress - 0.94) / 0.06));
            if tip_visibility > 0.001 {
                let tip_angle = ring_start + TAU * progress;
                let tip = mark_center + Vec2::angled(tip_angle) * ring_radius;
                painter.circle_filled(
                    tip,
                    2.4 * unit,
                    Color32::from_rgb(235, 222, 255).gamma_multiply(opacity * tip_visibility),
                );
                painter.circle_filled(
                    tip,
                    6.5 * unit,
                    ACCENT.gamma_multiply(opacity * tip_visibility * 0.25),
                );
            }

            paint_mark(
                painter,
                Rect::from_center_size(mark_center, Vec2::splat(160.0 * unit)),
                opacity * smoothstep(elapsed / 0.3),
                smootherstep(elapsed / 1.05),
            );

            let title_font = FontId::proportional(44.0 * unit);
            let full_title = painter.layout_no_wrap(TITLE.to_string(), title_font.clone(), INK);
            let title_left = center.x - full_title.size().x / 2.0;
            let title_y = center.y + 65.0 * unit;
            let typed = ((elapsed - 0.28) / 0.067)
                .floor()
                .clamp(0.0, TITLE.len() as f32) as usize;
            let visible_title = &TITLE[..typed];
            if !visible_title.is_empty() {
                painter.text(
                    pos2(title_left, title_y),
                    Align2::LEFT_CENTER,
                    visible_title,
                    title_font.clone(),
                    INK.gamma_multiply(opacity * smoothstep((elapsed - 0.2) / 0.2)),
                );
            }
            if elapsed >= 0.2 && elapsed < SPLASH_DURATION_SECONDS {
                let typed_width = painter
                    .layout_no_wrap(visible_title.to_string(), title_font, INK)
                    .size()
                    .x;
                let cursor_x = title_left + typed_width + 3.0 * unit;
                let caret_pulse = 0.42 + 0.58 * (0.5 - 0.5 * (elapsed * 7.5).cos());
                let caret_in = smoothstep((elapsed - 0.2) / 0.15);
                let caret_out = 1.0 - smoothstep((elapsed - 1.0) / 0.15);
                painter.line_segment(
                    [
                        pos2(cursor_x, title_y - 20.0 * unit),
                        pos2(cursor_x, title_y + 21.0 * unit),
                    ],
                    Stroke::new(1.6, ACCENT.gamma_multiply(opacity * caret_in * caret_out * caret_pulse)),
                );
            }

            let tagline_intro = smoothstep((elapsed - 0.52) / 0.48);
            painter.text(
                pos2(center.x, center.y + 111.0 * unit),
                Align2::CENTER_CENTER,
                crate::i18n::tr(lang, "splash_tagline"),
                FontId::proportional(15.0 * unit),
                MUTED.gamma_multiply(opacity * tagline_intro * 0.85),
            );

            let corner = 28.0;
            let tick = 13.0;
            let corner_color = MUTED.gamma_multiply(opacity * intro * 0.35);
            for (x, x_dir) in [
                (screen.left() + corner, 1.0),
                (screen.right() - corner, -1.0),
            ] {
                for (y, y_dir) in [
                    (screen.top() + corner, 1.0),
                    (screen.bottom() - corner, -1.0),
                ] {
                    painter.line_segment(
                        [pos2(x, y), pos2(x + tick * x_dir, y)],
                        Stroke::new(1.0, corner_color),
                    );
                    painter.line_segment(
                        [pos2(x, y), pos2(x, y + tick * y_dir)],
                        Stroke::new(1.0, corner_color),
                    );
                }
            }
            painter.text(
                pos2(screen.left() + 51.0, screen.top() + 33.0),
                Align2::LEFT_CENTER,
                "SL / 001",
                FontId::monospace(10.0),
                MUTED.gamma_multiply(opacity * intro * 0.65),
            );
            painter.text(
                pos2(screen.right() - 51.0, screen.top() + 33.0),
                Align2::RIGHT_CENTER,
                "A : B",
                FontId::monospace(10.0),
                MUTED.gamma_multiply(opacity * intro * 0.65),
            );
            painter.text(
                pos2(center.x, screen.bottom() - 47.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr(lang, "splash_skip"),
                FontId::proportional(12.0),
                MUTED.gamma_multiply(opacity * intro * 0.8),
            );
        });
}

fn rounded_rect_distance(x: f32, y: f32, center: Pos2, half: Vec2, radius: f32) -> f32 {
    let qx = (x - center.x).abs() - half.x + radius;
    let qy = (y - center.y).abs() - half.y + radius;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

fn fill_coverage(distance: f32) -> f32 {
    smoothstep(0.5 - distance)
}

fn stroke_coverage(distance: f32, width: f32) -> f32 {
    fill_coverage(distance.abs() - width)
}

fn blend(rgb: &mut [f32; 3], color: Color32, coverage: f32) {
    let coverage = coverage.clamp(0.0, 1.0);
    for (channel, source) in rgb.iter_mut().zip([color.r(), color.g(), color.b()]) {
        *channel += (source as f32 - *channel) * coverage;
    }
}

fn path_distance(p: Pos2, path: &[Pos2]) -> f32 {
    path.windows(2)
        .map(|pair| {
            let direction = pair[1] - pair[0];
            let t = ((p - pair[0]).dot(direction) / direction.length_sq().max(f32::EPSILON))
                .clamp(0.0, 1.0);
            p.distance(pair[0] + direction * t)
        })
        .fold(f32::INFINITY, f32::min)
}

pub fn app_icon() -> IconData {
    let size = 256;
    let mut rgba = vec![0; (size * size * 4) as usize];
    let icon_rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(112.0));
    let [s, l] = glyph_paths(icon_rect, 1.0);

    let is_pro = cfg!(feature = "pro");
    let tl = (0.2126 * TILE_BG.r() as f32 + 0.7152 * TILE_BG.g() as f32 + 0.0722 * TILE_BG.b() as f32)
        .round()
        .clamp(0.0, 255.0);
    let tile_col = if is_pro {
        [tl, tl, tl]
    } else {
        [TILE_BG.r() as f32, TILE_BG.g() as f32, TILE_BG.b() as f32]
    };
    let border_col = if is_pro { Color32::from_rgb(210, 210, 210) } else { ACCENT };
    let glyph_col = if is_pro { Color32::WHITE } else { ACCENT };
    let glyph_w = if is_pro { 12.8 } else { GLYPH_STROKE_WIDTH };

    for y in 0..size {
        for x in 0..size {
            let p = pos2(
                (x as f32 + 0.5) * 112.0 / size as f32,
                (y as f32 + 0.5) * 112.0 / size as f32,
            );
            let outer = rounded_rect_distance(p.x, p.y, pos2(56.0, 56.0), Vec2::splat(54.0), 22.0);
            let alpha = fill_coverage(outer);
            let mut rgb = tile_col;
            let border_d = rounded_rect_distance(
                p.x,
                p.y,
                pos2(56.0, 56.0),
                Vec2::splat(50.5),
                18.5,
            );
            blend(&mut rgb, border_col, stroke_coverage(border_d, 0.75) * 0.85);
            blend(&mut rgb, glyph_col, stroke_coverage(path_distance(p, &s), glyph_w * 0.5));
            blend(&mut rgb, glyph_col, stroke_coverage(path_distance(p, &l), glyph_w * 0.5));

            let index = ((y * size + x) * 4) as usize;
            rgba[index] = rgb[0].round() as u8;
            rgba[index + 1] = rgb[1].round() as u8;
            rgba[index + 2] = rgb[2].round() as u8;
            rgba[index + 3] = (alpha * 255.0).round() as u8;
        }
    }

    IconData {
        rgba,
        width: size,
        height: size,
    }
}
