use crate::analysis::{INK, accent};
use crate::glass::{self, GlassChip};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Copy, Default)]
struct SwitchState {
    init: bool,
    pos: f32,
    vel: f32,
    press: f32,
    press_vel: f32,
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

fn paint_solid_thumb(painter: &egui::Painter, rect: Rect, alpha: f32) {
    if rect.width() < 2.0 || rect.height() < 2.0 || alpha <= 0.01 {
        return;
    }
    let rad = rect.height() * 0.5;
    let sh_a = (58.0 * alpha).round().clamp(0.0, 255.0) as u8;
    painter.rect_filled(rect.translate(vec2(0.0, 1.3)), rad, Color32::from_rgba_unmultiplied(0, 0, 0, sh_a));
    let col = Color32::from_rgba_unmultiplied(250, 250, 253, (255.0 * alpha).round() as u8);
    painter.rect_filled(rect, rad, col);
    painter.rect_stroke(
        rect,
        rad,
        Stroke::new(0.8, Color32::from_rgba_unmultiplied(0, 0, 0, (22.0 * alpha) as u8)),
        egui::StrokeKind::Inside,
    );
}

fn paint_lens_thumb(ui: &egui::Ui, rect: Rect, scene: &glass::GlassScene, id: egui::Id, alpha: f32) {
    if rect.width() < 2.0 || rect.height() < 2.0 || alpha <= 0.01 || !glass::is_enabled() {
        return;
    }
    let rad = rect.height() * 0.5;
    let over = glass::ShapeOverrides {
        radius: Some(rad),
        tint: Some([248, 250, 255]),
        tint_alpha: Some(0.07),
        ..glass::ShapeOverrides::default()
    };
    ui.painter().add(glass::make_shape_over(
        rect,
        Some(scene),
        id.with("lens_glass"),
        alpha,
        over,
    ));
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        rad,
        Stroke::new(1.0, Color32::from_white_alpha((42.0 * alpha).round() as u8)),
        egui::StrokeKind::Inside,
    );
}

fn toggle_at(ui: &mut egui::Ui, track_rect: Rect, id: egui::Id, value: &mut bool, tip: &str) -> bool {
    let hit_rect = track_rect.expand2(Vec2::new(4.0, 2.0));
    let resp = ui.interact(hit_rect, id, Sense::click_and_drag());

    let mut st = ui.ctx().data(|d| d.get_temp::<SwitchState>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.pos = if *value { 1.0 } else { 0.0 };
    }

    let (btn_down, pointer_x, press_origin) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()).map(|p| p.x),
            i.pointer.press_origin(),
        )
    });
    let max_click_dist = 6.0f32;

    let pressed_here = btn_down
        && press_origin.map(|po| hit_rect.contains(po)).unwrap_or(false)
        && (resp.hovered() || st.dragging);

    let mut changed = false;

    if pressed_here {
        let px = pointer_x.unwrap_or(track_rect.center().x);
        if !st.dragging && st.press_x.abs() < 0.0001 {
            st.press_x = px;
        }
        if !st.dragging && (px - st.press_x).abs() > max_click_dist + 2.0 {
            st.dragging = true;
        }
    } else if !btn_down {
        if st.dragging {
            let want_on = st.pos >= 0.5;
            if want_on != *value {
                *value = want_on;
                changed = true;
            }
        }
        st.dragging = false;
        st.press_x = 0.0;
    }

    if resp.clicked() {
        *value = !*value;
        changed = true;
    }

    let dragging_now = st.dragging && btn_down;

    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let target_pos = if dragging_now {
        let px = pointer_x.unwrap_or(track_rect.center().x);
        let raw = (px - track_rect.left()) / track_rect.width().max(1.0);
        if raw < 0.0 {
            raw * 0.25
        } else if raw > 1.0 {
            1.0 + (raw - 1.0) * 0.25
        } else {
            raw
        }
        .clamp(-0.08, 1.08)
    } else if *value {
        1.0
    } else {
        0.0
    };

    if dragging_now {
        step_spring(&mut st.pos, &mut st.vel, target_pos, 850.0, 46.0, dt);
    } else {
        step_spring(&mut st.pos, &mut st.vel, target_pos, 500.0, 27.0, dt);
    }
    step_spring(
        &mut st.press,
        &mut st.press_vel,
        if pressed_here { 1.0 } else { 0.0 },
        440.0,
        28.0,
        dt,
    );

    let pos_anim = st.pos.clamp(-0.06, 1.06);
    let color_t = smooth01((st.pos.clamp(0.0, 1.0) - 0.1) / 0.8);
    let off_col = Color32::from_rgb(56, 58, 64);
    let track_col = lerp_color(off_col, accent(), color_t);
    let painter = ui.painter();
    let track_rad = track_rect.height() * 0.5;

    painter.rect_filled(track_rect, track_rad, track_col);
    painter.rect_stroke(
        track_rect,
        track_rad,
        Stroke::new(1.0, Color32::from_white_alpha(if *value { 22 } else { 14 })),
        egui::StrokeKind::Inside,
    );

    let press_c = st.press.clamp(0.0, 1.25);
    let base_d = (track_rect.height() - 3.0).max(8.0);
    let inset = base_d * 0.5 + 1.5;
    let min_cx = track_rect.left() + inset;
    let max_cx = track_rect.right() - inset;
    let cx = if max_cx > min_cx {
        lerp_f(min_cx, max_cx, pos_anim)
    } else {
        track_rect.center().x
    };
    let cy = track_rect.center().y;

    let lens_d = base_d * (1.0 + 0.30 * press_c);
    let lens_rect = Rect::from_center_size(pos2(cx, cy), Vec2::splat(lens_d));
    let solid_d = base_d * (1.0 + 0.30 * press_c * 0.92);
    let solid_rect = Rect::from_center_size(pos2(cx, cy), Vec2::splat(solid_d));

    let glass_on = glass::is_enabled();
    let solid_alpha = if glass_on { (1.0 - press_c * 1.25).clamp(0.0, 1.0) } else { 1.0 };
    paint_solid_thumb(painter, solid_rect, solid_alpha);

    if glass_on {
        let scene = glass::chip_scene(
            ui.visuals().panel_fill,
            [Some(GlassChip {
                rect: track_rect,
                radius: track_rad,
                color: track_col,
            }), None],
        );
        paint_lens_thumb(ui, lens_rect, &scene, id, (press_c * 1.2).clamp(0.0, 1.0));
    }

    let active_anim = pressed_here
        || dragging_now
        || (st.pos - if *value { 1.0 } else { 0.0 }).abs() > 0.001
        || st.vel.abs() > 0.01
        || st.press.abs() > 0.002
        || st.press_vel.abs() > 0.02;
    if active_anim {
        ui.ctx().request_repaint();
    }

    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    if !tip.is_empty() && resp.hovered() && !dragging_now {
        resp.on_hover_text(tip);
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
    let avail_w = ui.available_width();
    let row_h = 26.0;
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, row_h), Sense::hover());
    let tw = 44.0;
    let th = 20.0;
    let track_rect = Rect::from_center_size(
        pos2(row_rect.right() - tw * 0.5, row_rect.center().y),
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
    toggle_at(ui, track_rect, id, value, tip)
}

pub fn ios_toggle_centered(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    tip: &str,
    width: f32,
    value: &mut bool,
) -> bool {
    let avail = ui.available_rect_before_wrap();
    let row_rect = Rect::from_min_size(
        pos2(avail.center().x - width * 0.5, avail.top()),
        Vec2::new(width, 26.0),
    );
    ui.allocate_rect(row_rect, Sense::hover());

    let tw = 44.0;
    let th = 20.0;
    let font = FontId::proportional(12.0);
    let tw_text = ui.painter().layout_no_wrap(label.to_string(), font.clone(), INK).size().x;
    let gap = 12.0;
    let group_w = tw_text + gap + tw;
    let gx = row_rect.center().x - group_w * 0.5;

    let track_rect = Rect::from_min_size(
        pos2(gx + tw_text + gap, row_rect.center().y - th * 0.5),
        Vec2::new(tw, th),
    );
    ui.painter().text(
        pos2(gx, row_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        INK,
    );
    toggle_at(ui, track_rect, id, value, tip)
}

pub fn ios_slider_at(
    ui: &mut egui::Ui,
    area: Rect,
    id: egui::Id,
    val: &mut f32,
    min: f32,
    max: f32,
    decimals: usize,
) -> bool {
    if max <= min {
        return false;
    }
    let val_col_w = 50.0;
    let gap_val = 10.0;
    let track_left = area.left() + 9.0;
    let track_right = (area.right() - val_col_w - gap_val).max(track_left + 20.0);
    let track_w = (track_right - track_left).max(1.0);
    let track_h = 4.4f32;
    let track_rect = Rect::from_min_max(
        pos2(track_left, area.center().y - track_h * 0.5),
        pos2(track_right, area.center().y + track_h * 0.5),
    );
    let track_rad = track_h * 0.5;

    let hit_rect = Rect::from_min_max(
        pos2(area.left(), area.top()),
        pos2(track_right, area.bottom()),
    );
    let sresp = ui.interact(hit_rect, id.with("hit"), Sense::click_and_drag());

    let mut st = ui.ctx().data(|d| d.get_temp::<SliderState>(id)).unwrap_or_default();
    if !st.init {
        st.init = true;
        st.disp = *val;
    }

    let (btn_down, pointer_pos) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
        )
    });
    let pressed_on_slider_now = btn_down && sresp.hovered();
    let mut changed = false;

    let value_to_t = |v: f32| ((v - min) / (max - min)).clamp(0.0, 1.0);
    let x_to_value = |x: f32| {
        let t = ((x - track_left) / track_w).clamp(0.0, 1.0);
        min + t * (max - min)
    };

    if !btn_down {
        st.dragging = false;
    } else {
        if !st.dragging && pressed_on_slider_now {
            st.dragging = true;
        }
        if st.dragging {
            if let Some(pp) = pointer_pos {
                let mut nv = x_to_value(pp.x);
                let factor = 10f32.powi(decimals as i32);
                nv = (nv * factor).round() / factor;
                nv = nv.clamp(min, max);
                if (nv - *val).abs() > 1e-6 {
                    *val = nv;
                    changed = true;
                }
            }
        }
    }

    let dt = ui.input(|i| i.stable_dt).min(0.05).max(0.0005);
    if st.dragging {
        step_spring(&mut st.disp, &mut st.disp_vel, *val, 2400.0, 75.0, dt);
    } else {
        step_spring(&mut st.disp, &mut st.disp_vel, *val, 720.0, 36.0, dt);
        st.disp_vel = st.disp_vel.min(500.0).max(-500.0);
    }

    let active_press = st.dragging || pressed_on_slider_now;
    step_spring(
        &mut st.press,
        &mut st.press_vel,
        if active_press { 1.0 } else { 0.0 },
        460.0,
        28.0,
        dt,
    );

    let disp_t = value_to_t(st.disp);
    let draw_cx = lerp_f(track_left, track_right, disp_t);

    let painter = ui.painter();
    let rail_bg = Color32::from_rgb(58, 60, 68);
    painter.rect_filled(track_rect, track_rad, rail_bg);

    let fill_right = draw_cx.max(track_left);
    if fill_right > track_left + 0.4 {
        let fill_rect = Rect::from_min_max(
            track_rect.min,
            pos2(fill_right.min(track_right), track_rect.max.y),
        );
        painter.rect_filled(fill_rect, track_rad, accent());
    }

    let press_c = st.press.clamp(0.0, 1.25);
    let scale = 1.0 + 0.20 * press_c;
    let bw = 23.0 * scale;
    let bh = 13.0 * scale;

    let thumb_rect = Rect::from_center_size(pos2(draw_cx, track_rect.center().y), Vec2::new(bw, bh));

    let glass_on = glass::is_enabled();
    let solid_alpha = if glass_on { (1.0 - press_c * 1.25).clamp(0.0, 1.0) } else { 1.0 };
    paint_solid_thumb(painter, thumb_rect, solid_alpha);

    if glass_on {
        let fill_chip = if fill_right > track_left + 0.5 {
            let fr = Rect::from_min_max(
                track_rect.min,
                pos2(fill_right.min(track_right), track_rect.max.y),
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
            ui.visuals().panel_fill,
            [
                Some(GlassChip {
                    rect: track_rect,
                    radius: track_rad,
                    color: rail_bg,
                }),
                fill_chip,
            ],
        );
        paint_lens_thumb(ui, thumb_rect, &scene, id, (press_c * 1.2).clamp(0.0, 1.0));
    }

    let val_rect = Rect::from_min_max(
        pos2(track_right + gap_val, area.center().y - 10.0),
        pos2(track_right + gap_val + val_col_w, area.center().y + 10.0),
    );
    painter.rect_filled(val_rect, 7.0, Color32::from_rgb(35, 36, 42));
    painter.rect_stroke(
        val_rect,
        7.0,
        Stroke::new(1.0, Color32::from_white_alpha(10)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        val_rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{:.*}", decimals, *val),
        FontId::proportional(11.0),
        INK,
    );

    ui.ctx().data_mut(|d| d.insert_temp(id, st));

    if st.dragging
        || (st.disp - *val).abs() > (max - min) * 0.0002
        || st.disp_vel.abs() > (max - min) * 0.01
        || st.press.abs() > 0.003
        || st.press_vel.abs() > 0.02
    {
        ui.ctx().request_repaint();
    }

    changed
}
