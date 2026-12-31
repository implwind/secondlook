use crate::analysis::{INK, accent};
use crate::glass::{self, GlassChip};
use crate::tips::SlTip;
use eframe::egui::{self, Color32, FontId, Rect, Sense, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug)]
pub struct SliderOpts {
    pub default_val: f32,
    pub plus: bool,
    pub suffix: &'static str,
    pub clip_limit: Option<Rect>,
    pub text_scale: f32,
    pub enabled: bool,
}

#[derive(Clone, Copy, Default)]
struct SwitchState {
    init: bool,
    pos: f32,
    vel: f32,
    press: f32,
    press_vel: f32,
    down: bool,
    dragging: bool,
    press_x: f32,
}

#[derive(Clone, Copy, Default)]
struct SliderState {
    init: bool,
    disp: f32,
    disp_vel: f32,
    press: f32,
    press_vel: f32,
    down: bool,
    dragging: bool,
}

fn step_spring(value: &mut f32, vel: &mut f32, target: f32, k: f32, c: f32, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);
    if dt <= 0.0 {
        return;
    }
    let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = -k * (*value - target) - c * *vel;
        *vel += a * h;
        *value += *vel * h;
    }
}

fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        lerp_f(a.r() as f32, b.r() as f32, t).round() as u8,
        lerp_f(a.g() as f32, b.g() as f32, t).round() as u8,
        lerp_f(a.b() as f32, b.b() as f32, t).round() as u8,
        lerp_f(a.a() as f32, b.a() as f32, t).round() as u8,
    )
}

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn paint_solid_thumb(painter: &egui::Painter, rect: Rect, alpha: f32, squareness: f32) {
    if rect.width() < 2.0 || rect.height() < 2.0 || alpha <= 0.01 {
        return;
    }
    let rad = (rect.height() * 0.5 * squareness).min(rect.width() * 0.5);
    let sh_a = (64.0 * alpha).round().clamp(0.0, 255.0) as u8;
    painter.rect_filled(
        rect.translate(vec2(0.0, 1.4)),
        rad,
        Color32::from_rgba_unmultiplied(0, 0, 0, sh_a),
    );
    let col = Color32::from_rgba_unmultiplied(250, 250, 253, (255.0 * alpha).round() as u8);
    painter.rect_filled(rect, rad, col);
}

pub fn edge_fade(center: egui::Pos2, clip_limit: Option<Rect>, margin: f32) -> f32 {
    if let Some(cl) = clip_limit {
        let dx = (center.x - cl.left()).min(cl.right() - center.x);
        let dy = (center.y - cl.top()).min(cl.bottom() - center.y);
        smooth01(dx.min(dy) / margin.max(1.0))
    } else {
        1.0
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_lens_thumb(
    ui: &egui::Ui,
    rect: Rect,
    scene: &glass::GlassScene,
    id: egui::Id,
    alpha: f32,
    clip_limit: Option<Rect>,
) {
    let alpha = alpha * edge_fade(rect.center(), clip_limit, 16.0) * ui.painter().opacity();
    if rect.width() < 2.0 || rect.height() < 2.0 || alpha <= 0.01 || !glass::is_enabled() {
        return;
    }
    let rad = rect.height() * 0.5;
    let over = glass::ShapeOverrides {
        radius: Some(rad),
        tint: Some([246, 248, 255]),
        tint_alpha: Some(0.06),
        brightness: Some(1.12),
        rim_alpha: Some((glass::params().rim_alpha + 0.18).min(0.85)),
        ..glass::ShapeOverrides::default()
    };
    ui.painter().add(glass::make_shape_over_clipped(
        rect,
        Some(scene),
        id.with("lens_glass"),
        alpha,
        over,
        None,
    ));
}

pub fn toggle_at(
    ui: &mut egui::Ui,
    track_rect: Rect,
    id: egui::Id,
    value: &mut bool,
    tip: &str,
    clip_limit: Option<Rect>,
    enabled: bool,
) -> bool {
    let hit_rect = track_rect.expand2(Vec2::new(5.0, 3.0));
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let resp = ui.interact(hit_rect, id, sense);

    let mut st = ui.ctx().data(|d| d.get_temp::<SwitchState>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.pos = if *value { 1.0 } else { 0.0 };
    }

    let (btn_down_raw, pointer_x, pointer_pos, press_origin) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()).map(|p| p.x),
            i.pointer.hover_pos(),
            i.pointer.press_origin(),
        )
    });
    let btn_down = enabled && btn_down_raw;

    let mut changed = false;

    if cfg!(feature = "pro") {
        if !enabled {
            st.down = false;
            st.dragging = false;
        } else if btn_down {
            if !st.down
                && resp.is_pointer_button_down_on()
                && press_origin.map(|po| hit_rect.contains(po)).unwrap_or(false)
            {
                st.down = true;
                st.dragging = false;
                st.press_x = press_origin.map(|p| p.x).unwrap_or(pointer_x.unwrap_or(track_rect.center().x));
            }
            if st.down && !st.dragging {
                let px = pointer_x.unwrap_or(st.press_x);
                if (px - st.press_x).abs() > 6.0 {
                    st.dragging = true;
                }
            }
        } else if st.down {
            if !st.dragging && pointer_pos.map(|p| track_rect.expand(20.0).contains(p)).unwrap_or(true) {
                *value = !*value;
                changed = true;
            }
            st.down = false;
            st.dragging = false;
            st.press_x = 0.0;
        }
    } else if !enabled {
        st.down = false;
        st.dragging = false;
    } else if btn_down {
        if !st.down
            && resp.is_pointer_button_down_on()
            && press_origin.map(|po| hit_rect.contains(po)).unwrap_or(false)
        {
            st.down = true;
            st.dragging = false;
            st.press_x = press_origin.map(|p| p.x).unwrap_or(pointer_x.unwrap_or(track_rect.center().x));
        }
        if st.down {
            let px = pointer_x.unwrap_or(st.press_x);
            if !st.dragging && (px - st.press_x).abs() > 6.0 {
                st.dragging = true;
            }
        }
    } else if st.down {
        if st.dragging {
            let want_on = st.pos >= 0.5;
            if want_on != *value {
                *value = want_on;
                changed = true;
            }
        } else if pointer_pos.map(|p| track_rect.expand(20.0).contains(p)).unwrap_or(true) {
            *value = !*value;
            changed = true;
        }
        st.down = false;
        st.dragging = false;
        st.press_x = 0.0;
    }

    let perf = glass::perf_mode();
    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let gp = glass::params();

    let new_sw = cfg!(feature = "pro") && crate::settings::pro_style().sw_new_view;
    let (base_h, knob_w, inset) = if new_sw {
        let ps = crate::settings::pro_style();
        let pad = ps.sw_pad.clamp(1.0, 4.0);
        let bh = (track_rect.height() - pad * 2.0).max(6.0);
        let kw = (bh * ps.sw_knob_ratio)
            .clamp(bh, (track_rect.width() - pad * 2.0).max(bh));
        (bh, kw, kw * 0.5 + pad)
    } else if cfg!(feature = "pro") {
        let bh = (track_rect.height() - 6.0).max(6.0);
        (bh, bh, bh * 0.5 + 3.0)
    } else {
        let bh = (track_rect.height() - 3.0).max(8.0);
        let kw = (bh * gp.sw_thumb_w).clamp(bh, (track_rect.width() - 5.0).max(bh));
        (bh, kw, kw * 0.5 + 1.5)
    };
    let min_cx = track_rect.left() + inset;
    let max_cx = (track_rect.right() - inset).max(min_cx);

    let target_pos = if cfg!(feature = "pro") {
        if *value { 1.0 } else { 0.0 }
    } else if st.down && st.dragging {
        let px = pointer_x.unwrap_or(track_rect.center().x);
        let raw = (px - min_cx) / (max_cx - min_cx).max(1.0);
        if raw < 0.0 {
            raw * 0.25
        } else if raw > 1.0 {
            1.0 + (raw - 1.0) * 0.25
        } else {
            raw
        }
        .clamp(-0.10, 1.10)
    } else if *value {
        1.0
    } else {
        0.0
    };

    if perf {
        st.pos = target_pos.clamp(0.0, 1.0);
        st.vel = 0.0;
        st.press = 0.0;
        st.press_vel = 0.0;
    } else {
        if st.down && st.dragging {
            step_spring(&mut st.pos, &mut st.vel, target_pos, 900.0, 50.0, dt);
        } else {
            step_spring(&mut st.pos, &mut st.vel, target_pos, 520.0, 31.0, dt);
        }
        let pk = 360.0f32;
        let pc = if st.down {
            2.0 * pk.sqrt() * 1.08
        } else {
            2.0 * pk.sqrt() * 1.24
        };
        step_spring(&mut st.press, &mut st.press_vel, if st.down { 1.0 } else { 0.0 }, pk, pc, dt);
        if st.press < 0.0 {
            st.press = 0.0;
        }
    }

    let pos_anim = st.pos.clamp(-0.06, 1.06);
    let color_t = smooth01((st.pos.clamp(0.0, 1.0) - 0.1) / 0.8);
    let off_col = if new_sw { Color32::from_rgb(44, 46, 54) } else { Color32::from_rgb(60, 62, 70) };
    let track_col = lerp_color(off_col, accent(), color_t);
    let painter = ui.painter();
    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let snap = |v: f32| (v * ppp).round() / ppp;
    let ty0 = snap(track_rect.top());
    let ty1 = (snap(track_rect.bottom())).max(ty0 + 1.0);
    let track_draw = Rect::from_min_max(pos2(track_rect.left(), ty0), pos2(track_rect.right(), ty1));
    let track_rad = track_draw.height() * 0.5;

    painter.rect_filled(track_draw, track_rad, track_col);
    painter.rect_stroke(
        track_draw,
        track_rad,
        Stroke::new(1.0, Color32::from_white_alpha(if new_sw { 30 } else if *value { 22 } else { 14 })),
        egui::StrokeKind::Inside,
    );

    let press_c = st.press.clamp(0.0, 1.2);
    let cx = if max_cx > min_cx {
        lerp_f(min_cx, max_cx, pos_anim)
    } else {
        track_rect.center().x
    };
    let cy = track_draw.center().y;

    let s_factor = gp.sw_lens_scale.clamp(0.8, 1.9);
    let target_lens_h = (track_rect.height() * (1.0 + 0.34 * s_factor)).min(track_rect.height() * 1.85);
    let base_lens_w = (knob_w * 1.85).max(track_rect.width() * 0.95);
    let target_lens_w = (base_lens_w * (0.72 + 0.28 * s_factor)).min(track_rect.width() * 1.45);
    let lens_w = lerp_f(knob_w, target_lens_w, press_c);
    let lens_h = lerp_f(base_h, target_lens_h, press_c);

    let solid_alpha = 1.0 - smooth01(press_c / 0.55);
    let solid_w = lerp_f(knob_w, knob_w * 1.14, press_c);
    let solid_h = lerp_f(base_h, base_h * 1.06, press_c);
    let solid_rect = Rect::from_center_size(pos2(cx, cy), Vec2::new(solid_w, solid_h));
    if new_sw {
        let rad = (solid_rect.height() * 0.5).min(solid_rect.width() * 0.5);
        painter.rect_filled(solid_rect, rad, Color32::from_rgb(252, 252, 255));
        painter.rect_stroke(
            solid_rect,
            rad,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 48)),
            egui::StrokeKind::Inside,
        );
    } else {
        paint_solid_thumb(painter, solid_rect, solid_alpha, 1.0);
    }

    let glass_on = glass::is_enabled();
    let lens_alpha = smooth01((press_c - 0.06) / 0.34);
    if glass_on && lens_alpha > 0.01 {
        let lens_rect = Rect::from_center_size(pos2(cx, cy), Vec2::new(lens_w, lens_h));
        let scene = glass::chip_scene(
            ui.visuals().panel_fill,
            [Some(GlassChip {
                rect: track_draw,
                radius: track_rad,
                color: track_col,
            }), None],
        );
        paint_lens_thumb(ui, lens_rect, &scene, id, lens_alpha, clip_limit);
    }

    let active_anim = !perf
        && (st.down
            || (st.pos - if *value { 1.0 } else { 0.0 }).abs() > 0.001
            || st.vel.abs() > 0.01
            || st.press.abs() > 0.001
            || st.press_vel.abs() > 0.02);
    if active_anim {
        ui.ctx().request_repaint();
    }

    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    if enabled && !tip.is_empty() && !st.down && !st.dragging {
        resp.sl_tip(tip);
    }

    changed
}

pub fn ios_toggle_row(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    tip: &str,
    value: &mut bool,
) -> bool {
    ios_toggle_row_opts(ui, id, label, tip, value, None)
}

pub fn ios_toggle_row_opts(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    tip: &str,
    value: &mut bool,
    clip_limit: Option<Rect>,
) -> bool {
    ios_toggle_row_opts_enabled(ui, id, label, tip, value, clip_limit, true)
}

#[allow(clippy::too_many_arguments)]
pub fn ios_toggle_row_opts_enabled(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    tip: &str,
    value: &mut bool,
    clip_limit: Option<Rect>,
    enabled: bool,
) -> bool {
    let avail_w = ui.available_width();
    let row_h = 26.0;
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, row_h), Sense::hover());
    let (tw, th) = if cfg!(feature = "pro") {
        let ps = crate::settings::pro_style();
        if ps.sw_new_view {
            (ps.sw_track_w.clamp(28.0, 68.0), ps.sw_track_h.clamp(16.0, 24.0))
        } else {
            (32.0, 20.0)
        }
    } else {
        (48.0, 20.0)
    };
    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let cy = ((row_rect.center().y * ppp).round()) / ppp;
    let track_rect = Rect::from_center_size(
        pos2(row_rect.right() - tw * 0.5 - 2.0, cy),
        Vec2::new(tw, th),
    );
    let label_rect = Rect::from_min_max(
        pos2(row_rect.left(), row_rect.top()),
        pos2(track_rect.left() - 10.0, row_rect.bottom()),
    );
    ui.painter().with_clip_rect(label_rect).text(
        pos2(label_rect.left(), row_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        INK,
    );
    toggle_at(ui, track_rect, id, value, tip, clip_limit, enabled)
}

pub fn ios_slider_at(
    ui: &mut egui::Ui,
    area: Rect,
    id: egui::Id,
    val: &mut f32,
    min: f32,
    max: f32,
    decimals: usize,
    opts: SliderOpts,
) -> bool {
    if max <= min {
        return false;
    }
    let gp = glass::params();
    let ps = crate::settings::pro_style();
    let new_sl = cfg!(feature = "pro") && ps.sl_new_view;
    let val_col_w = 56.0f32;
    let gap_val = 8.0f32;
    let track_left = area.left() + 2.0;
    let track_right = (area.right() - val_col_w - gap_val).max(track_left + 20.0);
    let base_kw = if new_sl {
        ps.sl_knob_w.clamp(12.0, 40.0)
    } else if cfg!(feature = "pro") {
        16.0
    } else {
        gp.sl_knob_w.clamp(14.0, 40.0)
    };
    let min_cx = track_left + base_kw * 0.5;
    let max_cx = (track_right - base_kw * 0.5).max(min_cx);

    let ppp = ui.ctx().pixels_per_point().max(0.25);
    let snap = |v: f32| (v * ppp).round() / ppp;
    let track_h = if new_sl {
        ps.sl_track_h.clamp(3.0, 12.0)
    } else if cfg!(feature = "pro") {
        4.0
    } else {
        gp.slider_track_h.clamp(2.5, 8.0)
    };
    let track_cy = snap(area.center().y);
    let track_y0 = snap(track_cy - track_h * 0.5);
    let track_y1 = (track_y0 + (track_h * ppp).round() / ppp).max(track_y0 + 1.0);
    let track_rect = Rect::from_min_max(pos2(track_left, track_y0), pos2(track_right, track_y1));
    let track_rad = track_rect.height() * 0.5;

    let hit_rect = Rect::from_min_max(
        pos2(area.left(), area.top()),
        pos2(track_right + gp.sl_knob_w * 0.5, area.bottom()),
    );
    let sense = if opts.enabled { Sense::click_and_drag() } else { Sense::hover() };
    let sresp = ui.interact(area, id.with("hit"), sense);

    let mut st = ui.ctx().data(|d| d.get_temp::<SliderState>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.disp = *val;
    }

    let (btn_down_raw, pointer_pos, press_origin) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
            i.pointer.press_origin(),
        )
    });
    let btn_down = opts.enabled && btn_down_raw;
    let mut changed = false;

    let value_to_t = |v: f32| ((v - min) / (max - min)).clamp(0.0, 1.0);
    let round_val = |v: f32| -> f32 {
        let factor = 10f32.powi(decimals as i32);
        ((v * factor).round() / factor).clamp(min, max)
    };
    let x_to_value = |x: f32| {
        let t = ((x - min_cx) / (max_cx - min_cx).max(1.0)).clamp(0.0, 1.0);
        min + t * (max - min)
    };

    if !btn_down {
        st.down = false;
        st.dragging = false;
    } else {
        if !st.down && sresp.is_pointer_button_down_on() && press_origin.map(|po| hit_rect.contains(po)).unwrap_or(false) {
            st.down = true;
            st.dragging = true;
            if let Some(po) = press_origin {
                let nv = round_val(x_to_value(po.x));
                if (nv - *val).abs() > 1e-6 {
                    *val = nv;
                    changed = true;
                }
            }
        }
        if st.down && st.dragging {
            if let Some(pp) = pointer_pos {
                let nv = round_val(x_to_value(pp.x));
                if (nv - *val).abs() > 1e-6 {
                    *val = nv;
                    changed = true;
                }
            }
        }
    }

    if opts.enabled && sresp.double_clicked() {
        let dv = round_val(opts.default_val);
        if (*val - dv).abs() > 1e-6 {
            *val = dv;
            changed = true;
        }
        st.dragging = false;
        st.down = false;
    }

    let perf = glass::perf_mode();
    let dt = ui.input(|i| i.stable_dt).min(0.05).max(0.0005);
    if perf {
        st.disp = *val;
        st.disp_vel = 0.0;
        st.press = 0.0;
        st.press_vel = 0.0;
    } else {
        if st.dragging {
            step_spring(&mut st.disp, &mut st.disp_vel, *val, 2600.0, 85.0, dt);
        } else {
            step_spring(&mut st.disp, &mut st.disp_vel, *val, 780.0, 40.0, dt);
            st.disp_vel = st.disp_vel.min(500.0).max(-500.0);
        }
        let pk = 380.0f32;
        let pc = if st.down {
            2.0 * pk.sqrt() * 1.10
        } else {
            2.0 * pk.sqrt() * 1.25
        };
        step_spring(&mut st.press, &mut st.press_vel, if st.down { 1.0 } else { 0.0 }, pk, pc, dt);
        if st.press < 0.0 {
            st.press = 0.0;
        }
    }

    let disp_t = value_to_t(st.disp);
    let draw_cx = lerp_f(min_cx, max_cx, disp_t);

    let painter = ui.painter();
    let rail_bg = if new_sl { Color32::from_rgb(58, 60, 68) } else { Color32::from_rgb(80, 82, 92) };
    painter.rect_filled(track_rect, track_rad, rail_bg);

    let fill_right = draw_cx.max(track_left);
    let fill_w = (fill_right.min(track_right) - track_left).max(0.0);
    if fill_w > 0.35 {
        let fill_rect = Rect::from_min_max(track_rect.min, pos2((track_left + fill_w).min(track_right), track_rect.max.y));
        let frad = track_rad.min(fill_rect.width() * 0.5);
        painter.rect_filled(fill_rect, frad, accent());
    }

    let press_c = st.press.clamp(0.0, 1.2);
    let scale = 1.0 + (gp.sl_knob_scale.clamp(1.0, 2.2) - 1.0) * press_c;
    let (bh, bw) = if new_sl {
        (ps.sl_knob_h.clamp(10.0, 24.0), ps.sl_knob_w.clamp(12.0, 40.0))
    } else if cfg!(feature = "pro") {
        (16.0, 16.0)
    } else {
        let bh0 = gp.sl_knob_h.clamp(8.0, 24.0) * scale;
        (bh0, (gp.sl_knob_w.clamp(14.0, 40.0) * scale).max(bh0 * 1.5))
    };

    let thumb_rect = Rect::from_center_size(pos2(draw_cx, track_rect.center().y), Vec2::new(bw, bh));

    let glass_on = glass::is_enabled();
    let solid_alpha = 1.0 - smooth01(press_c / 0.55);
    if new_sl {
        let rad = ps.sl_knob_rad.clamp(0.0, 12.0).min(bw * 0.5).min(bh * 0.5);
        painter.rect_filled(thumb_rect, rad, Color32::from_rgb(252, 252, 255));
        painter.rect_stroke(
            thumb_rect,
            rad,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 55)),
            egui::StrokeKind::Inside,
        );
        painter.rect_stroke(track_rect, track_rad, Stroke::new(1.0, Color32::from_white_alpha(24)), egui::StrokeKind::Inside);
    } else {
        let sq = if cfg!(feature = "pro") { 1.0 } else { 0.84 };
        paint_solid_thumb(painter, thumb_rect, solid_alpha, sq);
    }

    let lens_alpha = smooth01((press_c - 0.06) / 0.34);
    if glass_on && lens_alpha > 0.01 {
        let fill_chip = if fill_w > 0.3 {
            let fr = Rect::from_min_max(
                track_rect.min,
                pos2((track_left + fill_w).min(track_right), track_rect.max.y),
            );
            Some(GlassChip {
                rect: fr,
                radius: track_rad,
                color: accent(),
            })
        } else {
            None
        };
        let scene = glass::chip_scene(
            Color32::from_rgb(28, 29, 35),
            [
                Some(GlassChip {
                    rect: track_rect,
                    radius: track_rad,
                    color: rail_bg,
                }),
                fill_chip,
            ],
        );
        paint_lens_thumb(ui, thumb_rect, &scene, id, lens_alpha, opts.clip_limit);
    }

    let val_rect = Rect::from_min_max(
        pos2(track_right + gap_val, area.center().y - 11.0),
        pos2(track_right + gap_val + val_col_w, area.center().y + 11.0),
    );
    painter.rect_filled(val_rect, 6.0, Color32::from_rgb(32, 33, 40));
    let text = if opts.plus {
        format!("{:+.*}{}", decimals, *val, opts.suffix)
    } else {
        format!("{:.*}{}", decimals, *val, opts.suffix)
    };
    let base_fs = (11.0 * opts.text_scale).clamp(5.0, 16.0);
    let vw = painter.layout_no_wrap(text.clone(), FontId::proportional(base_fs), INK).size().x;
    let vfs = if vw > val_rect.width() - 6.0 {
        (base_fs * (val_rect.width() - 6.0) / vw).max(5.0)
    } else {
        base_fs
    };
    painter.text(
        val_rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(vfs),
        INK,
    );

    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    if !perf
        && (st.down
            || (st.disp - *val).abs() > (max - min) * 0.0002
            || st.disp_vel.abs() > (max - min) * 0.01
            || st.press.abs() > 0.002
            || st.press_vel.abs() > 0.02)
    {
        ui.ctx().request_repaint();
    }

    changed
}
