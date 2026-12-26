#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use image::RgbaImage;

const MAX_PREVIEW_SIDE: u32 = 2048;

struct Shot {
    name: String,
    texture: TextureHandle,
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
    let scale = (max_w as f64 / width as f64).min(max_h as f64 / height as f64).min(1.0);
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
            format!("Кадр тёмный (средняя яркость {:.2}). Попробуй +{:.1} EV.", self.luma_mean, -ev * 0.5)
        } else if ev > 0.6 {
            format!("Кадр светлый (средняя яркость {:.2}). Попробуй {:.1} EV и проверь пересветы.", self.luma_mean, -ev * 0.4)
        } else {
            format!("Экспозиция близка к норме (средняя яркость {:.2}).", self.luma_mean)
        }
    }

    fn warmth_advice(&self) -> String {
        if self.warmth > 1.2 {
            format!("Баланс тёплый (R/B = {:.2}). Если лишняя желтизна — сдвинь температуру чуть холоднее.", self.warmth)
        } else if self.warmth < 0.9 {
            format!("Баланс холодный (R/B = {:.2}). Для уюта можно добавить тепла.", self.warmth)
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
    feedback: Feedback,
}

enum WorkerMsg {
    Picked { paths: Vec<PathBuf>, prefer_second: bool },
    Loaded { decoded: Box<DecodedShot>, slot_second: bool },
    Failed(String),
}

fn decode_shot(path: &Path) -> Result<DecodedShot, String> {
    let rgba = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let original_size = rgba.dimensions();
    let feedback = Feedback::from_rgba(&rgba);
    let preview = if original_size.0 > MAX_PREVIEW_SIDE || original_size.1 > MAX_PREVIEW_SIDE {
        let (pw, ph) = fit_within(original_size.0, original_size.1, MAX_PREVIEW_SIDE, MAX_PREVIEW_SIDE);
        image::imageops::thumbnail(&rgba, pw, ph)
    } else {
        rgba
    };
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "кадр".to_string());
    Ok(DecodedShot {
        is_second: false,
        name,
        original_size,
        preview,
        feedback,
    })
}

struct SecondLookApp {
    shot_a: Option<Shot>,
    shot_b: Option<Shot>,
    compare_mode: bool,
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
                .add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"])
                .pick_files()
                .unwrap_or_default();
            let _ = tx.send(WorkerMsg::Picked { paths, prefer_second });
        });
    }

    fn spawn_decode(&mut self, path: PathBuf, slot_second: bool) {
        self.loading += 1;
        let tx = self.tx.clone();
        thread::spawn(move || match decode_shot(&path) {
            Ok(mut decoded) => {
                decoded.is_second = slot_second;
                let _ = tx.send(WorkerMsg::Loaded { decoded: Box::new(decoded), slot_second });
            }
            Err(err) => {
                let _ = tx.send(WorkerMsg::Failed(format!("Не удалось открыть {}: {err}", path.display())));
            }
        });
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Picked { paths, prefer_second } => {
                    self.picking = false;
                    if paths.is_empty() {
                        if self.loading == 0 {
                            self.status = "Выбор файла отменён".to_string();
                        }
                        continue;
                    }
                    let count = paths.len();
                    for (idx, path) in paths.into_iter().enumerate() {
                        let slot_second = if count >= 2 {
                            idx == 1
                        } else {
                            prefer_second
                        };
                        self.spawn_decode(path, slot_second);
                    }
                    self.status = format!("Загружаю в фоне файлов: {count}");
                }
                WorkerMsg::Loaded { decoded, slot_second } => {
                    self.loading = self.loading.saturating_sub(1);
                    let w = decoded.preview.width() as usize;
                    let h = decoded.preview.height() as usize;
                    let color_image = ColorImage::from_rgba_unmultiplied([w, h], decoded.preview.as_raw());
                    let texture = ctx.load_texture(decoded.name.clone(), color_image, TextureOptions::LINEAR);
                    let shot = Shot {
                        name: decoded.name,
                        texture,
                        original_size: decoded.original_size,
                        feedback: decoded.feedback,
                    };
                    self.status = format!("Загружен {} ({}×{})", shot.name, shot.original_size.0, shot.original_size.1);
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

fn draw_image_fit(ui: &mut egui::Ui, shot: &Shot) {
    let available = ui.available_size() - Vec2::new(0.0, 24.0);
    let tex_size = Vec2::new(shot.texture.resolution()[0] as f32, shot.texture.resolution()[1] as f32);
    let scale = (available.x / tex_size.x).min(available.y / tex_size.y).min(1.0);
    let draw_size = tex_size * scale.max(0.05);
    ui.vertical_centered(|ui| {
        ui.label(format!("{} ({}×{})", shot.name, shot.original_size.0, shot.original_size.1));
        ui.add(egui::Image::new(&shot.texture).fit_to_exact_size(draw_size));
    });
}

impl eframe::App for SecondLookApp {
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
        self.poll_workers(&ctx);

        if self.shot_a.is_some() && self.shot_b.is_some() {
            let pressed = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F));
            if pressed {
                std::mem::swap(&mut self.shot_a, &mut self.shot_b);
            }
        }

        egui::Panel::top("top").show(root_ui, |ui| {
            ui.horizontal(|ui| {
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

        egui::CentralPanel::default().show(root_ui, |ui| match (&self.shot_a, &self.shot_b, self.compare_mode) {
            (Some(a), Some(b), true) => {
                ui.columns(2, |cols| {
                    draw_image_fit(&mut cols[0], a);
                    draw_image_fit(&mut cols[1], b);
                });
            }
            (Some(a), _, _) => draw_image_fit(ui, a),
            _ => {
                ui.centered_and_justified(|ui| {
                    ui.label("Нажми «Открыть кадр» — поддерживаются JPG, PNG, WEBP, TIFF");
                });
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("secondlook")
            .with_inner_size([1280.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "secondlook",
        options,
        Box::new(|cc| Ok(Box::new(SecondLookApp::new(cc)))),
    )
}
