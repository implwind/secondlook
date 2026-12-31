use std::sync::{Mutex, OnceLock};

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Shape, Stroke, pos2, vec2};

const TIP_DELAY_SECS: f64 = 0.42;

struct TipState {
    candidate: Option<String>,
    active_text: String,
    active_since: f64,
    shown_pos: Option<Pos2>,
    visible: bool,
}

impl Default for TipState {
    fn default() -> Self {
        Self {
            candidate: None,
            active_text: String::new(),
            active_since: 0.0,
            shown_pos: None,
            visible: false,
        }
    }
}

static STORE: OnceLock<Mutex<TipState>> = OnceLock::new();

fn store() -> &'static Mutex<TipState> {
    STORE.get_or_init(|| Mutex::new(TipState::default()))
}

pub fn disable_builtin_tooltips(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.interaction.tooltip_delay = 1.0e9;
        s.interaction.tooltip_grace_time = 0.0;
    });
}

pub fn begin_frame() {
    let mut st = store().lock().unwrap_or_else(|e| e.into_inner());
    st.candidate = None;
}

pub fn submit(text: String) {
    if text.trim().is_empty() {
        return;
    }
    let mut st = store().lock().unwrap_or_else(|e| e.into_inner());
    st.candidate = Some(text);
}

pub trait SlTip: Sized {
    fn sl_tip(self, text: impl Into<egui::WidgetText>) -> Self;
}

impl SlTip for egui::Response {
    fn sl_tip(self, text: impl Into<egui::WidgetText>) -> Self {
        if self.enabled() && self.hovered() {
            let s = text.into();
            submit(s.text().to_owned());
        }
        self
    }
}

pub fn end_frame(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let any_down = ctx.input(|i| i.pointer.any_down());
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let screen = ctx.content_rect();

    let mut to_show: Option<(String, Pos2, f32)> = None;
    let mut needs_repaint = false;
    {
        let mut st = store().lock().unwrap_or_else(|e| e.into_inner());
        match (st.candidate.clone(), pointer_pos) {
            (Some(cand), Some(pp)) if !any_down => {
                if st.active_text != cand {
                    st.active_text = cand.clone();
                    st.active_since = now;
                    st.shown_pos = None;
                    st.visible = false;
                }
                let elapsed = now - st.active_since;
                if elapsed >= TIP_DELAY_SECS {
                    if !st.visible || st.shown_pos.is_none() {
                        st.visible = true;
                        needs_repaint = true;
                        let font = FontId::proportional(11.5);
                        let sz = ctx
                            .fonts_mut(|f| f.layout(cand.clone(), font, Color32::WHITE, 360.0))
                            .size();
                        let pad = vec2(11.0, 7.0);
                        let bw = sz.x + pad.x * 2.0;
                        let bh = sz.y + pad.y * 2.0;

                        let mut x = pp.x + 16.0;
                        let mut y = pp.y + 22.0;
                        if x + bw > screen.right() - 6.0 {
                            x = (pp.x - bw - 16.0).max(screen.left() + 6.0);
                        }
                        if y + bh > screen.bottom() - 6.0 {
                            y = (pp.y - bh - 18.0).max(screen.top() + 6.0);
                        }
                        st.shown_pos = Some(pos2(x, y));
                    }
                } else {
                    if st.visible {
                        st.visible = false;
                    }
                    needs_repaint = true;
                }

                if st.visible && let Some(pos) = st.shown_pos {
                    let fade = if cfg!(feature = "pro") {
                        1.0
                    } else {
                        ((elapsed - TIP_DELAY_SECS) / 0.16).clamp(0.0, 1.0) as f32
                    };
                    to_show = Some((st.active_text.clone(), pos, fade));
                    if fade < 1.0 {
                        needs_repaint = true;
                    }
                }
            }
            _ => {
                if st.visible || !st.active_text.is_empty() {
                    st.visible = false;
                    st.active_text.clear();
                    st.shown_pos = None;
                    needs_repaint = true;
                }
            }
        }
    }

    if let Some((text, origin, alpha)) = to_show {
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("sl_painter_only_tip_layer"));
        let painter = egui::Painter::new(ctx.clone(), layer, screen);
        let a = alpha.clamp(0.0, 1.0);
        let font = FontId::proportional(11.5);
        let txt_col = Color32::from_rgba_unmultiplied(232, 234, 240, (255.0 * a) as u8);
        let galley = painter.layout(text, font, txt_col, 360.0);
        let sz = galley.size();
        let pad = vec2(11.0, 7.0);
        let rect = Rect::from_min_size(origin, sz + pad * 2.0);
        painter.rect_filled(
            rect.translate(vec2(0.0, 3.0)),
            8.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, (90.0 * a) as u8),
        );
        painter.rect_filled(
            rect,
            8.0,
            Color32::from_rgba_unmultiplied(28, 29, 36, crate::settings::ui_bg_alpha((242.0 * a) as u8)),
        );
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.0, Color32::from_white_alpha((34.0 * a) as u8)),
            egui::StrokeKind::Inside,
        );
        painter.add(Shape::galley(pos2(rect.left() + pad.x, rect.top() + pad.y), galley, txt_col));
    }

    if needs_repaint {
        ctx.request_repaint();
    }
}
