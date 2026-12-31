use crate::analysis::{ALERT, INK, accent, accent_ink_for};
use crate::glass::{self, ShapeOverrides};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Copy, Default)]
struct BtnState {
    init: bool,
    t: f32,
    vel: f32,
    extra: f32,
    extra_vel: f32,
    down: bool,
    dragging: bool,
    press_pos: Pos2,
    off: Vec2,
    off_vel: Vec2,
    svec: Vec2,
    svel: Vec2,
}

pub struct GlassBtnResponse {
    pub inner: egui::Response,
    clicked_flag: bool,
    pressed_flag: bool,
    tip_ok: bool,
}

impl GlassBtnResponse {
    pub fn clicked(&self) -> bool {
        self.clicked_flag
    }

    pub fn pressed(&self) -> bool {
        self.pressed_flag
    }

    pub fn sl_tip(self, text: impl Into<egui::WidgetText>) -> Self {
        if self.tip_ok && self.inner.hovered() {
            let s = text.into();
            crate::tips::submit(s.text().to_owned());
        }
        self
    }
}

fn spring(value: &mut f32, vel: &mut f32, target: f32, k: f32, c: f32, dt: f32) {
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

fn spring_vec(value: &mut Vec2, vel: &mut Vec2, target: Vec2, k: f32, c: f32, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);
    if dt <= 0.0 {
        return;
    }
    let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = (*value - target) * (-k) - *vel * c;
        *vel += a * h;
        *value += *vel * h;
    }
}

fn center_alloc(ui: &mut egui::Ui, w: f32, h: f32) -> Rect {
    let avail = ui.available_rect_before_wrap();
    let w_eff = w.min(avail.width()).max(20.0);
    let r = Rect::from_min_size(
        pos2(avail.center().x - w_eff * 0.5, avail.top()),
        vec2(w_eff, h),
    );
    ui.allocate_rect(r, Sense::hover());
    r
}

#[allow(clippy::too_many_arguments)]
pub fn glass_button_clipped(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    id: egui::Id,
    label: &str,
    scene: Option<&glass::GlassScene>,
    accent_style: bool,
    danger: bool,
    clip_limit: Option<Rect>,
) -> GlassBtnResponse {
    glass_button_clipped_opts(ui, w, h, id, label, scene, accent_style, danger, clip_limit, true)
}

#[allow(clippy::too_many_arguments)]
pub fn glass_button_clipped_opts(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    id: egui::Id,
    label: &str,
    scene: Option<&glass::GlassScene>,
    accent_style: bool,
    danger: bool,
    clip_limit: Option<Rect>,
    enabled: bool,
) -> GlassBtnResponse {
    let r = center_alloc(ui, w, h);
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let resp = ui.interact(r, id, sense);

    let (btn_down_raw, button_pressed, pointer_pos, press_origin) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.button_pressed(egui::PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
            i.pointer.press_origin(),
        )
    });
    let btn_down = enabled && btn_down_raw;
    let pressed_flag = enabled && button_pressed && resp.is_pointer_button_down_on();

    let mut st = ui.ctx().data(|d| d.get_temp::<BtnState>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.press_pos = Pos2::ZERO;
    }

    let gp = glass::params();
    let perf = glass::perf_mode();
    let draggable = enabled && gp.buttons_draggable && glass::is_enabled() && !perf;
    let hit_r = r.expand(2.0);

    let mut clicked_flag = false;
    if !enabled {
        st.down = false;
        st.dragging = false;
    } else if btn_down {
        if !st.down && resp.is_pointer_button_down_on() && press_origin.map(|po| hit_r.contains(po)).unwrap_or(false) {
            st.down = true;
            st.dragging = false;
            st.press_pos = press_origin.unwrap_or(pos2(r.center().x, r.center().y));
        }
        if st.down && !st.press_pos.x.is_finite() {
            st.press_pos = pos2(r.center().x, r.center().y);
        }
        if st.down && !st.dragging {
            if let Some(pp) = pointer_pos {
                if (pp - st.press_pos).length() > 7.0 {
                    st.dragging = true;
                }
            }
        }
    } else if st.down {
        let inside_home = pointer_pos
            .map(|p| r.expand(14.0).contains(p))
            .unwrap_or(false);
        if !st.dragging {
            clicked_flag = true;
        } else if inside_home {
            clicked_flag = false;
        }
        st.down = false;
        st.dragging = false;
    }

    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let hovered_now = enabled && pointer_pos.map(|p| r.contains(p)).unwrap_or(false) && !st.down;
    let pressed_visual = st.down && !st.dragging;

    if perf {
        st.t = 0.0;
        st.vel = 0.0;
        st.extra = 0.0;
        st.extra_vel = 0.0;
        st.off = Vec2::ZERO;
        st.off_vel = Vec2::ZERO;
        st.svec = Vec2::ZERO;
        st.svel = Vec2::ZERO;
    } else {
        spring(
            &mut st.t,
            &mut st.vel,
            if pressed_visual { 1.0 } else { 0.0 },
            480.0,
            if pressed_visual { 2.0 * 480.0f32.sqrt() * 1.1 } else { 2.0 * 480.0f32.sqrt() * 1.25 },
            dt,
        );
        spring(
            &mut st.extra,
            &mut st.extra_vel,
            if hovered_now { 1.0 } else { 0.0 },
            380.0,
            2.0 * 380.0f32.sqrt(),
            dt,
        );

        let (target_off, k_o, c_ratio_o, k_s, c_ratio_s) = if st.down && draggable {
            let cur = pointer_pos.unwrap_or(st.press_pos);
            let raw = cur - st.press_pos;
            let len = raw.length();
            let resist = gp.phys_resist.clamp(0.0, 10.0);
            let factor = 1.0 / (1.0 + resist * len / 55.0);
            let t_off = raw * factor;
            (t_off, gp.phys_follow_k * 1.4, 1.05, gp.phys_follow_k, 0.95)
        } else {
            let k = gp.phys_spring_k.clamp(100.0, 900.0);
            (Vec2::ZERO, k, gp.phys_damping.clamp(0.45, 1.4), k * 0.85, gp.phys_damping.clamp(0.45, 1.4))
        };
        spring_vec(&mut st.off, &mut st.off_vel, target_off, k_o, 2.0 * k_o.sqrt() * c_ratio_o, dt);
        spring_vec(&mut st.svec, &mut st.svel, target_off, k_s, 2.0 * k_s.sqrt() * c_ratio_s, dt);
        if st.off.length_sq() < 0.002 && st.off_vel.length_sq() < 0.002 && !st.down {
            st.off = Vec2::ZERO;
            st.off_vel = Vec2::ZERO;
            st.svec = Vec2::ZERO;
            st.svel = Vec2::ZERO;
        }
    }

    let press_c = st.t.clamp(0.0, 1.2);
    let hover_c = st.extra.clamp(0.0, 1.0);
    let press_scale = (1.0 - 0.045 * press_c + 0.012 * hover_c).max(0.88);

    let off = if draggable { st.off } else { Vec2::ZERO };
    let sv = if draggable { st.svec } else { Vec2::ZERO };
    let stretch_k = gp.phys_stretch.clamp(0.0, 2.5);

    let draw_c = r.center() + off * 0.68 + sv * 0.14;
    let sx = sv.x.abs();
    let sy = sv.y.abs();
    let grow_w = sx * 0.62 * stretch_k;
    let grow_h = sy * 0.62 * stretch_k;
    let shrink_w = (grow_h * 0.30).min(r.width() * 0.24);
    let shrink_h = (grow_w * 0.30).min(r.height() * 0.30);

    let w_draw = ((r.width() * press_scale) + grow_w - shrink_w).max(r.width() * 0.45);
    let h_draw = ((r.height() * press_scale) + grow_h - shrink_h).max(r.height() * 0.45);
    let draw_rect = Rect::from_center_size(draw_c, vec2(w_draw, h_draw));
    let rad = draw_rect.height() * 0.5;
    let painter = ui.painter();

    if glass::is_enabled() {
        let over = ShapeOverrides {
            radius: Some(rad),
            brightness: Some(1.15 + 0.10 * hover_c),
            rim_alpha: if accent_style {
                Some((gp.rim_alpha + 0.12).min(0.85))
            } else {
                None
            },
            ..ShapeOverrides::default()
        };
        let vis_a = crate::ios_widgets::edge_fade(draw_rect.center(), clip_limit, 20.0) * painter.opacity();
        painter.add(glass::make_shape_over_clipped(
            draw_rect,
            scene,
            id.with("gbtn_glass"),
            vis_a,
            over,
            None,
        ));
    } else {
        let bg = if danger {
            Color32::from_rgb(38, 30, 34)
        } else if accent_style {
            Color32::from_rgb(44, 41, 56)
        } else if hover_c > 0.4 {
            Color32::from_rgb(44, 46, 54)
        } else {
            Color32::from_rgb(34, 35, 41)
        };
        painter.rect_filled(draw_rect, rad, bg);
    }

    if accent_style || hover_c > 0.02 || press_c > 0.02 || danger || off.length() > 2.0 {
        let pull_t = (off.length() / 70.0).clamp(0.0, 1.0);
        let veil_a = if danger {
            0.06 + 0.06 * hover_c + 0.05 * pull_t
        } else {
            (if accent_style { 0.12 } else { 0.0 }) + 0.06 * hover_c + 0.05 * press_c + 0.10 * pull_t
        };
        if veil_a > 0.005 {
            let base = if danger { ALERT } else { accent() };
            let vr = draw_rect.shrink(1.5);
            if vr.width() > 2.0 && vr.height() > 2.0 {
                painter.rect_filled(vr, vr.height() * 0.5, base.gamma_multiply(veil_a));
            }
        }
    }

    let base_max_tw = (r.width() - 20.0).max(20.0);
    let tw = painter.layout_no_wrap(label.to_string(), FontId::proportional(12.0), INK).size().x;
    let fs = if tw > base_max_tw {
        (12.0 * base_max_tw / tw).max(8.5)
    } else {
        12.0
    };
    let txt_col = if danger {
        Color32::from_rgb(236, 138, 148)
    } else if accent_style || hover_c > 0.3 || off.length() > 6.0 {
        Color32::from_rgb(246, 245, 252)
    } else {
        INK
    };
    painter.text(
        draw_rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(fs),
        txt_col,
    );

    let busy = !perf
        && (st.t.abs() > 0.003
            || st.vel.abs() > 0.01
            || st.extra.abs() > 0.003
            || st.extra_vel.abs() > 0.01
            || st.off.length_sq() > 0.01
            || st.off_vel.length_sq() > 0.01
            || st.svec.length_sq() > 0.01
            || st.svel.length_sq() > 0.01
            || st.down);
    if busy {
        ui.ctx().request_repaint();
    }
    let tip_ok = enabled && !st.down;
    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    GlassBtnResponse {
        inner: resp,
        clicked_flag,
        pressed_flag,
        tip_ok,
    }
}

#[derive(Clone, Copy, Default)]
struct Seg2State {
    init: bool,
    t: f32,
    vel: f32,
    pop: f32,
    pop_vel: f32,
    down: bool,
    dragging: bool,
    press_x: f32,
    grab_dx: f32,
}

pub fn glass_seg_2_opts(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    id: egui::Id,
    labels: [&str; 2],
    selected: usize,
    _scene: Option<&glass::GlassScene>,
    clip_limit: Option<Rect>,
) -> Option<usize> {
    let r = center_alloc(ui, w, h);
    let track_rad = r.height() * 0.5;
    let sel = selected.min(1);

    let mut st = ui.ctx().data(|d| d.get_temp::<Seg2State>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.t = sel as f32;
    }

    let _resp = ui.interact(r, id, Sense::click_and_drag());
    let (btn_down, pointer_pos, press_origin) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
            i.pointer.press_origin(),
        )
    });

    let pad = 3.0f32;
    let seg_w = ((r.width() - pad * 2.0) * 0.5).max(10.0);
    let seg_cx0 = r.left() + pad + seg_w * 0.5;
    let seg_cx1 = r.left() + pad + seg_w * 1.5;
    let travel = (seg_cx1 - seg_cx0).max(1.0);

    let mut result: Option<usize> = None;

    if btn_down {
        if !st.down
            && press_origin.map(|po| r.expand(2.0).contains(po)).unwrap_or(false)
        {
            let po = press_origin.unwrap_or(pos2(r.center().x, r.center().y));
            st.down = true;
            st.dragging = false;
            st.press_x = po.x;
            let idx = if po.x < r.center().x { 0usize } else { 1usize };
            let seg_center = if idx == 0 { seg_cx0 } else { seg_cx1 };
            st.grab_dx = (po.x - seg_center).clamp(-seg_w * 0.45, seg_w * 0.45);
            if idx != sel {
                result = Some(idx);
            }
        }

        if st.down {
            let px = pointer_pos.map(|p| p.x).unwrap_or(st.press_x);
            if !st.dragging && (px - st.press_x).abs() > 7.0 {
                st.dragging = true;
                st.grab_dx = (st.press_x - (seg_cx0 + st.t * travel)).clamp(-seg_w * 0.45, seg_w * 0.45);
            }
        }
    } else if st.down {
        st.down = false;
        st.dragging = false;
    }

    let perf = glass::perf_mode();
    let gp = glass::params();
    let dt = ui.input(|i| i.stable_dt).min(0.05);

    if perf {
        let want_idx = result.unwrap_or(sel);
        st.t = want_idx as f32;
        st.vel = 0.0;
        st.pop = 0.0;
        st.pop_vel = 0.0;
    } else if st.down && st.dragging {
        let px = pointer_pos.map(|p| p.x).unwrap_or(st.press_x);
        let want_cx = px - st.grab_dx;
        let t_target = ((want_cx - seg_cx0) / travel).clamp(-0.14, 1.14);
        let k = gp.phys_follow_k.clamp(120.0, 1200.0);
        let c = 2.0 * k.sqrt() * 0.95;
        spring(&mut st.t, &mut st.vel, t_target, k, c, dt);

        let live_idx = if st.t < 0.5 { 0usize } else { 1usize };
        if live_idx != sel {
            result = Some(live_idx);
        }
    } else {
        let goal = result.unwrap_or(sel) as f32;
        spring(&mut st.t, &mut st.vel, goal, 430.0, 2.0 * 430.0f32.sqrt() * 1.05, dt);
    }

    if !perf {
        let pk = 420.0f32;
        let pc = if st.down {
            2.0 * pk.sqrt() * 1.0
        } else {
            2.0 * pk.sqrt() * 1.28
        };
        spring(&mut st.pop, &mut st.pop_vel, if st.down { 1.0 } else { 0.0 }, pk, pc, dt);
        if st.pop < 0.0 {
            st.pop = 0.0;
        }
    }

    let draw_t = st.t;
    let pop_c = st.pop.clamp(0.0, 1.15);
    let seg_pop = gp.seg_pop.clamp(1.0, 1.8);
    let base_pill_h = (r.height() - pad * 2.0).max(8.0);
    let base_pill_w = seg_w;

    let stretch_v = if st.down && st.dragging {
        (st.vel.abs() / 1400.0).clamp(0.0, 0.14)
    } else {
        0.0
    };
    let pill_h = base_pill_h * (1.0 + (seg_pop - 1.0) * pop_c);
    let pill_w = (base_pill_w * (1.0 + (seg_pop - 1.0) * 0.42 * pop_c) * (1.0 + stretch_v)).max(12.0);
    let center_x = lerp_num(seg_cx0, seg_cx1, draw_t.clamp(-0.14, 1.14));
    let cy = r.center().y;
    let pill_rect = Rect::from_center_size(pos2(center_x, cy), vec2(pill_w, pill_h));
    let pill_rad = pill_rect.height() * 0.5;

    let painter = ui.painter();
    let track_bg = Color32::from_rgba_unmultiplied(14, 15, 20, crate::settings::ui_bg_alpha(235));
    painter.rect_filled(r, track_rad, track_bg);
    painter.rect_stroke(
        r,
        track_rad,
        Stroke::new(1.0, Color32::from_white_alpha(18)),
        egui::StrokeKind::Inside,
    );

    let glass_on = glass::is_enabled();
    let ac = accent();
    let over_col = accent_ink_for(ac);

    let pill_fade = crate::ios_widgets::edge_fade(pill_rect.center(), clip_limit, 20.0);
    if glass_on {
        let pill_scene = glass::chip_scene(ac, [None, None]);
        let over = ShapeOverrides {
            radius: Some(pill_rad),
            tint: Some([ac.r(), ac.g(), ac.b()]),
            tint_alpha: Some(0.86),
            brightness: Some(1.0),
            rim_alpha: Some((gp.rim_alpha + 0.08).min(0.85)),
            adaptive: Some(false),
            ..ShapeOverrides::default()
        };
        painter.add(glass::make_shape_over_clipped(
            pill_rect,
            Some(&pill_scene),
            id.with("seg2_pill_glass"),
            pill_fade,
            over,
            None,
        ));
    } else {
        painter.rect_filled(
            pill_rect,
            pill_rad,
            Color32::from_rgba_unmultiplied(ac.r(), ac.g(), ac.b(), (255.0 * pill_fade) as u8),
        );
    }

    let font = FontId::proportional(11.5);
    let base_col = Color32::from_rgb(188, 192, 202);
    let outer_clip = clip_limit.map(|c| c.expand(30.0)).unwrap_or_else(|| r.expand(60.0));
    for i in 0..2 {
        let seg_cx = if i == 0 { seg_cx0 } else { seg_cx1 };
        let g0 = painter.layout_no_wrap(labels[i].to_string(), font.clone(), base_col);
        let max_seg_tw = (seg_w - 10.0).max(16.0);
        let fs = if g0.size().x > max_seg_tw {
            (11.5 * max_seg_tw / g0.size().x).max(7.5)
        } else {
            11.5
        };
        let f_use = FontId::proportional(fs);
        let p_pos = pos2(seg_cx, r.center().y);
        paint_pill_split_text(painter, p_pos, labels[i], f_use, base_col, over_col, pill_rect, r, outer_clip);
    }

    let t_goal = if st.dragging {
        st.t
    } else {
        result.unwrap_or(sel) as f32
    };
    if !perf
        && ((st.t - t_goal).abs() > 0.0008
            || st.vel.abs() > 0.6
            || st.pop.abs() > 0.002
            || st.pop_vel.abs() > 0.02
            || st.down)
    {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    result
}

fn lerp_num(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}


pub fn paint_pill_split_text(
    painter: &egui::Painter,
    center: Pos2,
    text: &str,
    font: FontId,
    base_col: Color32,
    over_col: Color32,
    pill_rect: Rect,
    track_rect: Rect,
    outer_clip: Rect,
) {
    let band = track_rect.intersect(outer_clip);
    if band.width() <= 1.0 || band.height() <= 1.0 {
        return;
    }
    let pl = pill_rect.left().max(band.left()).min(band.right());
    let pr = pill_rect.right().max(pl).min(band.right());

    let left_c = Rect::from_min_max(band.min, pos2(pl, band.bottom()));
    let mid_c = Rect::from_min_max(pos2(pl, band.top()), pos2(pr, band.bottom()));
    let right_c = Rect::from_min_max(pos2(pr, band.top()), band.max);

    if left_c.width() > 0.2 {
        painter.with_clip_rect(left_c).text(center, egui::Align2::CENTER_CENTER, text, font.clone(), base_col);
    }
    if mid_c.width() > 0.2 {
        painter.with_clip_rect(mid_c).text(center, egui::Align2::CENTER_CENTER, text, font.clone(), over_col);
    }
    if right_c.width() > 0.2 {
        painter.with_clip_rect(right_c).text(center, egui::Align2::CENTER_CENTER, text, font, base_col);
    }
}
