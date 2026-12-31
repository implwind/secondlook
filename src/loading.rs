use crate::analysis::accent;
use crate::{branding, glass};
use crate::i18n::tr;
use crate::settings::Language;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2};

const BACKGROUND: Color32 = Color32::from_rgb(11, 15, 21);
const SURFACE: Color32 = Color32::from_rgb(26, 26, 27);
const INK: Color32 = Color32::from_rgb(245, 245, 245);
const MUTED: Color32 = Color32::from_rgb(125, 140, 151);

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn smoothstep01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub struct LoadingAnimation {
    amount: f32,
    elapsed: f32,
    progress: f32,
    wave_peak: usize,
    was_active: bool,
    dismissed: bool,
}

impl LoadingAnimation {
    pub fn new() -> Self {
        Self {
            amount: 0.0,
            elapsed: 0.0,
            progress: 0.0,
            wave_peak: 1,
            was_active: false,
            dismissed: false,
        }
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
        self.amount = 0.0;
    }

    pub fn wake(&mut self) {
        self.dismissed = false;
    }

    pub fn update(&mut self, active: bool, dt: f32, remaining: usize, beautiful: bool) {
        if !beautiful {
            if active && !self.was_active {
                self.progress = 0.0;
                self.elapsed = 0.0;
                self.dismissed = false;
            }
            self.was_active = active;
            if active {
                self.elapsed += dt;
                self.progress = (0.88 - 0.88 * (-self.elapsed * 1.8).exp()).clamp(0.03, 0.88);
                self.amount = if self.dismissed { 0.0 } else { 1.0 };
            } else {
                self.amount = 0.0;
                self.progress = 0.0;
                self.elapsed = 0.0;
                self.dismissed = false;
            }
            return;
        }

        if !active && self.was_active {
            self.was_active = false;
            self.dismissed = false;
        }
        if active {
            if !self.was_active {
                self.was_active = true;
                self.progress = 0.0;
                self.elapsed = 0.0;
                self.wave_peak = remaining.max(1);
                self.dismissed = false;
            }
            self.wave_peak = self.wave_peak.max(remaining).max(1);
            self.amount = (self.amount + dt / 0.35).clamp(0.0, 1.0);
            self.elapsed += dt;

            let time_curve = (1.0 - (-self.elapsed * 1.5).exp()) * 0.90;
            let real_done = if self.wave_peak > 0 {
                1.0 - (remaining.min(self.wave_peak) as f32 / self.wave_peak as f32)
            } else {
                0.0
            };
            let target = (0.55 * time_curve + 0.45 * real_done).clamp(0.0, 0.93);
            if target > self.progress {
                self.progress += (target - self.progress) * (1.0 - (-dt * 14.0).exp());
            }
            self.progress = self.progress.clamp(0.0, 0.93);
            if self.dismissed {
                self.amount = 0.0;
            }
        } else if self.amount > 0.0 {
            let sprint = 1.0 - (-dt * 13.0).exp();
            self.progress = (self.progress + (1.0 - self.progress) * sprint).clamp(0.0, 1.0);
            if self.amount < 1.0 && self.progress < 0.85 {
                self.amount = (self.amount + dt / 0.15).clamp(0.0, 1.0);
            } else {
                self.amount = (self.amount - dt / 0.42).clamp(0.0, 1.0);
            }
            self.elapsed += dt;
            if self.amount <= 0.0 {
                self.progress = 0.0;
                self.elapsed = 0.0;
                self.wave_peak = 1;
                self.dismissed = false;
            }
        } else {
            self.progress = 0.0;
            self.wave_peak = 1;
            self.elapsed = 0.0;
            self.dismissed = false;
        }
    }

    pub fn amount(&self) -> f32 {
        let t = self.amount.clamp(0.0, 1.0);
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    pub fn is_visible(&self) -> bool {
        self.amount > 0.0
    }

    pub fn paint(
        &self,
        ctx: &egui::Context,
        lang: Language,
        beautiful: bool,
        op_text: &str,
        scene: Option<&glass::GlassScene>,
    ) -> bool {
        let opacity = self.amount();
        if opacity <= 0.0 {
            return false;
        }

        if !beautiful {
            return self.paint_fast(ctx, opacity, lang, op_text, scene);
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
                if glass::is_enabled() {
                    glass::paint(
                        painter,
                        card,
                        scene,
                        egui::Id::unique("loading_beautiful_glass_card"),
                        opacity,
                    );
                } else {
                    painter.rect_filled(
                        card,
                        18.0 * unit,
                        with_alpha(SURFACE, (250.0 * opacity) as u8),
                    );
                    painter.rect_stroke(
                        card,
                        18.0 * unit,
                        Stroke::new(1.0, MUTED.gamma_multiply(opacity * 0.22)),
                        egui::StrokeKind::Inside,
                    );
                }

                let clipped = painter.with_clip_rect(card.shrink(1.0));
                let travel = card.width() + 260.0 * unit;
                let sweep_x = card.left() - 130.0 * unit + (self.elapsed * 0.42).fract() * travel;
                for (width, alpha) in [(96.0, 0.03), (58.0, 0.04), (30.0, 0.055), (12.0, 0.065)] {
                    clipped.line_segment(
                        [
                            pos2(sweep_x, card.top() - 10.0 * unit),
                            pos2(sweep_x - 56.0 * unit, card.bottom() + 10.0 * unit),
                        ],
                        Stroke::new(width * unit, accent().gamma_multiply(opacity * alpha)),
                    );
                }

                let bar_y = card.bottom() - 22.0 * unit;
                let pct = (self.progress * 100.0).round().clamp(0.0, 100.0) as u32;
                painter.text(
                    pos2(card_center.x, bar_y),
                    Align2::CENTER_CENTER,
                    format!("{pct}%"),
                    FontId::monospace(11.5 * unit),
                    MUTED.gamma_multiply(opacity * 0.9),
                );

                let mark_center = pos2(card_center.x, card_center.y - 43.0 * unit);
                let ring_radius = 66.0 * unit;
                let ring_start = -std::f32::consts::TAU * 0.25;
                painter.circle_stroke(
                    mark_center,
                    ring_radius,
                    Stroke::new(2.0, MUTED.gamma_multiply(opacity * 0.16)),
                );
                if self.progress > 0.002 {
                    branding::paint_arc(
                        painter,
                        mark_center,
                        ring_radius,
                        ring_start,
                        std::f32::consts::TAU * self.progress,
                        Stroke::new(6.0, accent().gamma_multiply(opacity * 0.10)),
                    );
                    branding::paint_arc(
                        painter,
                        mark_center,
                        ring_radius,
                        ring_start,
                        std::f32::consts::TAU * self.progress,
                        Stroke::new(2.5, accent().gamma_multiply(opacity * 0.95)),
                    );
                }
                let tip_vis = smoothstep01(self.progress / 0.03)
                    * (1.0 - smoothstep01((self.progress - 0.94) / 0.06));
                if tip_vis > 0.001 {
                    let tip_angle = ring_start + std::f32::consts::TAU * self.progress;
                    let tip = mark_center + egui::Vec2::angled(tip_angle) * ring_radius;
                    painter.circle_filled(
                        tip,
                        2.2 * unit,
                        Color32::from_rgb(235, 222, 255).gamma_multiply(opacity * tip_vis),
                    );
                    painter.circle_filled(
                        tip,
                        6.0 * unit,
                        accent().gamma_multiply(opacity * tip_vis * 0.25),
                    );
                }
                branding::paint_mark(
                    painter,
                    Rect::from_center_size(mark_center, Vec2::splat(84.0 * unit)),
                    opacity,
                    1.0,
                );

                let font = FontId::proportional(22.0 * unit);
                let base_word = tr(lang, "load_word");
                let base_chars: Vec<char> = base_word.chars().collect();
                let full_layout = painter.layout_no_wrap(base_word.to_string(), font.clone(), INK);
                let base_w = full_layout.size().x;
                let text_left = card_center.x - base_w / 2.0 - 5.0 * unit;
                let text_y = card_center.y + 52.0 * unit;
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

                let close_rect = Rect::from_center_size(
                    pos2(card.right() - 20.0 * unit, card.top() + 20.0 * unit),
                    Vec2::splat(24.0 * unit),
                );
                paint_close_button(ui, close_rect, opacity)
            })
            .inner
    }

    fn paint_fast(
        &self,
        ctx: &egui::Context,
        opacity: f32,
        _lang: Language,
        op_text: &str,
        scene: Option<&glass::GlassScene>,
    ) -> bool {
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("secondlook_decoding_fast"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .default_size(screen.size())
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, Sense::click());
                let painter = ui.painter();
                painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(8, 10, 14, 55));

                let card_center = screen.center();
                let card = Rect::from_center_size(card_center, Vec2::new(360.0, 138.0));
                if glass::is_enabled() {
                    glass::paint(
                        painter,
                        card,
                        scene,
                        egui::Id::unique("loading_fast_glass_card"),
                        opacity,
                    );
                } else {
                    painter.rect_filled(card, 12.0, SURFACE.gamma_multiply(opacity));
                    painter.rect_stroke(
                        card,
                        12.0,
                        Stroke::new(1.0, MUTED.gamma_multiply(opacity * 0.28)),
                        egui::StrokeKind::Inside,
                    );
                }

                painter.text(
                    pos2(card_center.x, card.top() + 36.0),
                    Align2::CENTER_CENTER,
                    "secondlook",
                    FontId::proportional(21.0),
                    INK.gamma_multiply(opacity),
                );

                let label = if cfg!(feature = "pro") {
                    format!("{op_text} · {}%", (self.progress * 100.0).round() as u32)
                } else {
                    let dots = ".".repeat(1 + ((self.elapsed * 2.6) as usize % 3));
                    format!("{op_text}{dots}")
                };
                painter.text(
                    pos2(card_center.x, card.top() + 70.0),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(14.5),
                    MUTED.gamma_multiply(opacity * 1.2),
                );

                let bar = Rect::from_center_size(
                    pos2(card_center.x, card.bottom() - 28.0),
                    Vec2::new(card.width() - 48.0, 3.5),
                );
                painter.rect_filled(bar, 2.0, MUTED.gamma_multiply(opacity * 0.18));
                let fill_w = bar.width() * self.progress.clamp(0.02, 1.0);
                if fill_w > 0.5 {
                    painter.rect_filled(
                        Rect::from_min_size(bar.min, Vec2::new(fill_w, bar.height())),
                        2.0,
                        accent().gamma_multiply(opacity * 0.95),
                    );
                }
                if !cfg!(feature = "pro") {
                    let sweep_t = (self.elapsed * 1.1).fract();
                    let sweep_w = bar.width() * 0.22;
                    let sweep_x = bar.left() - sweep_w + (bar.width() + sweep_w * 2.0) * sweep_t;
                    let sweep_rect = Rect::from_min_max(
                        pos2(sweep_x.max(bar.left()), bar.top()),
                        pos2((sweep_x + sweep_w).min(bar.right()), bar.bottom()),
                    );
                    if sweep_rect.width() > 0.5 {
                        painter.rect_filled(sweep_rect, 2.0, accent().gamma_multiply(opacity * 0.55));
                    }
                }

                let close_rect = Rect::from_center_size(
                    pos2(card.right() - 20.0, card.top() + 20.0),
                    Vec2::splat(24.0),
                );
                paint_close_button(ui, close_rect, opacity)
            })
            .inner
    }
}

fn paint_close_button(ui: &mut egui::Ui, rect: Rect, opacity: f32) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with("loading_close"), Sense::click());
    let painter = ui.painter();
    let color = if resp.hovered() { INK } else { MUTED };
    let c = rect.center();
    let r = 4.5;
    painter.line_segment(
        [pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)],
        Stroke::new(1.5, color.gamma_multiply(opacity)),
    );
    painter.line_segment(
        [pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)],
        Stroke::new(1.5, color.gamma_multiply(opacity)),
    );
    resp.clicked()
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
    let y = card_center.y + 98.0 * unit;
    for index in 0..count {
        let symbol = SYMBOLS[(index * 7) % SYMBOLS.len()];
        let wave = (elapsed * 3.0 - index as f32 * 0.48).sin();
        let pulse = (elapsed * 2.4 - index as f32 * 0.38).sin() * 0.5 + 0.5;
        let x = card_center.x + (index as f32 - (count - 1) as f32 / 2.0) * 14.0 * unit;
        let y_pos = y + wave * 2.4 * unit;
        let color = if index % 4 == 0 { INK } else { accent() };
        painter.text(
            pos2(x, y_pos),
            Align2::CENTER_CENTER,
            symbol,
            FontId::monospace(13.0 * unit),
            color.gamma_multiply(opacity * (0.26 + 0.54 * pulse)),
        );
    }
}
