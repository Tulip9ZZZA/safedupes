#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! SafeDupes v2 desktop app (egui/eframe).
//!
//! Review-first GUI: drag-and-drop or pick folders, watch live scan progress
//! with cancel, review exact and similar groups, override Smart Select keepers,
//! and move non-keepers to a reversible, manifest-backed quarantine.

mod theme;

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use image::imageops::FilterType;
use safedupes_core::models::{FileRecord, MoveStatus};
use safedupes_core::{
    grouping, manifests, quarantine, similar, Config, DuplicateGroup, Progress, SimilarGroup,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use theme::{Palette, ThemeMode};

fn main() -> eframe::Result {
    let icon = load_icon();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([900.0, 580.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "SafeDupes v2",
        options,
        Box::new(|cc| Ok(Box::new(SafeDupesApp::new(cc)))),
    )
}

fn load_icon() -> egui::IconData {
    let png = include_bytes!("../../../assets/safedupes-icon-256.png");
    if let Ok(img) = image::load_from_memory(png) {
        let rgba = img.to_rgba8();
        return egui::IconData {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        };
    }
    egui::IconData {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 0],
    }
}

fn load_brand_mark(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let png = include_bytes!("../../../assets/safedupes-mark-64.png");
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let pixels = img
        .pixels()
        .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
        .collect();
    Some(ctx.load_texture(
        "safedupes_brand_mark",
        egui::ColorImage::new([img.width() as usize, img.height() as usize], pixels),
        egui::TextureOptions::LINEAR,
    ))
}

enum WorkerMsg {
    ScanDone {
        summary: safedupes_core::ScanSummary,
        records: Vec<FileRecord>,
    },
    QuarantineDone {
        moved: usize,
        refused: usize,
        manifest: Option<String>,
    },
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Duplicates,
    Similar,
}

struct SafeDupesApp {
    config: Config,
    theme_mode: ThemeMode,
    palette: Palette,
    brand_mark: Option<egui::TextureHandle>,
    folders: Vec<String>,
    manual_folder_input: String,
    scanning: bool,
    progress: Option<Arc<Progress>>,
    rx: Option<Receiver<WorkerMsg>>,
    tx: Sender<WorkerMsg>,
    records: Vec<FileRecord>,
    summary: Option<safedupes_core::ScanSummary>,
    exact_groups: Vec<DuplicateGroup>,
    similar_groups: Vec<SimilarGroup>,
    tab: Tab,
    expanded_groups: HashSet<(u8, u32)>,
    search_query: String,
    dhash_threshold: u32,
    phash_threshold: u32,
    include_empty: bool,
    status_line: String,
    error_line: Option<String>,
    thumbnails: HashMap<String, Option<egui::TextureHandle>>,
}

impl SafeDupesApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme_mode = ThemeMode::Dark;
        let palette = theme::apply(&cc.egui_ctx, theme_mode);
        let brand_mark = load_brand_mark(&cc.egui_ctx);
        let (tx, rx) = channel::<WorkerMsg>();
        Self {
            config: Config::default(),
            theme_mode,
            palette,
            brand_mark,
            folders: Vec::new(),
            manual_folder_input: String::new(),
            scanning: false,
            progress: None,
            rx: Some(rx),
            tx,
            records: Vec::new(),
            summary: None,
            exact_groups: Vec::new(),
            similar_groups: Vec::new(),
            tab: Tab::Duplicates,
            expanded_groups: HashSet::new(),
            search_query: String::new(),
            dhash_threshold: 8,
            phash_threshold: 10,
            include_empty: false,
            status_line: "Add or drop folders to start a local, read-only scan.".into(),
            error_line: None,
            thumbnails: HashMap::new(),
        }
    }

    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.theme_mode = match self.theme_mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.palette = theme::apply(ctx, self.theme_mode);
    }

    fn add_folder_path(&mut self, path: String) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self.folders.iter().any(|existing| existing == trimmed) {
            self.folders.push(trimmed.to_owned());
            self.error_line = None;
        }
    }

    fn pick_folder(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.add_folder_path(dir.display().to_string());
        }
    }

    fn start_scan(&mut self) {
        if self.folders.is_empty() {
            self.error_line = Some("Add at least one folder before scanning.".into());
            return;
        }
        self.error_line = None;
        self.scanning = true;
        self.records.clear();
        self.exact_groups.clear();
        self.similar_groups.clear();
        self.expanded_groups.clear();
        let progress = Arc::new(Progress::new());
        self.progress = Some(Arc::clone(&progress));
        let roots = self.folders.clone();
        let config = self.config.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let (summary, records) =
                safedupes_core::scanner::scan_roots(&roots, &config, &progress);
            let _ = tx.send(WorkerMsg::ScanDone { summary, records });
        });
    }

    fn rebuild_groups(&mut self) {
        self.exact_groups = grouping::find_exact_groups(&self.records, self.include_empty);
        let mut cfg = self.config.clone();
        cfg.dhash_threshold = self.dhash_threshold;
        cfg.phash_threshold = self.phash_threshold;
        self.similar_groups = similar::find_similar_groups(&self.records, &cfg);
        self.expanded_groups.clear();
        if let Some(first) = self.exact_groups.first() {
            self.expanded_groups.insert((0, first.id));
        }
        if let Some(first) = self.similar_groups.first() {
            self.expanded_groups.insert((1, first.id));
        }
    }

    fn selected_non_keepers(&self) -> Vec<(PathBuf, String, u64, f64, u32)> {
        match self.tab {
            Tab::Duplicates => {
                let mut out = Vec::new();
                for g in &self.exact_groups {
                    for (idx, f) in g.files.iter().enumerate() {
                        if idx != g.keeper_index {
                            out.push((
                                PathBuf::from(&f.path),
                                f.digest.clone().unwrap_or_default(),
                                f.size,
                                f.mtime,
                                g.id,
                            ));
                        }
                    }
                }
                out
            }
            Tab::Similar => {
                let mut out = Vec::new();
                for g in &self.similar_groups {
                    for (idx, f) in g.files.iter().enumerate() {
                        if idx != g.keeper_index {
                            out.push((
                                PathBuf::from(&f.path),
                                String::new(),
                                f.size,
                                f.mtime,
                                g.id,
                            ));
                        }
                    }
                }
                out
            }
        }
    }

    fn active_reclaim_stats(&self) -> (usize, u64) {
        match self.tab {
            Tab::Duplicates => {
                let count = self
                    .exact_groups
                    .iter()
                    .map(|g| g.files.len().saturating_sub(1))
                    .sum();
                let bytes = self.exact_groups.iter().map(|g| g.reclaimable_bytes).sum();
                (count, bytes)
            }
            Tab::Similar => {
                let mut count = 0usize;
                let mut bytes = 0u64;
                for g in &self.similar_groups {
                    for (idx, f) in g.files.iter().enumerate() {
                        if idx != g.keeper_index {
                            count += 1;
                            bytes = bytes.saturating_add(f.size);
                        }
                    }
                }
                (count, bytes)
            }
        }
    }

    fn quarantine_reviewed(&mut self) {
        let selected_files = self.selected_non_keepers();
        if selected_files.is_empty() {
            self.status_line = "Nothing to quarantine in the active tab.".into();
            return;
        }
        self.error_line = None;
        self.status_line = format!("Quarantining {} files...", selected_files.len());
        let config = self.config.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            use rayon::prelude::*;
            let actions: Vec<safedupes_core::QuarantineAction> = selected_files
                .par_iter()
                .map(|(path, digest, size, mtime, gid)| {
                    let digest_owned: String = if digest.is_empty() {
                        safedupes_core::hashing::compute_hash(
                            path,
                            config.hash_algorithm,
                            config.chunk_size,
                        )
                        .unwrap_or_default()
                    } else {
                        digest.clone()
                    };
                    quarantine::quarantine_file(path, &digest_owned, *size, *mtime, *gid, &config)
                })
                .collect();
            let moved = actions
                .iter()
                .filter(|a| a.status == MoveStatus::Success)
                .count();
            let refused = actions
                .iter()
                .filter(|a| a.status == MoveStatus::Failed)
                .count();
            let manifest = manifests::create_manifest(&actions, None)
                .ok()
                .map(|p| p.display().to_string());
            let _ = tx.send(WorkerMsg::QuarantineDone {
                moved,
                refused,
                manifest,
            });
        });
    }

    fn restore_latest_manifest(&mut self) {
        let dir = self.config.manifest_root.clone();
        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let path = e.path();
                if path.extension().and_then(|s| s.to_str()) == Some("json") {
                    let modified = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                        best = Some((modified, path));
                    }
                }
            }
        }
        match best {
            Some((_, path)) => match manifests::restore_from_manifest(&path, false, &self.config) {
                Ok(action) => {
                    self.error_line = None;
                    self.status_line = format!(
                        "Restored {} files ({} conflicts untouched, {} failed) from {}",
                        action.files_restored,
                        action.conflicts_detected,
                        action.files_failed,
                        path.display()
                    );
                }
                Err(e) => self.error_line = Some(format!("Restore failed: {e}")),
            },
            None => self.error_line = Some("No quarantine manifests found yet.".into()),
        }
    }

    fn get_or_load_thumbnail(
        &mut self,
        ctx: &egui::Context,
        path: &str,
    ) -> Option<egui::TextureHandle> {
        if !safedupes_core::scanner::is_image_path(path) {
            return None;
        }
        if let Some(entry) = self.thumbnails.get(path) {
            return entry.clone();
        }
        let handle = image::ImageReader::open(path)
            .ok()
            .and_then(|r| r.with_guessed_format().ok())
            .and_then(|r| r.decode().ok())
            .map(|img| {
                let thumb = img.resize(96, 96, FilterType::Triangle).to_rgba8();
                let pixels = thumb
                    .pixels()
                    .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                    .collect();
                ctx.load_texture(
                    path.to_owned(),
                    egui::ColorImage::new(
                        [thumb.width() as usize, thumb.height() as usize],
                        pixels,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
        self.thumbnails.insert(path.to_owned(), handle.clone());
        handle
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            if let Some(path) = file.path {
                let target = if path.is_dir() {
                    path
                } else {
                    path.parent().map(Path::to_path_buf).unwrap_or(path)
                };
                self.add_folder_path(target.display().to_string());
            }
        }
    }

    fn ui_topbar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border))
            .inner_margin(Margin::symmetric(16, 10));

        egui::TopBottomPanel::top("topbar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(mark) = &self.brand_mark {
                        ui.add(egui::Image::new((mark.id(), Vec2::new(26.0, 26.0))));
                    }
                    ui.label(RichText::new("SafeDupes").size(18.0).strong().color(p.text));
                    theme::badge(ui, "v2.0", p.info, p.info_soft);

                    ui.add_space(16.0);

                    let dup_label = format!("Exact duplicates ({})", self.exact_groups.len());
                    let sim_label = format!("Similar images ({})", self.similar_groups.len());
                    self.ui_tab_pill(ui, Tab::Duplicates, &dup_label);
                    self.ui_tab_pill(ui, Tab::Similar, &sim_label);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.scanning {
                            if ui.add(theme::danger_button("Cancel scan", &p)).clicked() {
                                if let Some(progress) = &self.progress {
                                    progress
                                        .cancelled
                                        .store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                            }
                        } else if ui
                            .add_enabled(
                                !self.folders.is_empty(),
                                theme::primary_button("Scan folders", &p),
                            )
                            .clicked()
                        {
                            self.start_scan();
                        }

                        if ui
                            .add_enabled(
                                !self.scanning,
                                theme::secondary_button("Restore last", &p),
                            )
                            .clicked()
                        {
                            self.restore_latest_manifest();
                        }

                        let theme_label = match self.theme_mode {
                            ThemeMode::Dark => "Light mode",
                            ThemeMode::Light => "Dark mode",
                        };
                        if ui.add(theme::secondary_button(theme_label, &p)).clicked() {
                            self.toggle_theme(ctx);
                        }
                    });
                });
            });
    }

    fn ui_tab_pill(&mut self, ui: &mut egui::Ui, target: Tab, label: &str) {
        let p = self.palette;
        let active = self.tab == target;
        let (fill, stroke, text_color) = if active {
            (p.info_soft, Stroke::new(1.0_f32, p.info), p.text)
        } else {
            (Color32::TRANSPARENT, Stroke::NONE, p.text_muted)
        };
        let btn = egui::Button::new(RichText::new(label).strong().color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 32.0));
        if ui.add(btn).clicked() {
            self.tab = target;
        }
    }

    fn ui_sidebar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border))
            .inner_margin(Margin::same(16));

        egui::SidePanel::left("controls")
            .resizable(true)
            .default_width(296.0)
            .width_range(260.0..=360.0)
            .frame(frame)
            .show(ctx, |ui| {
                ui.label(RichText::new("Folders").size(15.0).strong().color(p.text));
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.scanning, theme::secondary_button("Add folder", &p))
                        .clicked()
                    {
                        self.pick_folder();
                    }
                    if ui
                        .add_enabled(
                            !self.scanning && !self.folders.is_empty(),
                            theme::secondary_button("Clear", &p),
                        )
                        .clicked()
                    {
                        self.folders.clear();
                    }
                });

                ui.add_space(4.0);
                let mut submit_manual = false;
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.manual_folder_input)
                            .hint_text("Paste folder path + Enter")
                            .desired_width(ui.available_width() - 44.0),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit_manual = true;
                    }
                    if ui.add(theme::secondary_button("+", &p)).clicked() {
                        submit_manual = true;
                    }
                });
                if submit_manual {
                    let path = std::mem::take(&mut self.manual_folder_input);
                    self.add_folder_path(path);
                }

                ui.add_space(6.0);
                if self.folders.is_empty() {
                    egui::Frame::new()
                        .fill(p.input_bg)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("No folders added yet. Click Add folder or drop folders anywhere.")
                                    .small()
                                    .color(p.text_muted),
                            );
                        });
                } else {
                    let mut remove_idx: Option<usize> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("folder_list")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            for (i, folder) in self.folders.iter().enumerate() {
                                egui::Frame::new()
                                    .fill(p.input_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(folder).small().color(p.text),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("x").clicked() {
                                                        remove_idx = Some(i);
                                                    }
                                                },
                                            );
                                        });
                                    });
                            }
                        });
                    if let Some(idx) = remove_idx {
                        self.folders.remove(idx);
                    }
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                ui.label(
                    RichText::new("Similarity thresholds")
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(4.0);
                ui.add(egui::Slider::new(&mut self.dhash_threshold, 0..=24).text("dHash dist"));
                ui.add(egui::Slider::new(&mut self.phash_threshold, 0..=24).text("pHash dist"));
                ui.checkbox(&mut self.include_empty, "Include empty files");
                ui.add_space(4.0);
                if ui
                    .add_enabled(
                        !self.scanning && !self.records.is_empty(),
                        theme::secondary_button("Recompute groups", &p),
                    )
                    .clicked()
                {
                    self.rebuild_groups();
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                let (non_keepers, reclaim_bytes) = self.active_reclaim_stats();
                ui.label(
                    RichText::new("Quarantine action")
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(4.0);
                let action_label = if non_keepers > 0 {
                    format!(
                        "Quarantine {} files ({})",
                        non_keepers,
                        human_bytes(reclaim_bytes)
                    )
                } else {
                    "Quarantine non-keepers".into()
                };
                if ui
                    .add_enabled(
                        !self.scanning && non_keepers > 0,
                        theme::primary_button(&action_label, &p)
                            .min_size(Vec2::new(ui.available_width(), 36.0)),
                    )
                    .clicked()
                {
                    self.quarantine_reviewed();
                }

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(p.keep_soft)
                    .stroke(Stroke::new(1.0_f32, p.keep.linear_multiply(0.5)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Reversible quarantine only")
                                .small()
                                .strong()
                                .color(p.keep),
                        );
                        ui.label(
                            RichText::new(
                                "Every moved file is verified before moving and logged in an atomic JSON manifest. Nothing is ever permanently deleted.",
                            )
                            .small()
                            .color(p.text_muted),
                        );
                    });
            });
    }

    fn ui_statusbar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border))
            .inner_margin(Margin::symmetric(16, 8));

        egui::TopBottomPanel::bottom("statusbar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let dot_color = if self.error_line.is_some() {
                        p.danger
                    } else if self.scanning {
                        p.accent
                    } else {
                        p.keep
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, dot_color);

                    if self.scanning {
                        if let Some(progress) = &self.progress {
                            let snap = progress.snapshot();
                            ui.label(
                                RichText::new(format!(
                                    "Scanning {} | {} seen, {} hashed, {}",
                                    snap.current_root,
                                    snap.files_seen,
                                    snap.files_hashed,
                                    human_bytes(snap.bytes_seen)
                                ))
                                .small()
                                .color(p.text),
                            );
                        }
                    } else {
                        ui.label(RichText::new(&self.status_line).small().color(p.text_muted));
                    }

                    if let Some(err) = self.error_line.clone() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Dismiss").clicked() {
                                self.error_line = None;
                            }
                            ui.label(RichText::new(err).small().strong().color(p.danger));
                        });
                    }
                });
            });
    }

    fn ui_empty_state(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.16).max(24.0));
            if let Some(mark) = &self.brand_mark {
                ui.add(egui::Image::new((mark.id(), Vec2::new(56.0, 56.0))));
                ui.add_space(14.0);
            }
            ui.label(
                RichText::new("Find duplicates without risking a single file")
                    .size(22.0)
                    .strong()
                    .color(p.text),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Scan locally with BLAKE3 and perceptual hashing. Review Smart Select keepers before anything moves.",
                )
                .color(p.text_muted),
            );
            ui.add_space(20.0);

            if self.folders.is_empty() {
                if ui
                    .add(theme::primary_button("Choose a folder to scan", &p))
                    .clicked()
                {
                    self.pick_folder();
                }
            } else if ui
                .add(theme::primary_button("Scan selected folders", &p))
                .clicked()
            {
                self.start_scan();
            }

            ui.add_space(28.0);
            theme::card_frame(&p).show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.columns(3, |cols| {
                    cols[0].label(RichText::new("1. Add folders").strong().color(p.text));
                    cols[0].label(
                        RichText::new("Pick or drag folders from your file manager.")
                            .small()
                            .color(p.text_muted),
                    );

                    cols[1].label(RichText::new("2. Review keepers").strong().color(p.text));
                    cols[1].label(
                        RichText::new("Inspect Smart Select reasons or pick your own keeper.")
                            .small()
                            .color(p.text_muted),
                    );

                    cols[2].label(RichText::new("3. Quarantine safely").strong().color(p.text));
                    cols[2].label(
                        RichText::new("Move extras with an atomic manifest for one-click restore.")
                            .small()
                            .color(p.text_muted),
                    );
                });
            });
        });
    }

    fn ui_scanning_state(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.22).max(32.0));
            theme::card_frame(&p).show(ui, |ui| {
                ui.set_max_width(480.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Scanning folders locally...")
                            .size(17.0)
                            .strong()
                            .color(p.text),
                    );
                });
                ui.add_space(10.0);
                if let Some(progress) = &self.progress {
                    let snap = progress.snapshot();
                    let frac = if snap.files_seen > 0 {
                        (snap.files_hashed as f32 / snap.files_seen as f32).clamp(0.05, 1.0)
                    } else {
                        0.05
                    };
                    ui.add(egui::ProgressBar::new(frac).animate(true));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "Seen: {} files  |  Hashed: {}  |  Data: {}",
                            snap.files_seen,
                            snap.files_hashed,
                            human_bytes(snap.bytes_seen)
                        ))
                        .monospace()
                        .small()
                        .color(p.text),
                    );
                    if !snap.current_root.is_empty() {
                        ui.label(
                            RichText::new(&snap.current_root)
                                .small()
                                .color(p.text_muted),
                        );
                    }
                }
            });
        });
    }

    fn ui_results(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let p = self.palette;
        let (non_keepers, reclaim_bytes) = self.active_reclaim_stats();
        let group_count = match self.tab {
            Tab::Duplicates => self.exact_groups.len(),
            Tab::Similar => self.similar_groups.len(),
        };

        // Top summary + filter toolbar.
        theme::card_frame(&p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(s) = &self.summary {
                    ui.label(
                        RichText::new(format!(
                            "{} files ({}) in {} ms",
                            s.files_scanned,
                            human_bytes(s.total_bytes),
                            s.duration_ms
                        ))
                        .strong()
                        .color(p.text),
                    );
                    ui.separator();
                }
                ui.label(
                    RichText::new(format!(
                        "{} groups  |  {} non-keepers ({} reclaimable)",
                        group_count,
                        non_keepers,
                        human_bytes(reclaim_bytes)
                    ))
                    .color(p.text_muted),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(theme::secondary_button("Collapse all", &p))
                        .clicked()
                    {
                        self.expanded_groups.clear();
                    }
                    if ui.add(theme::secondary_button("Expand all", &p)).clicked() {
                        match self.tab {
                            Tab::Duplicates => {
                                for g in &self.exact_groups {
                                    self.expanded_groups.insert((0, g.id));
                                }
                            }
                            Tab::Similar => {
                                for g in &self.similar_groups {
                                    self.expanded_groups.insert((1, g.id));
                                }
                            }
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Filter by filename or path...")
                            .desired_width(220.0),
                    );
                });
            });
        });

        ui.add_space(10.0);

        if group_count == 0 {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(
                    RichText::new(match self.tab {
                        Tab::Duplicates => "No exact duplicates found in the scanned folders.",
                        Tab::Similar => {
                            "No similar image groups matched the current dHash/pHash thresholds."
                        }
                    })
                    .size(16.0)
                    .color(p.text_muted),
                );
            });
            return;
        }

        let needle = self.search_query.trim().to_lowercase();
        let tab_key: u8 = match self.tab {
            Tab::Duplicates => 0,
            Tab::Similar => 1,
        };
        let mut keeper_override: Option<(usize, usize)> = None;

        egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Duplicates => {
                let groups_len = self.exact_groups.len();
                for gi in 0..groups_len {
                    let matches_filter = needle.is_empty()
                        || self.exact_groups[gi]
                            .files
                            .iter()
                            .any(|f| f.path.to_lowercase().contains(&needle));
                    if !matches_filter {
                        continue;
                    }
                    let gid = self.exact_groups[gi].id;
                    let file_count = self.exact_groups[gi].files.len();
                    let size = self.exact_groups[gi].size;
                    let reclaim = self.exact_groups[gi].reclaimable_bytes;
                    let reason = self.exact_groups[gi].keeper_reason.clone();
                    let keeper_idx = self.exact_groups[gi].keeper_index;
                    let files = self.exact_groups[gi].files.clone();
                    let title = format!(
                        "Group #{gid}  -  {file_count} copies of {}",
                        human_bytes(size)
                    );
                    let badge_text = format!("Reclaim {}", human_bytes(reclaim));

                    if let Some(new_keeper) = self.ui_group_card(
                        ctx,
                        ui,
                        (tab_key, gid),
                        &title,
                        &badge_text,
                        &reason,
                        keeper_idx,
                        &files,
                    ) {
                        keeper_override = Some((gi, new_keeper));
                    }
                    ui.add_space(8.0);
                }
            }
            Tab::Similar => {
                let groups_len = self.similar_groups.len();
                for gi in 0..groups_len {
                    let matches_filter = needle.is_empty()
                        || self.similar_groups[gi]
                            .files
                            .iter()
                            .any(|f| f.path.to_lowercase().contains(&needle));
                    if !matches_filter {
                        continue;
                    }
                    let gid = self.similar_groups[gi].id;
                    let file_count = self.similar_groups[gi].files.len();
                    let sim_pct = self.similar_groups[gi].similarity * 100.0;
                    let reason = self.similar_groups[gi].keeper_reason.clone();
                    let keeper_idx = self.similar_groups[gi].keeper_index;
                    let files = self.similar_groups[gi].files.clone();
                    let title = format!("Similar #{gid}  -  {file_count} images");
                    let badge_text = format!("{sim_pct:.0}% alike");

                    if let Some(new_keeper) = self.ui_group_card(
                        ctx,
                        ui,
                        (tab_key, gid),
                        &title,
                        &badge_text,
                        &reason,
                        keeper_idx,
                        &files,
                    ) {
                        keeper_override = Some((gi, new_keeper));
                    }
                    ui.add_space(8.0);
                }
            }
        });

        if let Some((gi, new_keeper)) = keeper_override {
            match self.tab {
                Tab::Duplicates => {
                    if let Some(g) = self.exact_groups.get_mut(gi) {
                        g.keeper_index = new_keeper;
                        g.keeper_reason = "Manual keeper selection".into();
                    }
                }
                Tab::Similar => {
                    if let Some(g) = self.similar_groups.get_mut(gi) {
                        g.keeper_index = new_keeper;
                        g.keeper_reason = "Manual keeper selection".into();
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ui_group_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        key: (u8, u32),
        title: &str,
        badge_text: &str,
        reason: &str,
        keeper_idx: usize,
        files: &[FileRecord],
    ) -> Option<usize> {
        let p = self.palette;
        let mut new_keeper: Option<usize> = None;
        let is_open = self.expanded_groups.contains(&key);

        theme::card_frame(&p).show(ui, |ui| {
            let header = ui.horizontal(|ui| {
                let arrow = if is_open { "v" } else { ">" };
                if ui
                    .add(
                        egui::Button::new(RichText::new(arrow).monospace().color(p.text_muted))
                            .frame(false),
                    )
                    .clicked()
                {
                    if is_open {
                        self.expanded_groups.remove(&key);
                    } else {
                        self.expanded_groups.insert(key);
                    }
                }
                if ui
                    .add(
                        egui::Label::new(RichText::new(title).strong().color(p.text))
                            .sense(egui::Sense::click()),
                    )
                    .clicked()
                {
                    if is_open {
                        self.expanded_groups.remove(&key);
                    } else {
                        self.expanded_groups.insert(key);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::badge(ui, badge_text, p.warn, p.warn_soft);
                });
            });
            let _ = header;

            if is_open {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Smart Select: {reason}"))
                        .small()
                        .italics()
                        .color(p.text_muted),
                );
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                for (fi, f) in files.iter().enumerate() {
                    let is_keeper = fi == keeper_idx;
                    let thumb = self.get_or_load_thumbnail(ctx, &f.path);
                    let parent = Path::new(&f.path)
                        .parent()
                        .map(|dir| dir.display().to_string())
                        .unwrap_or_default();

                    ui.horizontal(|ui| {
                        if let Some(handle) = thumb {
                            ui.add(
                                egui::Image::new((handle.id(), Vec2::new(48.0, 48.0)))
                                    .corner_radius(CornerRadius::same(6)),
                            );
                        }

                        if is_keeper {
                            theme::badge(ui, "KEEP", p.keep, p.keep_soft);
                        } else {
                            theme::badge(ui, "QUARANTINE", p.warn, p.warn_soft);
                        }

                        ui.vertical(|ui| {
                            ui.label(RichText::new(f.filename()).strong().color(p.text));
                            ui.label(RichText::new(parent).small().color(p.text_muted));
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !is_keeper
                                && ui
                                    .add(theme::secondary_button("Set as keeper", &p))
                                    .clicked()
                            {
                                new_keeper = Some(fi);
                            }
                            ui.label(
                                RichText::new(human_bytes(f.size))
                                    .monospace()
                                    .small()
                                    .color(p.text_muted),
                            );
                        });
                    });
                    if fi + 1 < files.len() {
                        ui.add_space(4.0);
                    }
                }
            }
        });

        new_keeper
    }
}

impl eframe::App for SafeDupesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_dropped_files(ctx);

        if let Some(rx) = self.rx.take() {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    WorkerMsg::ScanDone { summary, records } => {
                        self.summary = Some(summary.clone());
                        self.records = records;
                        self.scanning = false;
                        self.progress = None;
                        self.thumbnails.clear();
                        self.rebuild_groups();
                        let reclaim: u64 =
                            self.exact_groups.iter().map(|g| g.reclaimable_bytes).sum();
                        self.status_line = format!(
                            "Scanned {} files in {} ms: {} exact groups ({} reclaimable), {} similar groups.",
                            summary.files_scanned,
                            summary.duration_ms,
                            self.exact_groups.len(),
                            human_bytes(reclaim),
                            self.similar_groups.len()
                        );
                    }
                    WorkerMsg::QuarantineDone {
                        moved,
                        refused,
                        manifest,
                    } => {
                        self.status_line = format!(
                            "Quarantined {moved} files, refused {refused} (changed after scan). Manifest: {}",
                            manifest.unwrap_or_else(|| "none".into())
                        );
                        self.records.retain(|r| Path::new(&r.path).exists());
                        self.rebuild_groups();
                    }
                }
            }
            self.rx = Some(rx);
        }

        if self.scanning {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        self.ui_topbar(ctx);
        self.ui_statusbar(ctx);
        self.ui_sidebar(ctx);

        let p = self.palette;
        let center_frame = egui::Frame::new()
            .fill(p.canvas)
            .inner_margin(Margin::same(20));

        egui::CentralPanel::default()
            .frame(center_frame)
            .show(ctx, |ui| {
                if self.scanning {
                    self.ui_scanning_state(ui);
                } else if self.summary.is_none() {
                    self.ui_empty_state(ui);
                } else {
                    self.ui_results(ctx, ui);
                }
            });

        // Drag-and-drop hover overlay.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::new("drop_overlay"))
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    let painter = ui.painter();
                    painter.rect_filled(
                        screen,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(15, 22, 20, 210),
                    );
                    painter.rect_stroke(
                        screen.shrink(24.0),
                        CornerRadius::same(14),
                        Stroke::new(2.0_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        "Drop folders here to add them to SafeDupes",
                        egui::FontId::proportional(22.0),
                        Color32::WHITE,
                    );
                });
        }
    }
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
