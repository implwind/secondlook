#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod branding;
mod loading;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use image::RgbaImage;

const MAX_PREVIEW_SIDE: u32 = 2048;

struct Shot {
    name: String,
    texture: TextureHandle,
    gray: TextureHandle,
    blurs: Vec<TextureHandle>,
    original_size: (u32, u32),
    feedback: Feedback,
}

struct Feedback {
    luma_mean: f32,
    contrast_std: f32,
    warmth: f32,
}

fn fit_within(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1, 1);
    }
    let scale = (max_w as f64 / width as f64)
        .min(max_h as f64 / height as f64)
        .min(1.0);
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

impl Feedback {
    fn from_rgba(rgba: &RgbaImage) -> Self {
        let (tw, th) = fit_within(rgba.width(), rgba.height(), 256, 256);
        let small = image::imageops::thumbnail(rgba, tw, th);
        let mut sum_luma = 0.0f32;
        let mut sum_r = 0.0f32;
        let mut sum_b = 0.0f32;
        let count = (small.width() * small.height()).max(1) as f32;
        let mut values = Vec::with_capacity((small.width() * small.height()) as usize);

        for px in small.pixels() {
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            sum_luma += luma;
            sum_r += r;
            sum_b += b;
            values.push(luma);
        }

        let mean = sum_luma / count;
        let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / count;
        let warmth = (sum_r / count) / (sum_b / count).max(0.01);

        Self {
            luma_mean: mean,
            contrast_std: variance.sqrt(),
            warmth,
        }
    }

    fn exposure_advice(&self) -> String {
        let mid_gray = 0.18;
        let ev = ((self.luma_mean / mid_gray).max(0.01)).log2();
        if ev < -0.6 {
            format!(
                "Кадр тёмный (средняя яркость {:.2}). Попробуй +{:.1} EV.",
                self.luma_mean,
                -ev * 0.5
            )
        } else if ev > 0.6 {
            format!(
                "Кадр светлый (средняя яркость {:.2}). Попробуй {:.1} EV и проверь пересветы.",
                self.luma_mean,
                -ev * 0.4
            )
        } else {
            format!(
                "Экспозиция близка к норме (средняя яркость {:.2}).",
                self.luma_mean
            )
        }
    }

    fn warmth_advice(&self) -> String {
        if self.warmth > 1.2 {
            format!(
                "Баланс тёплый (R/B = {:.2}). Если лишняя желтизна — сдвинь температуру чуть холоднее.",
                self.warmth
            )
        } else if self.warmth < 0.9 {
            format!(
                "Баланс холодный (R/B = {:.2}). Для уюта можно добавить тепла.",
                self.warmth
            )
        } else {
            format!("Баланс белого нейтральный (R/B = {:.2}).", self.warmth)
        }
    }

    fn contrast_advice(&self) -> String {
        if self.contrast_std < 0.12 {
            "Контраст слабый: тени и света слишком близко друг к другу. Подними контраст или тон-кривую.".to_string()
        } else if self.contrast_std > 0.26 {
            "Контраст высокий: следи, чтобы тени не проваливались, а света не выгорали.".to_string()
        } else {
            "Контраст в умеренном диапазоне.".to_string()
        }
    }
}

struct DecodedShot {
    is_second: bool,
    name: String,
    original_size: (u32, u32),
    preview: RgbaImage,
    gray: RgbaImage,
    blurs: Vec<RgbaImage>,
    feedback: Feedback,
}

fn luma_to_rgba(luma: &image::GrayImage) -> RgbaImage {
    image::DynamicImage::ImageLuma8(luma.clone()).into_rgba8()
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smootherstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

enum WorkerMsg {
    Picked {
        paths: Vec<PathBuf>,
        prefer_second: bool,
    },
    Loaded {
        decoded: Box<DecodedShot>,
        slot_second: bool,
    },
    Failed(String),
}

fn decode_shot(path: &Path) -> Result<DecodedShot, String> {
    let rgba = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let original_size = rgba.dimensions();
    let feedback = Feedback::from_rgba(&rgba);
    let preview = if original_size.0 > MAX_PREVIEW_SIDE || original_size.1 > MAX_PREVIEW_SIDE {
        let (pw, ph) = fit_within(
            original_size.0,
            original_size.1,
            MAX_PREVIEW_SIDE,
            MAX_PREVIEW_SIDE,
        );
        image::imageops::thumbnail(&rgba, pw, ph)
    } else {
        rgba
    };
    let luma_full = image::imageops::grayscale(&preview);
    let gray = luma_to_rgba(&luma_full);
    let (bw, bh) = fit_within(preview.width(), preview.height(), 1280, 1280);
    let luma_base = image::imageops::resize(&luma_full, bw, bh, image::imageops::FilterType::Triangle);
    let blurs = [4.0, 9.0, 18.0]
        .iter()
        .map(|sigma| luma_to_rgba(&image::imageops::blur(&luma_base, *sigma)))
        .collect();
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "кадр".to_string());
    Ok(DecodedShot {
        is_second: false,
        name,
        original_size,
        preview,
        gray,
        blurs,
        feedback,
    })
}

struct SecondLookApp {
    shot_a: Option<Shot>,
    shot_b: Option<Shot>,
    compare_mode: bool,
    splash_started: Instant,
    splash_done: bool,
    loading_fx: loading::LoadingAnimation,
    status: String,
    picking: bool,
    loading: usize,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
}

impl SecondLookApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.all_styles_mut(|style| {
            style.interaction.selectable_labels = false;
            style.interaction.multi_widget_text_select = false;
        });
        let (tx, rx) = mpsc::channel();
        Self {
            shot_a: None,
            shot_b: None,
            compare_mode: false,
            splash_started: Instant::now(),
            splash_done: false,
            loading_fx: loading::LoadingAnimation::new(),
            status: "Открой кадр, чтобы получить первый разбор".to_string(),
            picking: false,
            loading: 0,
            tx,
            rx,
        }
    }

    fn start_open(&mut self, prefer_second: bool) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let paths = rfd::FileDialog::new()
                .add_filter(
                    "Изображения",
                    &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"],
                )
                .pick_files()
                .unwrap_or_default();
            let _ = tx.send(WorkerMsg::Picked {
                paths,
                prefer_second,
            });
        });
    }

    fn spawn_decode(&mut self, path: PathBuf, slot_second: bool) {
        self.loading += 1;
        let tx = self.tx.clone();
        thread::spawn(move || match decode_shot(&path) {
            Ok(mut decoded) => {
                decoded.is_second = slot_second;
                let _ = tx.send(WorkerMsg::Loaded {
                    decoded: Box::new(decoded),
                    slot_second,
                });
            }
            Err(err) => {
                let _ = tx.send(WorkerMsg::Failed(format!(
                    "Не удалось открыть {}: {err}",
                    path.display()
                )));
            }
        });
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Picked {
                    paths,
                    prefer_second,
                } => {
                    self.picking = false;
                    if paths.is_empty() {
                        if self.loading == 0 {
                            self.status = "Выбор файла отменён".to_string();
                        }
                        continue;
                    }
                    let count = paths.len();
                    for (idx, path) in paths.into_iter().enumerate() {
                        let slot_second = if count >= 2 { idx == 1 } else { prefer_second };
                        self.spawn_decode(path, slot_second);
                    }
                    self.status = format!("Загружаю в фоне файлов: {count}");
                }
                WorkerMsg::Loaded {
                    decoded,
                    slot_second,
                } => {
                    self.loading = self.loading.saturating_sub(1);
                    let w = decoded.preview.width() as usize;
                    let h = decoded.preview.height() as usize;
                    let color_image =
                        ColorImage::from_rgba_unmultiplied([w, h], decoded.preview.as_raw());
                    let texture =
                        ctx.load_texture(decoded.name.clone(), color_image, TextureOptions::LINEAR);
                    let gw = decoded.gray.width() as usize;
                    let gh = decoded.gray.height() as usize;
                    let gray = ctx.load_texture(
                        format!("{} / gray", decoded.name),
                        ColorImage::from_rgba_unmultiplied([gw, gh], decoded.gray.as_raw()),
                        TextureOptions::LINEAR,
                    );
                    let blurs = decoded
                        .blurs
                        .iter()
                        .enumerate()
                        .map(|(level, img)| {
                            ctx.load_texture(
                                format!("{} / blur {level}", decoded.name),
                                ColorImage::from_rgba_unmultiplied(
                                    [img.width() as usize, img.height() as usize],
                                    img.as_raw(),
                                ),
                                TextureOptions::LINEAR,
                            )
                        })
                        .collect();
                    let shot = Shot {
                        name: decoded.name,
                        texture,
                        gray,
                        blurs,
                        original_size: decoded.original_size,
                        feedback: decoded.feedback,
                    };
                    self.status = format!(
                        "Загружен {} ({}×{})",
                        shot.name, shot.original_size.0, shot.original_size.1
                    );
                    if slot_second {
                        self.shot_b = Some(shot);
                        self.compare_mode = true;
                    } else {
                        self.shot_a = Some(shot);
                    }
                }
                WorkerMsg::Failed(text) => {
                    self.loading = self.loading.saturating_sub(1);
                    self.status = text;
                }
            }
        }
        if self.loading > 0 || self.picking {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

fn draw_image_fit(ui: &mut egui::Ui, shot: &Shot, loading_amount: f32) {
    let available = ui.available_size() - Vec2::new(0.0, 24.0);
    let tex_size = Vec2::new(
        shot.texture.resolution()[0] as f32,
        shot.texture.resolution()[1] as f32,
    );
    let scale = (available.x / tex_size.x)
        .min(available.y / tex_size.y)
        .min(1.0);
    let draw_size = tex_size * scale.max(0.05);
    ui.vertical_centered(|ui| {
        ui.label(format!(
            "{} ({}×{})",
            shot.name, shot.original_size.0, shot.original_size.1
        ));
        let (rect, _) = ui.allocate_exact_size(draw_size, egui::Sense::hover());
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let painter = ui.painter();
        painter.image(shot.texture.id(), rect, uv, egui::Color32::WHITE);
        if loading_amount <= 0.001 {
            return;
        }

        let sat_t = smoothstep(loading_amount / 0.78);
        let blur_t = 0.5 - 0.5 * (std::f32::consts::PI * loading_amount.clamp(0.0, 1.0)).cos();

        let mut gray_w = 0.0f32;
        let mut blur_weights = vec![0.0f32; shot.blurs.len()];
        if blur_t <= 0.0 || shot.blurs.is_empty() {
            gray_w = sat_t;
        } else {
            let segments = shot.blurs.len() as f32;
            let pos = blur_t * segments;
            if pos >= segments {
                blur_weights[shot.blurs.len() - 1] = blur_t;
            } else {
                let seg = pos.floor() as usize;
                let frac = smootherstep(pos - seg as f32);
                if seg == 0 {
                    gray_w = sat_t * blur_t * (1.0 - frac);
                    blur_weights[0] = blur_t * frac;
                } else {
                    blur_weights[seg - 1] = blur_t * (1.0 - frac);
                    blur_weights[seg] = blur_t * frac;
                }
            }
        }

        let mut overlays: Vec<(egui::TextureId, f32)> = Vec::new();
        if gray_w > 0.0005 {
            overlays.push((shot.gray.id(), gray_w));
        }
        for (level, &w) in blur_weights.iter().enumerate() {
            if w > 0.0005 {
                overlays.push((shot.blurs[level].id(), w));
            }
        }

        let mut alphas = vec![0.0f32; overlays.len()];
        let mut tail = 0.0f32;
        for i in (0..overlays.len()).rev() {
            let w = overlays[i].1;
            let a = (w / (1.0 - tail)).clamp(0.0, 1.0);
            alphas[i] = a;
            tail += w;
        }

        for ((tex, _), a) in overlays.into_iter().zip(alphas) {
            painter.image(
                tex,
                rect,
                uv,
                egui::Color32::from_white_alpha((a * 255.0).round() as u8),
            );
        }
    });
}

impl eframe::App for SecondLookApp {
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
        self.poll_workers(&ctx);

        if !self.splash_done {
            let elapsed = self.splash_started.elapsed().as_secs_f32();
            if elapsed >= branding::SPLASH_DURATION_SECONDS {
                self.splash_done = true;
            } else {
                let skip_requested = ctx.input(|input| {
                    input.pointer.any_pressed()
                        || input
                            .events
                            .iter()
                            .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                });
                if skip_requested {
                    self.splash_done = true;
                    ctx.request_repaint();
                    return;
                }
                branding::paint_splash(&ctx, elapsed);
                ctx.request_repaint();
                if elapsed < branding::SPLASH_HOLD_SECONDS {
                    return;
                }
            }
        }

        let dt = ctx.input(|input| input.stable_dt).min(0.05);
        self.loading_fx.update(self.loading > 0, dt);
        let loading_amount = self.loading_fx.amount();

        if self.shot_a.is_some() && self.shot_b.is_some() {
            let pressed = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F));
            if pressed {
                std::mem::swap(&mut self.shot_a, &mut self.shot_b);
            }
        }

        egui::Panel::top("top").show(root_ui, |ui| {
            ui.horizontal(|ui| {
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                let logo_rect = logo_rect.shrink(2.0).translate(Vec2::new(0.0, 2.0));
                branding::paint_mark(ui.painter(), logo_rect, 1.0, 1.0);
                ui.heading("secondlook");
                ui.separator();
                if ui
                    .add_enabled(!self.picking, egui::Button::new("Открыть кадр (или 2 сразу)"))
                    .clicked()
                {
                    self.start_open(false);
                }
                if ui
                    .add_enabled(!self.picking, egui::Button::new("Добавить кадр для сравнения"))
                    .on_hover_text("Можно нажать, даже пока первый кадр ещё грузится")
                    .clicked()
                {
                    self.start_open(true);
                }
                if self.shot_b.is_some() {
                    ui.checkbox(&mut self.compare_mode, "Сравнение кадров");
                    if ui
                        .button("<-> Поменять A / B (F)")
                        .on_hover_text("В боковом режиме меняет кадры местами, в одиночном — переключает текущий кадр для A/B-сравнения на месте")
                        .clicked()
                    {
                        std::mem::swap(&mut self.shot_a, &mut self.shot_b);
                    }
                }
                ui.separator();
                if self.loading > 0 {
                    ui.spinner();
                }
                ui.label(&self.status);
            });
        });

        egui::Panel::right("feedback")
            .resizable(true)
            .default_size(330.0)
            .show(root_ui, |ui| {
                ui.heading("Второй взгляд");
                ui.separator();
                match (&self.shot_a, &self.shot_b, self.compare_mode) {
                    (Some(a), Some(b), true) => {
                        ui.label("Метрики: кадр A / кадр B (разница B − A)");
                        ui.add_space(4.0);
                        ui.label(format!(
                            "Яркость: {:.3} / {:.3} ({:+.3})",
                            a.feedback.luma_mean,
                            b.feedback.luma_mean,
                            b.feedback.luma_mean - a.feedback.luma_mean
                        ));
                        ui.label(format!(
                            "Теплота R/B: {:.3} / {:.3} ({:+.3})",
                            a.feedback.warmth,
                            b.feedback.warmth,
                            b.feedback.warmth - a.feedback.warmth
                        ));
                        ui.label(format!(
                            "Контраст СКО: {:.3} / {:.3} ({:+.3})",
                            a.feedback.contrast_std,
                            b.feedback.contrast_std,
                            b.feedback.contrast_std - a.feedback.contrast_std
                        ));
                        ui.separator();
                        ui.label(format!("Сейчас слева / текущий (A): {}", a.name));
                        ui.label(format!("Справа / партнёр (B): {}", b.name));
                        ui.small("Клавиша F или кнопка <-> переключают кадры местами.");
                    }
                    (Some(a), _, _) => {
                        ui.label(a.feedback.exposure_advice());
                        ui.add_space(8.0);
                        ui.label(a.feedback.warmth_advice());
                        ui.add_space(8.0);
                        ui.label(a.feedback.contrast_advice());
                        ui.separator();
                        ui.label(format!("Контраст (СКО яркости): {:.3}", a.feedback.contrast_std));
                        ui.label(format!("Соотношение R/B: {:.3}", a.feedback.warmth));
                        if self.shot_b.is_some() {
                            ui.separator();
                            ui.small("Советы относятся к текущему кадру A. Нажми Tab, чтобы посмотреть советы для кадра B.");
                        }
                    }
                    _ => {
                        ui.label("Загрузи кадр для разбора.");
                    }
                }
            });

        egui::CentralPanel::default().show(root_ui, |ui| {
            match (&self.shot_a, &self.shot_b, self.compare_mode) {
                (Some(a), Some(b), true) => {
                    ui.columns(2, |cols| {
                        draw_image_fit(&mut cols[0], a, loading_amount);
                        draw_image_fit(&mut cols[1], b, loading_amount);
                    });
                }
                (Some(a), _, _) => draw_image_fit(ui, a, loading_amount),
                _ => {
                    ui.centered_and_justified(|ui| {
                        ui.label("Нажми «Открыть кадр» — поддерживаются JPG, PNG, WEBP, TIFF");
                    });
                }
            }
        });

        if self.loading_fx.is_visible() {
            self.loading_fx.paint(&ctx);
        }
        if self.loading > 0 || self.loading_fx.is_visible() {
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("secondlook")
            .with_inner_size([1280.0, 800.0])
            .with_icon(branding::app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "secondlook",
        options,
        Box::new(|cc| Ok(Box::new(SecondLookApp::new(cc)))),
    )
}
