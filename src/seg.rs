use crate::analysis::INK;
use crate::glass;
use crate::settings::GlassParams;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};

const RELEASE_THRESHOLD: f32 = 0.58;

#[derive(Default, Clone, Copy)]
pub struct SegMorph {
    initialized: bool,
    anchor: f32,
    anchor_vel: f32,
    trail: f32,
    trail_vel: f32,
    half_w: f32,
    half_w_vel: f32,
    press_pos: Option<Pos2>,
    press_cx: f32,
    drag_enabled: bool,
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
        let accel = -k * (*value - target) - c * *vel;
        *vel += accel * h;
        *value += *vel * h;
    }
}

fn x_to_t(x: f32, c: &[f32; 3]) -> f32 {
    if x <= c[0] {
        return 0.0;
    }
    if x >= c[2] {
        return 2.0;
    }
    if x <= c[1] {
        (x - c[0]) / (c[1] - c[0]).max(1.0)
    } else {
        1.0 + (x - c[1]) / (c[2] - c[1]).max(1.0)
    }
    .clamp(0.0, 2.0)
}

fn t_to_half_w(t: f32, h: &[f32; 3]) -> f32 {
    let t = t.clamp(0.0, 2.0);
    if t <= 1.0 {
        h[0] + (h[1] - h[0]) * t
    } else {
        h[1] + (h[2] - h[1]) * (t - 1.0)
    }
}

fn release_index(t_release: f32, selected: usize) -> usize {
    let sel = selected.min(2);
    let mut chosen = sel;
    if t_release > sel as f32 {
        for k in (sel + 1)..3 {
            let boundary = k as f32 - (1.0 - RELEASE_THRESHOLD);
            if t_release >= boundary {
                chosen = k;
            }
        }
    } else if t_release < sel as f32 {
        for k in (0..sel).rev() {
            let boundary = k as f32 + (1.0 - RELEASE_THRESHOLD);
            if t_release <= boundary {
                chosen = k;
            }
        }
    }
    chosen
}

pub fn show_seg_selector(
    ui: &mut egui::Ui,
    id: egui::Id,
    labels: [&str; 3],
    tips: [&str; 3],
    selected: usize,
    morph: &mut SegMorph,
    params: &GlassParams,
) -> Option<usize> {
    let font = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Button)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(13.0));

    let galleys: Vec<_> = labels
        .iter()
        .map(|s| ui.painter().layout_no_wrap((*s).to_string(), font.clone(), INK))
        .collect();

    let pad_x = 10.0;
    let gap = 2.0;
    let track_pad = 2.0;

    let btn_h = (galleys[0].size().y + ui.spacing().button_padding.y * 2.0)
        .max(ui.spacing().interact_size.y)
        .max(20.0);
    let seg_h = btn_h - track_pad * 2.0;
    let widths = [
        galleys[0].size().x + pad_x * 2.0,
        galleys[1].size().x + pad_x * 2.0,
        galleys[2].size().x + pad_x * 2.0,
    ];
    let track_w = track_pad * 2.0 + widths[0] + widths[1] + widths[2] + gap * 2.0;

    let (track_rect, track_resp) =
        ui.allocate_exact_size(vec2(track_w, btn_h), Sense::click_and_drag());

    let seg_top = track_rect.center().y - seg_h * 0.5;
    let x0 = track_rect.left() + track_pad;
    let rects = [
        Rect::from_min_size(pos2(x0, seg_top), vec2(widths[0], seg_h)),
        Rect::from_min_size(
            pos2(x0 + widths[0] + gap, seg_top),
            vec2(widths[1], seg_h),
        ),
        Rect::from_min_size(
            pos2(x0 + widths[0] + widths[1] + gap * 2.0, seg_top),
            vec2(widths[2], seg_h),
        ),
    ];
    let centers = [
        rects[0].center().x,
        rects[1].center().x,
        rects[2].center().x,
    ];
    let half_ws = [widths[0] * 0.5, widths[1] * 0.5, widths[2] * 0.5];

    let sel = selected.min(2);
    if !morph.initialized {
        morph.initialized = true;
        morph.anchor = centers[sel];
        morph.anchor_vel = 0.0;
        morph.trail = centers[sel];
        morph.trail_vel = 0.0;
        morph.half_w = half_ws[sel];
        morph.half_w_vel = 0.0;
    }

    let mut result: Option<usize> = None;

    let (btn_down, press_origin, pointer_pos) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Primary),
            i.pointer.press_origin(),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
        )
    });

    if !btn_down {
        if morph.dragging {
            let cur_mid = (morph.anchor + morph.trail) * 0.5;
            let t_release = x_to_t(cur_mid, &centers);
            let chosen = release_index(t_release, sel);
            result = Some(chosen);
        }
        morph.press_pos = None;
        morph.drag_enabled = false;
        morph.dragging = false;
    } else {
        if morph.press_pos.is_none() {
            if let Some(po) = press_origin {
                if track_rect.contains(po) {
                    morph.press_pos = Some(po);
                    morph.press_cx = morph.anchor;
                    morph.drag_enabled = false;
                    morph.dragging = false;

                    let pill_l = morph.anchor.min(morph.trail) - morph.half_w - 3.0;
                    let pill_r = morph.anchor.max(morph.trail) + morph.half_w + 3.0;
                    if po.x >= pill_l && po.x <= pill_r {
                        morph.drag_enabled = true;
                    } else {
                        let press_idx =
                            x_to_t(po.x, &centers).round().clamp(0.0, 2.0) as usize;
                        if press_idx != sel {
                            result = Some(press_idx);
                        }
                    }
                }
            }
        }

        if morph.drag_enabled {
            if let Some(po) = morph.press_pos {
                let cur = pointer_pos.unwrap_or(po);
                if !morph.dragging && cur.distance(po) > 5.0 {
                    morph.dragging = true;
                }
            }
        }
    }

    let min_center = centers[0];
    let max_center = centers[2];

    let (target_cx, target_half_w) = if morph.dragging {
        let po = morph.press_pos.unwrap();
        let cur_x = pointer_pos.map(|p| p.x).unwrap_or(po.x);
        let raw = morph.press_cx + (cur_x - po.x);
        let t_raw = x_to_t(raw, &centers);
        let base_target_cx = if raw < min_center {
            (min_center - (min_center - raw) * 0.25).max(min_center - 22.0)
        } else if raw > max_center {
            (max_center + (raw - max_center) * 0.25).min(max_center + 22.0)
        } else {
            raw
        };
        (base_target_cx, t_to_half_w(t_raw, &half_ws))
    } else {
        let goal = result.unwrap_or(sel).min(2);
        (centers[goal], half_ws[goal])
    };

    let dt = ui.input(|i| i.stable_dt).min(0.05);
    if morph.dragging {
        let ka = (params.seg_spring * 3.2).max(100.0);
        let ca = (params.seg_damping * 1.9).max(ka.sqrt() * 1.55);
        let kt = (params.seg_spring * 1.15).max(60.0);
        let ct = (params.seg_damping * 1.1).max(kt.sqrt() * 1.05);

        step_spring(&mut morph.anchor, &mut morph.anchor_vel, target_cx, ka, ca, dt);
        step_spring(&mut morph.trail, &mut morph.trail_vel, target_cx, kt, ct, dt);
    } else {
        let ka = params.seg_spring * 1.15;
        let ca = params.seg_damping;
        let kt = params.seg_spring * 0.62;
        let ct = params.seg_damping * 0.80;

        step_spring(&mut morph.anchor, &mut morph.anchor_vel, target_cx, ka, ca, dt);
        step_spring(&mut morph.trail, &mut morph.trail_vel, target_cx, kt, ct, dt);
    }

    let hw_target = target_half_w;
    let (hw_k, hw_c) = if morph.dragging {
        (params.seg_spring * 2.2, params.seg_damping * 1.5)
    } else {
        (params.seg_spring * 1.4, params.seg_damping * 1.1)
    };
    step_spring(
        &mut morph.half_w,
        &mut morph.half_w_vel,
        hw_target,
        hw_k,
        hw_c,
        dt,
    );

    let moving = morph.dragging
        || (morph.anchor - target_cx).abs() > 0.04
        || morph.anchor_vel.abs() > 0.6
        || (morph.trail - target_cx).abs() > 0.04
        || morph.trail_vel.abs() > 0.6
        || (morph.half_w - target_half_w).abs() > 0.04
        || morph.half_w_vel.abs() > 0.6;
    if moving {
        ui.ctx().request_repaint();
    }

    let stretch_k = params.seg_stretch;
    let offset = morph.anchor - morph.trail;
    let draw_center = morph.anchor - offset * 0.5 * stretch_k;
    let draw_hw = (morph.half_w + offset.abs() * 0.5 * stretch_k)
        .min(track_rect.width() * 0.5 - 3.0)
        .max(4.0);

    let min_l = track_rect.left() + 0.5;
    let max_r = track_rect.right() - 0.5;
    let mut l = (draw_center - draw_hw).max(min_l);
    let mut r = (draw_center + draw_hw).min(max_r);
    if r < l + 8.0 {
        if l <= min_l + 0.01 {
            r = (l + 8.0).min(max_r);
        } else {
            l = (r - 8.0).max(min_l);
        }
    }

    let base_w = (morph.half_w * 2.0).max(1.0);
    let ratio = (base_w / (r - l).max(4.0)).sqrt().clamp(0.82, 1.08);
    let max_draw_h = (track_rect.height() - 1.2).max(seg_h * 0.8);
    let draw_h = (seg_h * ratio).clamp(seg_h * 0.76, max_draw_h);

    let pill_rect = Rect::from_min_max(
        pos2(l, track_rect.center().y - draw_h * 0.5),
        pos2(r, track_rect.center().y + draw_h * 0.5),
    );
    let pill_radius = (pill_rect.height() * 0.5).max(2.0);

    let painter = ui.painter();
    let track_bg = Color32::from_rgb(13, 14, 18);
    painter.rect_filled(track_rect, track_rect.height() * 0.5, track_bg);
    painter.rect_stroke(
        track_rect,
        track_rect.height() * 0.5,
        Stroke::new(1.0, Color32::from_white_alpha(14)),
        egui::StrokeKind::Inside,
    );

    let glass_on = glass::is_enabled();
    if glass_on {
        let lift = |v: u8| (v as u16 + 42).min(255) as u8;
        let over = glass::ShapeOverrides {
            radius: Some(pill_radius),
            tint: Some([
                lift(params.tint[0]),
                lift(params.tint[1]),
                lift(params.tint[2]),
            ]),
            rim_alpha: Some((params.rim_alpha + 0.16).min(1.0)),
            highlight: Some((params.highlight + 0.10).min(1.5)),
            shadow: Some(params.shadow.max(0.20)),
        };
        painter.add(glass::make_shape_over(
            pill_rect,
            None,
            id.with("pill_glass"),
            1.0,
            over,
        ));
    } else {
        painter.rect_filled(
            pill_rect,
            pill_radius,
            Color32::from_rgb(0xcd, 0xbd, 0xf0),
        );
    }

    let text_clip = Rect::from_min_max(
        pos2(pill_rect.left() + draw_h * 0.22, track_rect.top()),
        pos2(pill_rect.right() - draw_h * 0.22, track_rect.bottom()),
    );

    let (base_col, over_col) = if glass_on {
        (
            Color32::from_rgb(188, 191, 201),
            Color32::from_rgb(255, 255, 255),
        )
    } else {
        (INK, Color32::from_rgb(0x23, 0x1c, 0x33))
    };

    for i in 0..3 {
        let g = &galleys[i];
        let pos = pos2(
            rects[i].center().x - g.size().x * 0.5,
            rects[i].center().y - g.size().y * 0.5,
        );
        painter.add(egui::Shape::galley(pos, g.clone(), base_col));
        if text_clip.width() > 1.0 {
            painter
                .with_clip_rect(text_clip)
                .add(egui::Shape::galley(pos, g.clone(), over_col));
        }
    }

    if !morph.dragging && track_resp.hovered() {
        if let Some(hp) = pointer_pos {
            let hi = x_to_t(hp.x, &centers).round().clamp(0.0, 2.0) as usize;
            if !tips[hi].is_empty() {
                track_resp.clone().on_hover_text(tips[hi]);
            }
        }
    }

    result
}
