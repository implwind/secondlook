use crate::analysis::Feedback;
use crate::settings::Language;

pub fn target_vals(fb: &Feedback, cur: [f32; 5], ranges: [(f32, f32); 5]) -> [f32; 5] {
    let mut out = cur;
    let ev = fb.ev_offset();
    if ev.abs() > 0.6 {
        let v = (-ev * 0.75).clamp(ranges[0].0, ranges[0].1);
        out[0] = (v * 100.0).round() / 100.0;
    }
    if fb.wb_sample_share >= 0.03 && (fb.warmth > 1.25 || fb.warmth < 0.80) {
        let k = (-fb.warmth.ln() * 3500.0).clamp(ranges[1].0, ranges[1].1);
        out[1] = (k / 25.0).round() * 25.0;
    }
    if fb.contrast_std < 0.12 {
        let c = (100.0 + (0.12 - fb.contrast_std) * 500.0).min(155.0).min(ranges[4].1);
        out[4] = c.round();
    } else if fb.contrast_std > 0.24 {
        let c = (100.0 - (fb.contrast_std - 0.24) * 180.0).max(80.0).max(ranges[4].0);
        out[4] = c.round();
    }
    out
}

pub fn meaningful(target: &[f32; 5], cur: &[f32; 5]) -> bool {
    let eps = [0.05f32, 10.0, 0.5, 0.5, 1.0];
    for i in 0..5 {
        if (target[i] - cur[i]).abs() > eps[i] {
            return true;
        }
    }
    false
}

pub fn summary(lang: Language, t: &[f32; 5], cur: &[f32; 5]) -> String {
    let mut parts: Vec<String> = Vec::new();
    if (t[0] - cur[0]).abs() > 0.05 {
        parts.push(format!("EV {:+.2}", t[0]));
    }
    if (t[1] - cur[1]).abs() > 10.0 {
        parts.push(format!("{} {:+.0}K", crate::i18n::tr(lang, "dock_wb"), t[1]));
    }
    if (t[4] - cur[4]).abs() > 1.0 {
        let label = if matches!(lang, Language::Ru) { "контраст" } else { "contrast" };
        parts.push(format!("{} {:.0}%", label, t[4]));
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    #[test]
    fn suggests_brightening_for_dark_frame() {
        let dark = RgbaImage::from_pixel(64, 64, image::Rgba([50, 50, 50, 255]));
        let fb = Feedback::from_rgba(&dark);
        let ranges = [(-3.0, 3.0), (-2500.0, 2500.0), (0.0, 200.0), (0.0, 200.0), (50.0, 200.0)];
        let cur = [0.0, 0.0, 100.0, 100.0, 100.0];
        let t = target_vals(&fb, cur, ranges);
        assert!(t[0] > 0.5, "dark frame should get positive EV, got {}", t[0]);
        assert!(meaningful(&t, &cur));
    }
}
