use crate::branding;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2};

const BACKGROUND: Color32 = Color32::from_rgb(11, 15, 21);
const SURFACE: Color32 = Color32::from_rgb(26, 26, 27);
const INK: Color32 = Color32::from_rgb(245, 245, 245);
const MUTED: Color32 = Color32::from_rgb(125, 140, 151);
const ACCENT: Color32 = Color32::from_rgb(0xa2, 0x84, 0xdb);

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub struct LoadingAnimation {
    amount: f32,
    elapsed: f32,
}

impl LoadingAnimation {
    pub fn new() -> Self {
        Self {
            amount: 0.0,
            elapsed: 0.0,
        }
    }

    pub fn update(&mut self, active: bool, dt: f32) {
        let step = dt / if active { 0.45 } else { 0.6 };
        self.amount = (self.amount + if active { step } else { -step }).clamp(0.0, 1.0);
        if self.amount > 0.0 {
            self.elapsed += dt;
        } else {
            self.elapsed = 0.0;
        }
    }

    pub fn amount(&self) -> f32 {
        let t = self.amount.clamp(0.0, 1.0);
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    pub fn is_visible(&self) -> bool {
        self.amount > 0.0
    }

    pub fn paint(&self, ctx: &egui::Context) {
        let opacity = self.amount();
        if opacity <= 0.0 {
            return;
        }

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("secondlook_decoding"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .default_size(screen.size())
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, Sense::click());
                let painter = ui.painter();
                painter.rect_filled(screen, 0.0, with_alpha(BACKGROUND, (216.0 * opacity) as u8));
                branding::paint_background_details(painter, screen, self.elapsed, opacity * 0.9);

                let base_unit = (screen.width().min(screen.height()) / 700.0).clamp(0.75, 1.15);
                let scale = 1.0 + 0.10 * (1.0 - opacity);
                let unit = base_unit * scale;
                let card_center = screen.center();
                let card = Rect::from_center_size(card_center, Vec2::new(370.0, 282.0) * unit);
                painter.rect_filled(
                    card,
                    18.0 * unit,
                    with_alpha(SURFACE, (250.0 * opacity) as u8),
                );
                painter.rect_stroke(
                    card,
                    18.0 * unit,
                    Stroke::new(1.0, MUTED.gamma_multiply(opacity * 0.22)),
                    egui::StrokeKind::Middle,
                );

                let clipped = painter.with_clip_rect(card.shrink(1.0));
                let travel = card.width() + 260.0 * unit;
                let sweep_x = card.left() - 130.0 * unit + (self.elapsed * 0.42).fract() * travel;
                for (width, alpha) in [(96.0, 0.03), (58.0, 0.04), (30.0, 0.055), (12.0, 0.065)] {
                    clipped.line_segment(
                        [
                            pos2(sweep_x, card.top() - 10.0 * unit),
                            pos2(sweep_x - 56.0 * unit, card.bottom() + 10.0 * unit),
                        ],
                        Stroke::new(width * unit, ACCENT.gamma_multiply(opacity * alpha)),
                    );
                }

                let bar_y = card.bottom() - 22.0 * unit;
                let track_w = 240.0 * unit;
                let seg_w = 72.0 * unit;
                let track = Rect::from_center_size(
                    pos2(card_center.x, bar_y),
                    Vec2::new(track_w, 3.0 * unit),
                );
                painter.rect_filled(track, 2.0 * unit, with_alpha(MUTED, (opacity * 32.0) as u8));
                let phase = 0.5 - 0.5 * (self.elapsed * 2.6).cos();
                let seg_x = track.left() + (track_w - seg_w) * phase;
                let seg_rect = Rect::from_min_max(
                    pos2(seg_x, track.top()),
                    pos2(seg_x + seg_w, track.bottom()),
                );
                painter.rect_filled(seg_rect, 2.0 * unit, with_alpha(ACCENT, (opacity * 210.0) as u8));

                let mark_center = pos2(card_center.x, card_center.y - 43.0 * unit);
                let vanish_t = (self.elapsed / 0.95).clamp(0.0, 1.0);
                let ring_alpha = (1.0 - vanish_t * vanish_t * (3.0 - 2.0 * vanish_t)) * opacity;
                if ring_alpha > 0.005 {
                    let expand = 1.0 + vanish_t * 0.16;
                    branding::paint_arc(
                        painter,
                        mark_center,
                        72.0 * unit * expand,
                        -std::f32::consts::TAU * 0.25 + self.elapsed * 0.8,
                        std::f32::consts::TAU * 0.78,
                        Stroke::new(1.1, INK.gamma_multiply(ring_alpha * 0.20)),
                    );
                    branding::paint_arc(
                        painter,
                        mark_center,
                        58.0 * unit * expand,
                        std::f32::consts::TAU * 0.25 - self.elapsed * 1.1,
                        -std::f32::consts::TAU * 0.70,
                        Stroke::new(1.2, ACCENT.gamma_multiply(ring_alpha * 0.38)),
                    );
                }
                branding::paint_mark(
                    painter,
                    Rect::from_center_size(mark_center, Vec2::splat(94.0 * unit)),
                    opacity,
                    1.0,
                );

                let font = FontId::proportional(22.0 * unit);
                let base_word = "декодирую";
                let base_chars: Vec<char> = base_word.chars().collect();
                let full_layout = painter.layout_no_wrap(base_word.to_string(), font.clone(), INK);
                let base_w = full_layout.size().x;
                let text_left = card_center.x - base_w / 2.0 - 5.0 * unit;
                let text_y = card_center.y + 48.0 * unit;
                let typed_count = ((self.elapsed * 16.0).floor() as usize).min(base_chars.len());
                let typed_str: String = base_chars[..typed_count].iter().collect();
                painter.text(
                    pos2(text_left, text_y),
                    Align2::LEFT_CENTER,
                    typed_str,
                    font.clone(),
                    INK.gamma_multiply(opacity),
                );
                if typed_count >= base_chars.len() {
                    let dots = 1 + ((self.elapsed * 2.2) as usize % 3);
                    painter.text(
                        pos2(text_left + base_w + 1.0 * unit, text_y),
                        Align2::LEFT_CENTER,
                        ".".repeat(dots),
                        font,
                        INK.gamma_multiply(opacity * 0.85),
                    );
                }

                paint_symbols(painter, card_center, self.elapsed, unit, opacity);
            });
    }
}

const SYMBOLS: &[&str] = &[
    "0", "1", "<", ">", "{", "}", "[", "]", "+", "=", "*", "#", "/", "%", "±", "×",
];

fn paint_symbols(
    painter: &egui::Painter,
    card_center: Pos2,
    elapsed: f32,
    unit: f32,
    opacity: f32,
) {
    let count = 19;
    let y = card_center.y + 96.0 * unit;
    for index in 0..count {
        let symbol = SYMBOLS[(index * 7) % SYMBOLS.len()];
        let wave = (elapsed * 3.0 - index as f32 * 0.48).sin();
        let pulse = (elapsed * 2.4 - index as f32 * 0.38).sin() * 0.5 + 0.5;
        let x = card_center.x + (index as f32 - (count - 1) as f32 / 2.0) * 14.0 * unit;
        let y_pos = y + wave * 2.4 * unit;
        let color = if index % 4 == 0 { INK } else { ACCENT };
        painter.text(
            pos2(x, y_pos),
            Align2::CENTER_CENTER,
            symbol,
            FontId::monospace(13.0 * unit),
            color.gamma_multiply(opacity * (0.26 + 0.54 * pulse)),
        );
    }
}
