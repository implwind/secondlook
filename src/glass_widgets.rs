use crate::analysis::{ALERT, INK, accent, accent_ink_for};
use crate::glass::{self, ShapeOverrides};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};

#[derive(Clone, Copy, Default)]
struct Anim2 {
    init: bool,
    t: f32,
    vel: f32,
    extra: f32,
    extra_vel: f32,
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

pub fn glass_button(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    id: egui::Id,
    label: &str,
    scene: Option<&glass::GlassScene>,
    accent_style: bool,
    danger: bool,
) -> egui::Response {
    let r = center_alloc(ui, w, h);
    let resp = ui.interact(r, id, Sense::click());
    let hovered = resp.hovered();
    let pressed_on = resp.is_pointer_button_down_on() && hovered;

    let mut st = ui.ctx().data(|d| d.get_temp::<Anim2>(id)).unwrap_or_default();
    let dt = ui.input(|i| i.stable_dt).min(0.05);
    spring(
        &mut st.t,
        &mut st.vel,
        if pressed_on { 1.0 } else { 0.0 },
        480.0,
        30.0,
        dt,
    );
    spring(
        &mut st.extra,
        &mut st.extra_vel,
        if hovered { 1.0 } else { 0.0 },
        380.0,
        28.0,
        dt,
    );

    let press_c = st.t.clamp(0.0, 1.2);
    let hover_c = st.extra.clamp(0.0, 1.0);
    let scale = (1.0 - 0.045 * press_c + 0.012 * hover_c).max(0.88);
    let draw_rect = Rect::from_center_size(r.center(), r.size() * scale);
    let rad = draw_rect.height() * 0.5;
    let painter = ui.painter();

    if glass::is_enabled() {
        let over = ShapeOverrides {
            radius: Some(rad),
            brightness: Some(1.15),
            ..ShapeOverrides::default()
        };
        painter.add(glass::make_shape_over(
            draw_rect,
            scene,
            id.with("gbtn_glass"),
            1.0,
            over,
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

    if accent_style || hover_c > 0.02 || press_c > 0.02 || danger {
        let veil_a = if danger {
            0.05 + 0.05 * hover_c
        } else {
            (if accent_style { 0.10 } else { 0.0 }) + 0.06 * hover_c + 0.05 * press_c
        };
        if veil_a > 0.005 {
            let base = if danger { ALERT } else { accent() };
            let vr = draw_rect.shrink(1.0);
            if vr.width() > 2.0 && vr.height() > 2.0 {
                painter.rect_filled(vr, rad, base.gamma_multiply(veil_a));
            }
        }
    }

    let border_col = if danger {
        ALERT.gamma_multiply(0.40 + 0.30 * hover_c)
    } else if accent_style {
        accent().gamma_multiply(0.35 + 0.30 * hover_c)
    } else {
        Color32::from_white_alpha((14.0 + 22.0 * hover_c) as u8)
    };
    painter.rect_stroke(
        draw_rect,
        rad,
        Stroke::new(1.0, border_col),
        egui::StrokeKind::Inside,
    );

    let mut fs = 12.0f32;
    let font = FontId::proportional(fs);
    let galley = painter.layout_no_wrap(label.to_string(), font.clone(), INK);
    let max_tw = (draw_rect.width() - 22.0).max(20.0);
    if galley.size().x > max_tw {
        fs = (fs * max_tw / galley.size().x).max(10.0);
    }
    let txt_col = if danger {
        Color32::from_rgb(236, 138, 148)
    } else if accent_style || hover_c > 0.3 {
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

    let busy = st.t.abs() > 0.003
        || st.vel.abs() > 0.01
        || st.extra.abs() > 0.003
        || st.extra_vel.abs() > 0.01
        || pressed_on
        || hovered;
    if busy {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    resp
}

pub fn glass_seg_2(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    id: egui::Id,
    labels: [&str; 2],
    selected: usize,
    scene: Option<&glass::GlassScene>,
) -> Option<usize> {
    let r = center_alloc(ui, w, h);
    let rad = r.height() * 0.5;

    let mut st = ui.ctx().data(|d| d.get_temp::<Anim2>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.t = selected.min(1) as f32;
    }

    let resp = ui.interact(r, id, Sense::click());
    let mut result = None;
    if resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let idx = if p.x < r.center().x { 0 } else { 1 };
            if idx != selected {
                result = Some(idx);
            }
        }
    }

    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let goal = result.unwrap_or(selected).min(1) as f32;
    spring(&mut st.t, &mut st.vel, goal, 380.0, 26.0, dt);

    let painter = ui.painter();
    painter.rect_filled(
        r,
        rad,
        Color32::from_rgba_unmultiplied(12, 13, 18, 214),
    );
    painter.rect_stroke(
        r,
        rad,
        Stroke::new(1.0, Color32::from_white_alpha(16)),
        egui::StrokeKind::Inside,
    );

    let pad = 3.0;
    let seg_w = ((r.width() - pad * 2.0) * 0.5).max(10.0);
    let pill_w = seg_w;
    let px = r.left() + pad + st.t * (r.width() - pad * 2.0 - seg_w);
    let pill_rect = Rect::from_min_size(pos2(px, r.top() + pad), vec2(pill_w, (r.height() - pad * 2.0).max(8.0)));
    let pill_rad = pill_rect.height() * 0.5;
    let ac = accent();
    let glass_on = glass::is_enabled();

    if glass_on {
        let over = ShapeOverrides {
            radius: Some(pill_rad),
            brightness: Some(1.35),
            ..ShapeOverrides::default()
        };
        painter.add(glass::make_shape_over(
            pill_rect,
            scene,
            id.with("seg2_pill_glass"),
            1.0,
            over,
        ));
        painter.rect_stroke(
            pill_rect.shrink(0.5),
            pill_rad,
            Stroke::new(1.0, ac.gamma_multiply(0.50)),
            egui::StrokeKind::Inside,
        );
    } else {
        painter.rect_filled(pill_rect, pill_rad, ac);
    }

    let font = FontId::proportional(11.5);
    let base_col = Color32::from_rgb(178, 182, 192);
    let over_col = if glass_on { Color32::WHITE } else { accent_ink_for(ac) };

    let p_text = painter.with_clip_rect(r.shrink(2.0));
    let p_over = painter.with_clip_rect(pill_rect);

    for i in 0..2 {
        let seg_cx = if i == 0 {
            r.left() + pad + seg_w * 0.5
        } else {
            r.left() + pad + seg_w * 1.5
        };
        let g = p_text.layout_no_wrap(labels[i].to_string(), font.clone(), base_col);
        let mut fs = 11.5f32;
        let max_seg_tw = (seg_w - 14.0).max(20.0);
        let f_use = if g.size().x > max_seg_tw {
            fs = (fs * max_seg_tw / g.size().x).max(9.5);
            FontId::proportional(fs)
        } else {
            font.clone()
        };
        let g = p_text.layout_no_wrap(labels[i].to_string(), f_use, base_col);
        let pos = pos2(seg_cx - g.size().x * 0.5, r.center().y - g.size().y * 0.5);
        p_text.add(egui::Shape::galley(pos, g.clone(), base_col));
        p_over.add(egui::Shape::galley(pos, g, over_col));
    }

    if st.t.abs() > 0.0005
        || st.vel.abs() > 0.005
        || (st.t - goal).abs() > 0.0005
    {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    result
}
