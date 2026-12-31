use crate::analysis::{INK, MUTED, accent};
use crate::glass::{self, ShapeOverrides};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Debug)]
pub struct PickerState {
    pub open: bool,
    pub anim: f32,
    pub vel: f32,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub hex_buf: String,
    pub hex_backup: String,
    pub last_rgb: [u8; 3],
    drag_mode: u8,
}

impl Default for PickerState {
    fn default() -> Self {
        Self {
            open: false,
            anim: 0.0,
            vel: 0.0,
            h: 0.0,
            s: 0.0,
            v: 0.0,
            hex_buf: String::new(),
            hex_backup: String::new(),
            last_rgb: [255, 255, 255],
            drag_mode: 0,
        }
    }
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 1.0 {
        (c, x, 0.0)
    } else if h < 2.0 {
        (x, c, 0.0)
    } else if h < 3.0 {
        (0.0, c, x)
    } else if h < 4.0 {
        (0.0, x, c)
    } else if h < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn hsv_to_color32(h: f32, s: f32, v: f32) -> Color32 {
    let [r, g, b] = hsv_to_rgb(h, s, v);
    Color32::from_rgb(r, g, b)
}

fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let mut h = if d < 1e-5 {
        0.0
    } else if (mx - r).abs() < 1e-6 {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if (mx - g).abs() < 1e-6 {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if mx < 1e-6 { 0.0 } else { d / mx };
    (h, s, mx)
}

fn parse_hex6(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_start_matches('#');
    if t.len() != 6 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(t, 16).ok()?;
    Some([((n >> 16) & 0xFF) as u8, ((n >> 8) & 0xFF) as u8, (n & 0xFF) as u8])
}

fn hex_of(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn corner_r4(rad: f32, nw: bool, ne: bool, sw: bool, se: bool) -> egui::CornerRadius {
    let r = rad.round().clamp(0.0, 255.0) as u8;
    egui::CornerRadius {
        nw: if nw { r } else { 0 },
        ne: if ne { r } else { 0 },
        sw: if sw { r } else { 0 },
        se: if se { r } else { 0 },
    }
}

fn contour_points(rect: Rect, radius: f32, nc: usize, ns_x: usize, ns_y: usize) -> Vec<Pos2> {
    let r = radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let half_pi = std::f32::consts::FRAC_PI_2;
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -half_pi, ns_x),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, ns_y),
        (pos2(rect.left() + r, rect.bottom() - r), half_pi, ns_x),
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI, ns_y),
    ];
    let mut out: Vec<Pos2> = Vec::with_capacity(4 * (nc + ns_x + ns_y));
    for (ci, (ac, a0, side_n)) in corners.iter().enumerate() {
        let a0 = *a0;
        let step = half_pi / nc as f32;
        for k in 0..nc {
            let t = a0 + step * k as f32;
            out.push(pos2(ac.x + t.cos() * r, ac.y + t.sin() * r));
        }
        let a_end = a0 + half_pi;
        let end_pt = pos2(ac.x + a_end.cos() * r, ac.y + a_end.sin() * r);
        let (next_ac, next_a0, _) = corners[(ci + 1) % 4];
        let next_start = pos2(next_ac.x + next_a0.cos() * r, next_ac.y + next_a0.sin() * r);
        let sn = (*side_n).max(1);
        for s in 0..sn {
            let f = s as f32 / sn as f32;
            out.push(pos2(
                end_pt.x + (next_start.x - end_pt.x) * f,
                end_pt.y + (next_start.y - end_pt.y) * f,
            ));
        }
    }
    out
}

fn rounded_gradient_mesh(
    rect: Rect,
    radius: f32,
    nx: usize,
    ny: usize,
    col_fn: impl Fn(f32, f32) -> Color32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let aa = 1.2f32;
    if rect.width() <= 2.0 * aa + 2.0 || rect.height() <= 2.0 * aa + 2.0 {
        return mesh;
    }
    let w = rect.width();
    let h = rect.height();
    let r = if radius.is_finite() {
        radius.max(0.0).min(w * 0.5).min(h * 0.5)
    } else {
        0.0
    };
    let nc = 12usize;
    let ns_x = nx.clamp(4, 40);
    let ns_y = ny.clamp(4, 40);
    let inner_rect = Rect::from_min_max(rect.min + vec2(aa, aa), rect.max - vec2(aa, aa));
    let inner_pts = contour_points(inner_rect, (r - aa).max(0.0), nc, ns_x, ns_y);
    let outer_pts = contour_points(rect, r, nc, ns_x, ns_y);
    let m = inner_pts.len();
    if m < 3 || outer_pts.len() != m {
        return mesh;
    }
    let cx = inner_rect.center().x;
    let cy = inner_rect.center().y;
    let push_v = |mesh: &mut egui::Mesh, px: f32, py: f32, alpha: u8| {
        let u = ((px - rect.left()) / w).clamp(0.0, 1.0);
        let v = 1.0 - ((py - rect.top()) / h).clamp(0.0, 1.0);
        let c = col_fn(u, v);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pos2(px, py),
            uv: pos2(0.0, 0.0),
            color: Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha),
        });
    };
    push_v(&mut mesh, cx, cy, 255);
    let rings = 10usize;
    for ring in 1..=rings {
        let f = ring as f32 / rings as f32;
        for pt in &inner_pts {
            push_v(&mut mesh, cx + (pt.x - cx) * f, cy + (pt.y - cy) * f, 255);
        }
    }
    for pt in &outer_pts {
        push_v(&mut mesh, pt.x, pt.y, 0);
    }
    for j in 0..m {
        let a = (1 + j) as u32;
        let b = (1 + (j + 1) % m) as u32;
        mesh.indices.extend_from_slice(&[0, a, b]);
    }
    for ring in 1..=rings {
        let b0 = 1 + (ring - 1) * m;
        let b1 = 1 + ring * m;
        for j in 0..m {
            let jn = (j + 1) % m;
            let i00 = (b0 + j) as u32;
            let i01 = (b0 + jn) as u32;
            let i10 = (b1 + j) as u32;
            let i11 = (b1 + jn) as u32;
            mesh.indices.extend_from_slice(&[i00, i10, i01, i01, i10, i11]);
        }
    }
    mesh
}

fn paint_checker(painter: &egui::Painter, rect: Rect, radius: f32, cell: f32) {
    painter.rect_filled(rect, radius, Color32::from_rgb(72, 74, 82));
    let cols = (rect.width() / cell).ceil().max(1.0) as usize;
    let rows = (rect.height() / cell).ceil().max(1.0) as usize;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 0 {
                continue;
            }
            let cr = Rect::from_min_size(
                pos2(rect.left() + c as f32 * cell, rect.top() + r as f32 * cell),
                vec2(cell, cell),
            )
            .intersect(rect);
            if cr.width() > 0.2 && cr.height() > 0.2 {
                painter.rect_filled(
                    cr,
                    corner_r4(radius, c == 0 && r == 0, c + 1 == cols && r == 0, c == 0 && r + 1 == rows, c + 1 == cols && r + 1 == rows),
                    Color32::from_rgb(105, 108, 118),
                );
            }
        }
    }
}

fn paint_alpha_bar(painter: &egui::Painter, rect: Rect, radius: f32, rgb: [u8; 3]) {
    paint_checker(painter, rect, radius, 6.0);
    let n = 36usize;
    let sw = rect.width() / n as f32;
    for i in 0..n {
        let a = ((i as f32 + 0.5) / n as f32).clamp(0.0, 1.0);
        let x0 = rect.left() + i as f32 * sw - if i == 0 { 0.5 } else { 0.0 };
        let x1 = rect.left() + (i + 1) as f32 * sw + if i + 1 == n { 0.5 } else { 0.0 };
        let r = Rect::from_min_max(
            pos2(x0.max(rect.left()), rect.top()),
            pos2(x1.min(rect.right()), rect.bottom()),
        );
        if r.width() > 0.1 && r.height() > 0.1 {
            painter.rect_filled(
                r,
                corner_r4(radius, i == 0, i + 1 == n, i == 0, i + 1 == n),
                Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], (a * 255.0).round() as u8),
            );
        }
    }
    painter.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_white_alpha(26)), egui::StrokeKind::Inside);
}

fn paint_pip(painter: &egui::Painter, center: Pos2, r: f32) {
    painter.circle_filled(center, r + 1.8, Color32::from_rgba_unmultiplied(0, 0, 0, 170));
    painter.circle_filled(center, r + 0.6, Color32::from_rgb(250, 250, 255));
    painter.circle_stroke(center, (r - 0.8).max(1.0), Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 110)));
}

fn spring(val: &mut f32, vel: &mut f32, target: f32, k: f32, c: f32, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);
    let steps = ((dt * 240.0).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = -k * (*val - target) - c * *vel;
        *vel += a * h;
        *val += *vel * h;
    }
}

pub struct PickerOutcome {
    pub changed: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_color_picker(
    ui: &mut egui::Ui,
    st: &mut PickerState,
    id_salt: &str,
    label: &str,
    rgb: &mut [u8; 3],
    mut alpha: Option<&mut f32>,
    width: f32,
    _label_w: f32,
    scene: Option<&glass::GlassScene>,
    clip_limit: Option<Rect>,
) -> PickerOutcome {
    let id = egui::Id::unique("sl_color_picker").with(id_salt);
    let mut changed = false;

    if st.hex_buf.is_empty() {
        st.hex_buf = hex_of(*rgb);
        st.hex_backup = st.hex_buf.clone();
        let (h, s, v) = rgb_to_hsv(*rgb);
        st.h = h;
        st.s = s;
        st.v = v;
        st.last_rgb = *rgb;
    } else if *rgb != st.last_rgb {
        let (h, s, v) = rgb_to_hsv(*rgb);
        if s > 0.002 && v > 0.002 {
            st.h = h;
        }
        st.s = s;
        st.v = v;
        st.last_rgb = *rgb;
        let focused0 = ui.ctx().memory(|m| m.has_focus(id.with("hex_edit")));
        if !focused0 {
            st.hex_buf = hex_of(*rgb);
            st.hex_backup = st.hex_buf.clone();
        }
    }

    let row_w = width.min(ui.available_width());
    let avail = ui.available_rect_before_wrap();
    let row_rect = Rect::from_min_size(
        pos2(avail.center().x - row_w * 0.5, avail.top()),
        vec2(row_w, 26.0),
    );
    ui.allocate_rect(row_rect, Sense::hover());
    let row_resp = ui.interact(row_rect, id.with("row"), Sense::click());
    if row_resp.clicked() {
        st.open = !st.open;
    }

    let painter = ui.painter().clone();
    let a_val = alpha.as_deref().copied().unwrap_or(1.0);
    let sw_rect = Rect::from_min_size(pos2(row_rect.right() - 106.0, row_rect.center().y - 9.0), vec2(42.0, 18.0));
    let hex_str = hex_of(*rgb);
    let hex_font = FontId::monospace(10.5);
    let hex_w = painter.layout_no_wrap(hex_str.clone(), hex_font.clone(), MUTED).size().x;
    let hex_left = sw_rect.left() - 10.0 - hex_w;
    let avail_lw = (hex_left - 12.0 - row_rect.left()).max(28.0);
    let mut fs = 12.0f32;
    let g0 = painter.layout_no_wrap(label.to_string(), FontId::proportional(fs), INK);
    if g0.size().x > avail_lw {
        fs = (fs * avail_lw / g0.size().x.max(1.0)).max(9.0);
    }
    painter.text(
        pos2(row_rect.left(), row_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(fs),
        INK,
    );

    if alpha.is_some() {
        paint_checker(&painter, sw_rect, 5.0, 5.0);
        painter.rect_filled(
            sw_rect,
            5.0,
            Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], (a_val.clamp(0.0, 1.0) * 255.0).round() as u8),
        );
    } else {
        painter.rect_filled(sw_rect, 5.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    painter.rect_stroke(sw_rect, 5.0, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);

    painter.text(
        pos2(sw_rect.left() - 10.0, row_rect.center().y),
        egui::Align2::RIGHT_CENTER,
        &hex_str,
        hex_font,
        MUTED,
    );
    let arrow_c = pos2(row_rect.right() - 9.0, row_rect.center().y);
    let col_arr = if st.open { accent() } else { MUTED };
    let tri = if st.open {
        vec![pos2(arrow_c.x, arrow_c.y - 3.0), pos2(arrow_c.x - 4.0, arrow_c.y + 2.5), pos2(arrow_c.x + 4.0, arrow_c.y + 2.5)]
    } else {
        vec![pos2(arrow_c.x, arrow_c.y + 3.0), pos2(arrow_c.x - 4.0, arrow_c.y - 2.5), pos2(arrow_c.x + 4.0, arrow_c.y - 2.5)]
    };
    painter.add(egui::Shape::convex_polygon(tri, col_arr, Stroke::NONE));

    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let target_anim = if st.open { 1.0 } else { 0.0 };
    if glass::perf_mode() {
        st.anim = target_anim;
        st.vel = 0.0;
    } else {
        spring(&mut st.anim, &mut st.vel, target_anim, 340.0, 30.0, dt);
        if (st.anim - target_anim).abs() > 0.002 || st.vel.abs() > 0.02 {
            ui.ctx().request_repaint();
        }
    }

    let t_cl = st.anim.clamp(0.0, 1.0);
    if t_cl > 0.01 {
        let gp = glass::params();
        let body_w = (row_w - 12.0).max(80.0);
        let pad = 10.0f32;
        let sv_w = body_w - pad * 2.0;
        let sv_h = 112.0f32;
        let hue_h = 13.0f32;
        let has_alpha = alpha.is_some();
        if has_alpha {
            if let Some(av) = alpha.as_deref_mut() {
                *av = av.clamp(0.0, 1.0);
            }
        }
        let full_h = body_full_height(has_alpha);

        let cur_h = full_h * t_cl;
        let bx_avail = ui.available_rect_before_wrap();
        let box_x = (bx_avail.center().x - body_w * 0.5).max(row_rect.left());
        let outer_box = Rect::from_min_size(pos2(box_x, bx_avail.top()), vec2(body_w, cur_h));
        ui.allocate_rect(outer_box, Sense::hover());

        let base_clip = ui.clip_rect();
        let mut vis_clip = outer_box.intersect(base_clip);
        if let Some(cl) = clip_limit {
            vis_clip = vis_clip.intersect(cl);
        }

        if vis_clip.width() > 1.0 && vis_clip.height() > 1.0 {
            let p_rad = gp.radius.min(12.0);
            if glass::is_enabled() && gp.picker_glass {
                let over = ShapeOverrides {
                    radius: Some(p_rad),
                    brightness: Some(gp.picker_alpha.clamp(0.2, 1.4)),
                    tint_alpha: Some(gp.tint_alpha * 0.75 + (1.0 - gp.picker_alpha.clamp(0.2, 1.4)) * 0.18),
                    ..ShapeOverrides::default()
                };
                painter.add(glass::make_shape_over_clipped(
                    outer_box,
                    scene,
                    id.with("picker_glass_box"),
                    t_cl,
                    over,
                    clip_limit.or(Some(vis_clip)),
                ));
            } else {
                painter.rect_filled(
                    outer_box,
                    p_rad,
                    Color32::from_rgba_unmultiplied(22, 23, 30, crate::settings::ui_bg_alpha((236.0 * t_cl).round() as u8)),
                );
                painter.rect_stroke(
                    outer_box,
                    p_rad,
                    Stroke::new(1.0, Color32::from_white_alpha(20)),
                    egui::StrokeKind::Inside,
                );
            }

            let p_clip = painter.with_clip_rect(vis_clip);
            let sv_rect = Rect::from_min_max(
                pos2(box_x + pad, outer_box.top() + 8.0),
                pos2(box_x + pad + sv_w, outer_box.top() + 8.0 + sv_h),
            );
            let hue_rect = Rect::from_min_max(
                pos2(sv_rect.left(), sv_rect.bottom() + 10.0),
                pos2(sv_rect.right(), sv_rect.bottom() + 10.0 + hue_h),
            );
            let alpha_rect = hue_rect.translate(vec2(0.0, hue_h + 8.0));
            let hex_y = if has_alpha {
                alpha_rect.bottom() + 10.0
            } else {
                hue_rect.bottom() + 10.0
            };
            let hex_rect = Rect::from_min_max(
                pos2(sv_rect.left(), hex_y),
                pos2(sv_rect.right(), hex_y + 26.0),
            );

            let hue_col = hsv_to_color32(st.h, 1.0, 1.0);
            let mesh = rounded_gradient_mesh(sv_rect, 6.0, 18, 12, |u, v| {
                let r = (255.0f32 * (1.0 - u) + hue_col.r() as f32 * u) * v;
                let g = (255.0f32 * (1.0 - u) + hue_col.g() as f32 * u) * v;
                let b = (255.0f32 * (1.0 - u) + hue_col.b() as f32 * u) * v;
                Color32::from_rgb(r.round() as u8, g.round() as u8, b.round() as u8)
            });
            if mesh.vertices.len() >= 4 {
                p_clip.add(egui::Shape::mesh(mesh));
            }
            p_clip.rect_stroke(sv_rect, 6.0, Stroke::new(1.0, Color32::from_white_alpha(30)), egui::StrokeKind::Inside);

            let hmesh = rounded_gradient_mesh(hue_rect, hue_h * 0.5, 64, 2, |u, _| {
                hsv_to_color32(u * 360.0, 1.0, 1.0)
            });
            if hmesh.vertices.len() >= 4 {
                p_clip.add(egui::Shape::mesh(hmesh));
            }
            p_clip.rect_stroke(hue_rect, hue_h * 0.5, Stroke::new(1.0, Color32::from_white_alpha(28)), egui::StrokeKind::Inside);

            if has_alpha {
                paint_alpha_bar(&p_clip, alpha_rect, hue_h * 0.5, *rgb);
            }

            let btn_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
            let po = ui.input(|i| i.pointer.press_origin());
            let ptr = ui.input(|i| i.pointer.hover_pos());

            if !btn_down {
                st.drag_mode = 0;
            } else {
                if st.drag_mode == 0 {
                    if let Some(p) = po {
                        let sv_hit = sv_rect.intersect(vis_clip);
                        let h_hit = hue_rect.intersect(vis_clip);
                        let a_hit = if has_alpha { Some(alpha_rect.intersect(vis_clip)) } else { None };
                        if sv_hit.width() > 2.0 && sv_hit.height() > 2.0 && sv_hit.contains(p) {
                            st.drag_mode = 1;
                        } else if h_hit.width() > 2.0 && h_hit.height() > 1.0 && h_hit.contains(p) {
                            st.drag_mode = 2;
                        } else if let Some(ar) = a_hit {
                            if ar.width() > 2.0 && ar.height() > 1.0 && ar.contains(p) {
                                st.drag_mode = 3;
                            }
                        }
                    }
                }

                if let Some(p) = ptr {
                    match st.drag_mode {
                        1 => {
                            st.s = ((p.x - sv_rect.left()) / sv_rect.width().max(1.0)).clamp(0.0, 1.0);
                            st.v = (1.0 - (p.y - sv_rect.top()) / sv_rect.height().max(1.0)).clamp(0.0, 1.0);
                            *rgb = hsv_to_rgb(st.h, st.s, st.v);
                            changed = true;
                        }
                        2 => {
                            st.h = ((p.x - hue_rect.left()) / hue_rect.width().max(1.0)).clamp(0.0, 1.0) * 360.0;
                            *rgb = hsv_to_rgb(st.h, st.s, st.v);
                            changed = true;
                        }
                        3 => {
                            if let Some(av) = alpha.as_deref_mut() {
                                *av = ((p.x - alpha_rect.left()) / alpha_rect.width().max(1.0)).clamp(0.0, 1.0);
                                changed = true;
                            }
                        }
                        _ => {}
                    }
                }
            }

            if st.drag_mode != 0 {
                ui.ctx().request_repaint();
            }

            let pip_r = (5.6 * gp.picker_lens.clamp(0.6, 1.8)).clamp(3.0, 14.0);
            let sv_p = pos2(
                sv_rect.left() + st.s * sv_rect.width(),
                sv_rect.top() + (1.0 - st.v) * sv_rect.height(),
            );
            paint_pip(&p_clip, sv_p, pip_r);

            let hue_p = pos2(hue_rect.left() + (st.h / 360.0).clamp(0.0, 1.0) * hue_rect.width(), hue_rect.center().y);
            let hpr = hue_p_circle(hue_p, hue_rect);
            p_clip.rect_filled(hpr, hpr.height() * 0.5, Color32::WHITE);
            p_clip.rect_stroke(hpr, hpr.height() * 0.5, Stroke::new(1.5, Color32::from_rgb(30, 30, 36)), egui::StrokeKind::Inside);

            if has_alpha {
                let a_v = alpha.as_deref().copied().unwrap_or(1.0).clamp(0.0, 1.0);
                let a_p = pos2(alpha_rect.left() + a_v * alpha_rect.width(), alpha_rect.center().y);
                let apr = hue_p_circle(a_p, alpha_rect);
                p_clip.rect_filled(apr, apr.height() * 0.5, Color32::WHITE);
                p_clip.rect_stroke(apr, apr.height() * 0.5, Stroke::new(1.5, Color32::from_rgb(30, 30, 36)), egui::StrokeKind::Inside);
            }

            let mut cui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(pos2(box_x + pad, outer_box.top() + 8.0), vec2(sv_w, full_h)))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            cui.set_clip_rect(vis_clip);
            cui.spacing_mut().item_spacing = Vec2::ZERO;

            let hex_id = id.with("hex_edit");
            let focused = ui.ctx().memory(|m| m.has_focus(hex_id));
            if !focused {
                st.hex_buf = hex_of(*rgb);
                st.hex_backup = st.hex_buf.clone();
            }
            let edit_rect = Rect::from_min_max(hex_rect.min, pos2(hex_rect.right() - 54.0, hex_rect.bottom()));
            let btn_rect = Rect::from_min_max(pos2(hex_rect.right() - 48.0, hex_rect.min.y + 1.0), hex_rect.max);

            if edit_rect.height() > 2.0 && edit_rect.width() > 20.0 {
                cui.painter().rect_filled(edit_rect, 5.0, Color32::from_rgba_unmultiplied(15, 16, 22, crate::settings::ui_bg_alpha(200)));
                let r = cui.put(
                    Rect::from_min_size(pos2(edit_rect.left() + 8.0, edit_rect.top() + 3.0), vec2((edit_rect.width() - 12.0).max(20.0), 20.0)),
                    egui::TextEdit::singleline(&mut st.hex_buf)
                        .id(hex_id)
                        .font(egui::FontId::monospace(11.0))
                        .text_color(INK)
                        .frame(egui::Frame::NONE)
                        .desired_width((edit_rect.width() - 14.0).max(20.0)),
                );
                if r.changed() {
                    if let Some(parsed) = parse_hex6(&st.hex_buf) {
                        *rgb = parsed;
                        let (h, s, v) = rgb_to_hsv(parsed);
                        st.h = h;
                        st.s = s;
                        st.v = v;
                        st.hex_backup = st.hex_buf.clone();
                        changed = true;
                    }
                }
                if r.lost_focus() && parse_hex6(&st.hex_buf).is_none() {
                    st.hex_buf = st.hex_backup.clone();
                }

                let b = egui::Button::new(egui::RichText::new("Copy").size(10.5).color(INK))
                    .fill(Color32::from_rgba_unmultiplied(34, 36, 44, 220))
                    .corner_radius(5.0)
                    .min_size(vec2(btn_rect.width(), btn_rect.height() - 2.0));
                let br = cui.push_id("copy_hex_btn", |ui| ui.put(btn_rect, b)).inner;
                if br.clicked() {
                    ui.ctx().copy_text(hex_of(*rgb));
                }
            }
        }

        if !st.open && st.anim < 0.02 {
            st.anim = 0.0;
            st.vel = 0.0;
        }
    } else if !st.open {
        st.drag_mode = 0;
    }

    st.last_rgb = *rgb;
    PickerOutcome { changed }
}

fn hue_p_circle(p: Pos2, rect: Rect) -> Rect {
    Rect::from_center_size(pos2(p.x.clamp(rect.left() + 7.0, rect.right() - 7.0), rect.center().y), vec2(12.0, (rect.height() + 4.0).min(17.0)))
}

pub fn body_full_height(has_alpha: bool) -> f32 {
    let mut h = 8.0 + 112.0 + 10.0 + 13.0 + 10.0 + 26.0 + 8.0;
    if has_alpha {
        h += 22.0;
    }
    h
}
