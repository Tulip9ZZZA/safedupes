#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! SafeDupes v2 desktop app (egui/eframe).
//!
//! Review-first local duplicate finder and disk cleaner:
//! - Drag-and-drop, native picker, quick-add OS folders, or flexible path paste
//! - Non-blocking scans and background thumbnail decoding
//! - Smart Select keepers with per-group selection, sorting, and image preview
//! - Reversible quarantine with inline Undo banner and Quarantine History browser

mod icons;
mod theme;

use chrono::{DateTime, Local, Utc};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use icons::Icon;
use image::imageops::FilterType;
use safedupes_core::models::{FileRecord, MoveStatus};
use safedupes_core::{
    grouping, manifests, quarantine, similar, Config, DuplicateGroup, Progress, SimilarGroup,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;
use theme::{Palette, ThemeMode};

const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

fn main() -> eframe::Result {
    let icon = load_icon();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "SafeDupes",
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

struct ImageDecodeRequest {
    cache_key: String,
    path: String,
    max_dim: u32,
}

enum WorkerMsg {
    ScanDone {
        summary: safedupes_core::ScanSummary,
        records: Vec<FileRecord>,
    },
    QuarantineDone {
        moved: usize,
        refused: usize,
        reclaimed_bytes: u64,
        manifest: Option<String>,
    },
    ImageDecoded {
        cache_key: String,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    ImageFailed {
        cache_key: String,
    },
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Duplicates,
    Similar,
    History,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum SortOrder {
    ReclaimDesc,
    CopiesDesc,
    NameAsc,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BannerKind {
    Success,
    Info,
    Error,
}

struct ActionBanner {
    kind: BannerKind,
    title: String,
    detail: String,
    undo_manifest: Option<PathBuf>,
}

enum ImageState {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

struct PreviewModal {
    tab: Tab,
    group_index: usize,
    keeper_file: FileRecord,
    selected_index: usize,
    selected_file: FileRecord,
    is_selected_keeper: bool,
}

struct ManifestRecord {
    path: PathBuf,
    created_label: String,
    file_count: usize,
    total_bytes: u64,
    remaining_in_quarantine: usize,
    entries: Vec<(String, String, u64)>,
}

struct SafeDupesApp {
    config: Config,
    theme_mode: ThemeMode,
    palette: Palette,
    brand_mark: Option<egui::TextureHandle>,

    // Folder selection state
    folders: Vec<String>,
    manual_folder_input: String,
    folder_input_error: Option<String>,
    quick_folders: Vec<(String, String)>,

    // Scan & background job state
    scanning: bool,
    quarantining: bool,
    scan_started_at: Option<Instant>,
    progress: Option<Arc<Progress>>,
    rx: Option<Receiver<WorkerMsg>>,
    tx: Sender<WorkerMsg>,
    img_req_tx: Sender<ImageDecodeRequest>,

    // Scan results & view state
    records: Vec<FileRecord>,
    summary: Option<safedupes_core::ScanSummary>,
    exact_groups: Vec<DuplicateGroup>,
    similar_groups: Vec<SimilarGroup>,
    tab: Tab,
    sort_order: SortOrder,
    expanded_groups: HashSet<(u8, u32)>,
    excluded_groups: HashSet<(u8, u32)>,
    search_query: String,
    focus_search_requested: bool,

    // Progressive disclosure options
    show_options: bool,
    dhash_threshold: u32,
    phash_threshold: u32,
    include_empty: bool,

    // Feedback, history & preview
    status_line: String,
    banner: Option<ActionBanner>,
    images: HashMap<String, ImageState>,
    preview: Option<PreviewModal>,
    history: Vec<ManifestRecord>,
    expanded_manifests: HashSet<PathBuf>,
}

impl SafeDupesApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme_mode = ThemeMode::Dark;
        let palette = theme::apply(&cc.egui_ctx, theme_mode);
        let brand_mark = load_brand_mark(&cc.egui_ctx);
        let (tx, rx) = channel::<WorkerMsg>();

        // Dedicated background worker for non-blocking thumbnail and preview decoding.
        let (img_req_tx, img_req_rx) = channel::<ImageDecodeRequest>();
        let img_worker_tx = tx.clone();
        let repaint_ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            while let Ok(req) = img_req_rx.recv() {
                let decoded = image::ImageReader::open(&req.path)
                    .ok()
                    .and_then(|r| r.with_guessed_format().ok())
                    .and_then(|r| r.decode().ok())
                    .map(|img| {
                        let resized = img
                            .resize(req.max_dim, req.max_dim, FilterType::Triangle)
                            .to_rgba8();
                        let w = resized.width() as usize;
                        let h = resized.height() as usize;
                        (w, h, resized.into_raw())
                    });
                let msg = match decoded {
                    Some((width, height, rgba)) => WorkerMsg::ImageDecoded {
                        cache_key: req.cache_key,
                        width,
                        height,
                        rgba,
                    },
                    None => WorkerMsg::ImageFailed {
                        cache_key: req.cache_key,
                    },
                };
                if img_worker_tx.send(msg).is_err() {
                    break;
                }
                repaint_ctx.request_repaint();
            }
        });

        let config = Config::default();
        let history = load_manifest_history(&config.manifest_root);
        let quick_folders = detect_quick_folders();

        Self {
            config,
            theme_mode,
            palette,
            brand_mark,
            folders: Vec::new(),
            manual_folder_input: String::new(),
            folder_input_error: None,
            quick_folders,
            scanning: false,
            quarantining: false,
            scan_started_at: None,
            progress: None,
            rx: Some(rx),
            tx,
            img_req_tx,
            records: Vec::new(),
            summary: None,
            exact_groups: Vec::new(),
            similar_groups: Vec::new(),
            tab: Tab::Duplicates,
            sort_order: SortOrder::ReclaimDesc,
            expanded_groups: HashSet::new(),
            excluded_groups: HashSet::new(),
            search_query: String::new(),
            focus_search_requested: false,
            show_options: false,
            dhash_threshold: 8,
            phash_threshold: 10,
            include_empty: false,
            status_line: "Ready. Add or drop folders to start a local, read-only scan.".into(),
            banner: None,
            images: HashMap::new(),
            preview: None,
            history,
            expanded_manifests: HashSet::new(),
        }
    }

    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.theme_mode = match self.theme_mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.palette = theme::apply(ctx, self.theme_mode);
    }

    /// Flexible path input (Postel's Law): strips quotes, expands leading `~`,
    /// validates the directory exists, and prevents duplicates.
    fn add_folder_path(&mut self, raw: String) -> bool {
        let normalized = normalize_folder_input(&raw);
        if normalized.is_empty() {
            return false;
        }
        let path = Path::new(&normalized);
        if !path.is_dir() {
            self.folder_input_error = Some(format!(
                "folder not found: {normalized} (check spelling or use Add folder)"
            ));
            return false;
        }
        let display = path.display().to_string();
        self.folder_input_error = None;
        if !self.folders.iter().any(|existing| existing == &display) {
            self.folders.push(display);
        }
        true
    }

    fn pick_folder(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.add_folder_path(dir.display().to_string());
        }
    }

    fn start_scan(&mut self) {
        if self.folders.is_empty() {
            self.banner = Some(ActionBanner {
                kind: BannerKind::Error,
                title: "No folders selected".into(),
                detail: "Add at least one folder or drag one into the window before scanning."
                    .into(),
                undo_manifest: None,
            });
            return;
        }
        if self.scanning || self.quarantining {
            return;
        }
        self.banner = None;
        self.preview = None;
        self.folder_input_error = None;
        self.scanning = true;
        self.scan_started_at = Some(Instant::now());
        if self.tab == Tab::History {
            self.tab = Tab::Duplicates;
        }
        self.records.clear();
        self.exact_groups.clear();
        self.similar_groups.clear();
        self.expanded_groups.clear();
        self.excluded_groups.clear();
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

    fn cancel_scan(&self) {
        if let Some(progress) = &self.progress {
            progress
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn rebuild_groups(&mut self) {
        self.exact_groups = grouping::find_exact_groups(&self.records, self.include_empty);
        let mut cfg = self.config.clone();
        cfg.dhash_threshold = self.dhash_threshold;
        cfg.phash_threshold = self.phash_threshold;
        self.similar_groups = similar::find_similar_groups(&self.records, &cfg);
        self.expanded_groups.clear();
        self.excluded_groups.clear();
        if let Some(first) = self.exact_groups.first() {
            self.expanded_groups.insert((0, first.id));
        }
        if let Some(first) = self.similar_groups.first() {
            self.expanded_groups.insert((1, first.id));
        }
    }

    fn refresh_history(&mut self) {
        self.history = load_manifest_history(&self.config.manifest_root);
    }

    fn selected_non_keepers(
        &self,
        single_group: Option<(u8, u32)>,
    ) -> Vec<(PathBuf, String, u64, f64, u32)> {
        let active_tab = match single_group {
            Some((0, _)) => Tab::Duplicates,
            Some((1, _)) => Tab::Similar,
            _ => self.tab,
        };
        match active_tab {
            Tab::Duplicates => {
                let mut out = Vec::new();
                for g in &self.exact_groups {
                    if let Some((_, target_id)) = single_group {
                        if g.id != target_id {
                            continue;
                        }
                    } else if self.excluded_groups.contains(&(0, g.id)) {
                        continue;
                    }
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
                    if let Some((_, target_id)) = single_group {
                        if g.id != target_id {
                            continue;
                        }
                    } else if self.excluded_groups.contains(&(1, g.id)) {
                        continue;
                    }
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
            Tab::History => Vec::new(),
        }
    }

    fn active_reclaim_stats(&self) -> (usize, usize, u64) {
        match self.tab {
            Tab::Duplicates => {
                let mut included_groups = 0usize;
                let mut files = 0usize;
                let mut bytes = 0u64;
                for g in &self.exact_groups {
                    if !self.excluded_groups.contains(&(0, g.id)) {
                        included_groups += 1;
                        files += g.files.len().saturating_sub(1);
                        bytes = bytes.saturating_add(g.reclaimable_bytes);
                    }
                }
                (included_groups, files, bytes)
            }
            Tab::Similar => {
                let mut included_groups = 0usize;
                let mut files = 0usize;
                let mut bytes = 0u64;
                for g in &self.similar_groups {
                    if !self.excluded_groups.contains(&(1, g.id)) {
                        included_groups += 1;
                        for (idx, f) in g.files.iter().enumerate() {
                            if idx != g.keeper_index {
                                files += 1;
                                bytes = bytes.saturating_add(f.size);
                            }
                        }
                    }
                }
                (included_groups, files, bytes)
            }
            Tab::History => (0, 0, 0),
        }
    }

    fn quarantine_files(&mut self, single_group: Option<(u8, u32)>) {
        if self.scanning || self.quarantining {
            return;
        }
        let selected_files = self.selected_non_keepers(single_group);
        if selected_files.is_empty() {
            self.banner = Some(ActionBanner {
                kind: BannerKind::Info,
                title: "Nothing selected to quarantine".into(),
                detail: "Check at least one duplicate group before running quarantine.".into(),
                undo_manifest: None,
            });
            return;
        }
        self.quarantining = true;
        self.banner = None;
        self.preview = None;
        self.status_line = format!(
            "Verifying and quarantining {} files...",
            selected_files.len()
        );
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
            let reclaimed_bytes: u64 = actions
                .iter()
                .filter(|a| a.status == MoveStatus::Success)
                .map(|a| a.size)
                .sum();
            let manifest = if moved > 0 {
                manifests::create_manifest(&actions, None)
                    .ok()
                    .map(|p| p.display().to_string())
            } else {
                None
            };
            let _ = tx.send(WorkerMsg::QuarantineDone {
                moved,
                refused,
                reclaimed_bytes,
                manifest,
            });
        });
    }

    fn restore_manifest_path(&mut self, path: &Path) {
        if self.scanning || self.quarantining {
            return;
        }
        match manifests::restore_from_manifest(path, false, &self.config) {
            Ok(action) => {
                let title = if action.files_restored > 0 {
                    format!(
                        "Restored {} {}",
                        action.files_restored,
                        plural(action.files_restored as usize, "file", "files")
                    )
                } else if action.conflicts_detected > 0 {
                    "Original paths already occupied (no files overwritten)".into()
                } else {
                    "Batch already restored".into()
                };
                let detail = format!(
                    "{} conflicts kept untouched, {} failed - {}",
                    action.conflicts_detected,
                    action.files_failed,
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("manifest")
                );
                self.status_line = format!("{title}. {detail}");
                self.banner = Some(ActionBanner {
                    kind: if action.files_failed > 0 {
                        BannerKind::Error
                    } else {
                        BannerKind::Success
                    },
                    title,
                    detail,
                    undo_manifest: None,
                });
                self.refresh_history();
            }
            Err(e) => {
                self.banner = Some(ActionBanner {
                    kind: BannerKind::Error,
                    title: "Restore failed".into(),
                    detail: format!("{e}"),
                    undo_manifest: None,
                });
            }
        }
    }

    fn restore_latest_manifest(&mut self) {
        self.refresh_history();
        if let Some(latest) = self.history.first().map(|m| m.path.clone()) {
            self.restore_manifest_path(&latest);
        } else {
            self.banner = Some(ActionBanner {
                kind: BannerKind::Info,
                title: "No quarantine batches yet".into(),
                detail: "Quarantined files are logged here automatically for one-click restore."
                    .into(),
                undo_manifest: None,
            });
        }
    }

    fn request_image(&mut self, path: &str, max_dim: u32) -> Option<egui::TextureHandle> {
        if !safedupes_core::scanner::is_image_path(path) {
            return None;
        }
        let cache_key = format!("{max_dim}:{path}");
        match self.images.get(&cache_key) {
            Some(ImageState::Ready(handle)) => Some(handle.clone()),
            Some(ImageState::Loading) | Some(ImageState::Failed) => None,
            None => {
                self.images.insert(cache_key.clone(), ImageState::Loading);
                let _ = self.img_req_tx.send(ImageDecodeRequest {
                    cache_key,
                    path: path.to_owned(),
                    max_dim,
                });
                None
            }
        }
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

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let (esc, ctrl_o, ctrl_enter, f5, ctrl_f, ctrl_z) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(egui::Key::Escape),
                cmd && i.key_pressed(egui::Key::O),
                cmd && i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::F5),
                cmd && i.key_pressed(egui::Key::F),
                cmd && i.key_pressed(egui::Key::Z),
            )
        });

        if esc {
            if self.preview.is_some() {
                self.preview = None;
            } else if self.scanning {
                self.cancel_scan();
            } else if !self.search_query.is_empty() {
                self.search_query.clear();
            }
        }
        if ctrl_o && !self.scanning && !self.quarantining {
            self.pick_folder();
        }
        if (ctrl_enter || f5) && !self.folders.is_empty() && !self.scanning && !self.quarantining {
            self.start_scan();
        }
        if ctrl_f && self.summary.is_some() && self.tab != Tab::History {
            self.focus_search_requested = true;
        }
        if ctrl_z && !self.scanning && !self.quarantining && !ctx.wants_keyboard_input() {
            if let Some(path) = self.banner.as_ref().and_then(|b| b.undo_manifest.clone()) {
                self.restore_manifest_path(&path);
            } else if !self.history.is_empty() {
                self.restore_latest_manifest();
            }
        }
    }

    fn ui_topbar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .inner_margin(Margin::symmetric(16, 10));

        egui::TopBottomPanel::top("topbar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(mark) = &self.brand_mark {
                        ui.add(egui::Image::new((mark.id(), Vec2::new(24.0, 24.0))));
                    }
                    ui.label(RichText::new("SafeDupes").size(17.5).strong().color(p.text));
                    ui.label(RichText::new(APP_VERSION).small().color(p.text_muted));

                    ui.add_space(14.0);

                    // Clean segmented navigation (Hick's Law: 3 clear top-level views).
                    egui::Frame::new()
                        .fill(p.surface_subtle)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let dup_label = if self.exact_groups.is_empty() {
                                    "Duplicates".to_owned()
                                } else {
                                    format!("Duplicates ({})", self.exact_groups.len())
                                };
                                let sim_label = if self.similar_groups.is_empty() {
                                    "Similar photos".to_owned()
                                } else {
                                    format!("Similar photos ({})", self.similar_groups.len())
                                };
                                let hist_label = if self.history.is_empty() {
                                    "History".to_owned()
                                } else {
                                    format!("History ({})", self.history.len())
                                };
                                self.ui_segment(ui, Tab::Duplicates, &dup_label);
                                self.ui_segment(ui, Tab::Similar, &sim_label);
                                self.ui_segment(ui, Tab::History, &hist_label);
                            });
                        });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Single top-bar action: Cancel during scan, otherwise Scan folders.
                        // Keep Signal Orange strictly scarce: top-bar Scan is only orange once
                        // results exist (to re-scan) or if empty state isn't already showing a big CTA.
                        if self.scanning {
                            if ui
                                .add(theme::danger_button("Cancel scan", &p))
                                .on_hover_text("Stop the active scan (Esc)")
                                .clicked()
                            {
                                self.cancel_scan();
                            }
                        } else {
                            let can_scan = !self.folders.is_empty() && !self.quarantining;
                            let show_primary_here = can_scan && self.summary.is_some();
                            let resp = if show_primary_here {
                                theme::primary_action(ui, "Rescan", true, 0.0, 32.0, &p)
                            } else {
                                ui.add_enabled(
                                    can_scan,
                                    theme::secondary_button(
                                        if self.summary.is_some() {
                                            "Rescan"
                                        } else {
                                            "Scan folders"
                                        },
                                        &p,
                                    ),
                                )
                            };
                            if resp
                                .on_hover_text("Scan selected folders locally (Ctrl+Enter)")
                                .clicked()
                            {
                                self.start_scan();
                            }
                        }

                        // Theme toggle with crisp vector sun/moon icon.
                        let (theme_icon, theme_tip) = match self.theme_mode {
                            ThemeMode::Dark => (Icon::Sun, "Switch to Warm Paper light theme"),
                            ThemeMode::Light => (Icon::Moon, "Switch to Forest Ink dark theme"),
                        };
                        if icons::icon_button(
                            ui,
                            theme_icon,
                            16.0,
                            p.text_muted,
                            p.card_hover,
                            theme_tip,
                        )
                        .clicked()
                        {
                            self.toggle_theme(ctx);
                        }
                    });
                });
            });
    }

    fn ui_segment(&mut self, ui: &mut egui::Ui, target: Tab, label: &str) {
        let p = self.palette;
        let active = self.tab == target;
        let (fill, stroke, text_color) = if active {
            (p.card, Stroke::new(1.0_f32, p.border), p.text)
        } else {
            (Color32::TRANSPARENT, Stroke::NONE, p.text_muted)
        };
        let btn = egui::Button::new(RichText::new(label).size(13.0).strong().color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(0.0, 26.0));
        if ui.add(btn).clicked() {
            self.tab = target;
            if target == Tab::History {
                self.refresh_history();
            }
        }
    }

    fn ui_sidebar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .outer_margin(Margin::ZERO)
            .inner_margin(Margin::same(16));

        let side_resp = egui::SidePanel::left("controls")
            .resizable(false)
            .exact_width(288.0)
            .show_separator_line(false)
            .frame(frame)
            .show(ctx, |ui| {
                let busy = self.scanning || self.quarantining;

                // Section 1: Folders
                ui.horizontal(|ui| {
                    icons::inline(ui, Icon::Folder, 15.0, p.info);
                    ui.label(RichText::new("Folders").size(15.0).strong().color(p.text));
                    if !self.folders.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(
                                        RichText::new("Clear all").small().color(p.text_muted),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.folders.clear();
                                self.folder_input_error = None;
                            }
                        });
                    }
                });
                ui.add_space(6.0);

                if ui
                    .add_enabled_ui(!busy, |ui| {
                        ui.add_sized(
                            Vec2::new(ui.available_width(), 34.0),
                            theme::secondary_button("Add folder...", &p),
                        )
                    })
                    .inner
                    .on_hover_text("Choose a folder from your file manager (Ctrl+O)")
                    .clicked()
                {
                    self.pick_folder();
                }

                ui.add_space(6.0);
                let mut submit_manual = false;
                ui.horizontal(|ui| {
                    let resp = ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut self.manual_folder_input)
                            .hint_text("Paste path (supports ~)")
                            .desired_width((ui.available_width() - 34.0).max(120.0)),
                    );
                    if resp.changed() {
                        self.folder_input_error = None;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit_manual = true;
                    }
                    if icons::icon_button(
                        ui,
                        Icon::Plus,
                        15.0,
                        p.text,
                        p.card_hover,
                        "Add typed folder path",
                    )
                    .clicked()
                        && !busy
                    {
                        submit_manual = true;
                    }
                });
                if submit_manual {
                    let path = self.manual_folder_input.clone();
                    if self.add_folder_path(path) {
                        self.manual_folder_input.clear();
                    }
                }
                if let Some(err) = &self.folder_input_error {
                    ui.add_space(2.0);
                    ui.label(RichText::new(err).small().color(p.danger));
                }

                // Quick-add chips for existing OS folders not yet in the list.
                let available_quick: Vec<(String, String)> = self
                    .quick_folders
                    .iter()
                    .filter(|(_, path)| !self.folders.iter().any(|f| f == path))
                    .cloned()
                    .collect();
                if !available_quick.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (name, path) in available_quick {
                            if ui
                                .add_enabled(
                                    !busy,
                                    theme::chip_button(&format!("+ {name}"), false, &p),
                                )
                                .on_hover_text(&path)
                                .clicked()
                            {
                                self.add_folder_path(path);
                            }
                        }
                    });
                }

                ui.add_space(8.0);
                if self.folders.is_empty() {
                    egui::Frame::new()
                        .fill(p.surface_subtle)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Drop folders anywhere or click Add folder above.")
                                    .small()
                                    .color(p.text_muted),
                            );
                        });
                } else {
                    let mut remove_idx: Option<usize> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("folder_list")
                        .max_height(164.0)
                        .show(ui, |ui| {
                            for (i, folder) in self.folders.iter().enumerate() {
                                let short = shorten_home(folder);
                                egui::Frame::new()
                                    .fill(p.input_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&short).small().color(p.text),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(folder);
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if !busy
                                                        && icons::icon_button(
                                                            ui,
                                                            Icon::Close,
                                                            12.0,
                                                            p.text_muted,
                                                            p.card_hover,
                                                            "Remove folder",
                                                        )
                                                        .clicked()
                                                    {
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
                ui.add_space(8.0);

                // Section 2: Progressive disclosure for similarity & scan options.
                let opt_header = ui.horizontal(|ui| {
                    let chev = if self.show_options {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    icons::inline(ui, chev, 13.0, p.text_muted);
                    icons::inline(ui, Icon::Sliders, 14.0, p.text_muted);
                    let resp = ui.add(
                        egui::Label::new(
                            RichText::new("Scan options")
                                .size(14.0)
                                .strong()
                                .color(p.text),
                        )
                        .sense(egui::Sense::click()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "d{} / p{}",
                                self.dhash_threshold, self.phash_threshold
                            ))
                            .small()
                            .monospace()
                            .color(p.text_muted),
                        );
                    });
                    resp.clicked()
                });
                if opt_header.inner {
                    self.show_options = !self.show_options;
                }

                if self.show_options {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Slider::new(&mut self.dhash_threshold, 0..=24)
                            .text("dHash")
                            .clamping(egui::SliderClamping::Always),
                    )
                    .on_hover_text("Gradient perceptual hash distance (0 = strict, 24 = loose)");
                    ui.add(
                        egui::Slider::new(&mut self.phash_threshold, 0..=24)
                            .text("pHash")
                            .clamping(egui::SliderClamping::Always),
                    )
                    .on_hover_text("DCT perceptual hash distance (0 = strict, 24 = loose)");
                    ui.checkbox(&mut self.include_empty, "Include 0-byte empty files");
                    if !self.records.is_empty() {
                        ui.add_space(4.0);
                        if ui
                            .add_enabled(
                                !busy,
                                theme::secondary_button("Apply to results", &p)
                                    .min_size(Vec2::new(ui.available_width(), 30.0)),
                            )
                            .clicked()
                        {
                            self.rebuild_groups();
                        }
                    }
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                // Section 3: Quarantine action (only orange when reviewed non-keepers are ready).
                let (included_groups, non_keepers, reclaim_bytes) = self.active_reclaim_stats();
                ui.label(RichText::new("Quarantine").size(15.0).strong().color(p.text));
                ui.add_space(4.0);

                if self.quarantining {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Moving verified files...").color(p.text));
                    });
                } else {
                    let action_label = if non_keepers > 0 {
                        format!(
                            "Quarantine {} {} ({})",
                            non_keepers,
                            plural(non_keepers, "file", "files"),
                            human_bytes(reclaim_bytes)
                        )
                    } else {
                        "Quarantine selected".into()
                    };
                    let can_quarantine = !busy && non_keepers > 0 && self.tab != Tab::History;
                    if theme::primary_action(
                        ui,
                        &action_label,
                        can_quarantine,
                        ui.available_width(),
                        36.0,
                        &p,
                    )
                    .clicked()
                    {
                        self.quarantine_files(None);
                    }
                    if non_keepers > 0 && self.tab != Tab::History {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "Across {} selected {}. Keepers stay untouched.",
                                included_groups,
                                plural(included_groups, "group", "groups")
                            ))
                            .small()
                            .color(p.text_muted),
                        );
                    }
                }

                // Calm safety guarantee card right beneath Quarantine (Gestalt proximity).
                ui.add_space(12.0);
                egui::Frame::new()
                    .fill(p.keep_soft)
                    .stroke(Stroke::new(1.0_f32, p.keep.linear_multiply(0.45)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icons::inline(ui, Icon::ShieldCheck, 15.0, p.keep);
                            ui.label(
                                RichText::new("Reversible quarantine")
                                    .small()
                                    .strong()
                                    .color(p.keep),
                            );
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(
                                "Files are re-verified before moving and logged in an atomic manifest. Nothing is permanently deleted.",
                            )
                            .small()
                            .color(p.text_muted),
                        );
                    });
            });
        let rect = side_resp.response.rect;
        ctx.layer_painter(egui::LayerId::background()).vline(
            rect.right() - 0.5_f32,
            rect.y_range(),
            Stroke::new(1.0_f32, p.border_subtle),
        );
    }

    fn ui_statusbar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .inner_margin(Margin::symmetric(16, 7));

        egui::TopBottomPanel::bottom("statusbar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = if self.scanning || self.quarantining {
                        p.accent
                    } else {
                        p.keep
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(rect.center(), 3.5_f32, dot_color);

                    if self.scanning {
                        if let Some(progress) = &self.progress {
                            let snap = progress.snapshot();
                            ui.label(
                                RichText::new(format!(
                                    "Scanning {}  |  {} seen, {} hashed, {}",
                                    shorten_home(&snap.current_root),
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

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("100% offline  |  Ctrl+O Folder  |  Ctrl+Enter Scan")
                                .small()
                                .color(p.text_muted),
                        );
                    });
                });
            });
    }

    fn ui_action_banner(&mut self, ui: &mut egui::Ui) {
        let Some(banner) = self.banner.as_ref() else {
            return;
        };
        let p = self.palette;
        let (fg, bg, icon) = match banner.kind {
            BannerKind::Success => (p.keep, p.keep_soft, Icon::ShieldCheck),
            BannerKind::Info => (p.info, p.info_soft, Icon::Alert),
            BannerKind::Error => (p.danger, p.danger_soft, Icon::Alert),
        };
        let title = banner.title.clone();
        let detail = banner.detail.clone();
        let undo_path = banner.undo_manifest.clone();

        let mut dismiss = false;
        let mut do_undo: Option<PathBuf> = None;

        egui::Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.55)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    icons::inline(ui, icon, 18.0, fg);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(&title).strong().color(p.text));
                        ui.label(RichText::new(&detail).small().color(p.text_muted));
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(
                            ui,
                            Icon::Close,
                            14.0,
                            p.text_muted,
                            p.card_hover,
                            "Dismiss",
                        )
                        .clicked()
                        {
                            dismiss = true;
                        }
                        if let Some(ref path) = undo_path {
                            let undo_btn = egui::Button::new(
                                RichText::new("Undo (Restore)").strong().color(p.text),
                            )
                            .fill(p.card)
                            .stroke(Stroke::new(1.0_f32, fg))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(0.0, 30.0));
                            if ui
                                .add(undo_btn)
                                .on_hover_text("Restore every file moved in this batch (Ctrl+Z)")
                                .clicked()
                            {
                                do_undo = Some(path.clone());
                            }
                        }
                    });
                });
            });
        ui.add_space(12.0);

        if let Some(path) = do_undo {
            self.restore_manifest_path(&path);
        } else if dismiss {
            self.banner = None;
        }
    }

    fn ui_empty_state(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let has_folders = !self.folders.is_empty();

        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.14).max(20.0));
            if let Some(mark) = &self.brand_mark {
                ui.add(egui::Image::new((mark.id(), Vec2::new(54.0, 54.0))));
                ui.add_space(14.0);
            }
            ui.label(
                RichText::new("Find duplicates without risking a single file")
                    .size(24.0)
                    .strong()
                    .color(p.text),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Scan locally with BLAKE3 and perceptual hashing. Review Smart Select keepers before anything moves.",
                )
                .size(14.5)
                .color(p.text_muted),
            );
            ui.add_space(22.0);

            // Single unmistakable focal CTA (Hick's Law + Fitts's Law).
            if !has_folders {
                if theme::primary_action(ui, "Choose a folder to scan", true, 220.0, 40.0, &p)
                    .clicked()
                {
                    self.pick_folder();
                }
                ui.add_space(10.0);
                ui.label(
                    RichText::new("or drag and drop folders anywhere into this window")
                        .small()
                        .color(p.text_muted),
                );
            } else {
                let scan_label = format!(
                    "Scan {} {}",
                    self.folders.len(),
                    plural(self.folders.len(), "folder", "folders")
                );
                if theme::primary_action(ui, &scan_label, true, 220.0, 40.0, &p).clicked() {
                    self.start_scan();
                }
                ui.add_space(10.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Add another folder...").small().color(p.info),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    self.pick_folder();
                }
            }

            ui.add_space(32.0);

            // Goal Gradient progress rail, mathematically centered at any window width.
            let rail_w = 576.0_f32.min((ui.available_width() - 32.0).max(320.0));
            let side_pad = ((ui.available_width() - rail_w) * 0.5).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(20, 14))
                    .show(ui, |ui| {
                        ui.set_width((rail_w - 40.0).max(280.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            self.ui_goal_step(
                                ui,
                                has_folders,
                                !has_folders,
                                "Add folders",
                                "Pick, paste, or drop",
                            );
                            icons::inline(ui, Icon::ChevronRight, 13.0, p.border);
                            self.ui_goal_step(
                                ui,
                                false,
                                has_folders,
                                "Review keepers",
                                "Smart Select + override",
                            );
                            icons::inline(ui, Icon::ChevronRight, 13.0, p.border);
                            self.ui_goal_step(
                                ui,
                                false,
                                false,
                                "Quarantine safely",
                                "Manifest + 1-click undo",
                            );
                        });
                    });
            });
        });
    }

    fn ui_goal_step(&self, ui: &mut egui::Ui, done: bool, current: bool, title: &str, sub: &str) {
        let p = self.palette;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
            let painter = ui.painter();
            if done {
                painter.circle_filled(rect.center(), 9.0_f32, p.keep_soft);
                painter.circle_stroke(rect.center(), 9.0_f32, Stroke::new(1.2_f32, p.keep));
                icons::paint(painter, rect.shrink(3.0), Icon::Check, p.keep);
            } else if current {
                painter.circle_filled(rect.center(), 9.0_f32, p.accent_soft);
                painter.circle_stroke(rect.center(), 9.0_f32, Stroke::new(1.5_f32, p.accent));
                painter.circle_filled(rect.center(), 3.0_f32, p.accent);
            } else {
                painter.circle_stroke(rect.center(), 9.0_f32, Stroke::new(1.2_f32, p.border));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let title_color = if done || current {
                    p.text
                } else {
                    p.text_muted
                };
                ui.label(RichText::new(title).small().strong().color(title_color));
                ui.label(RichText::new(sub).small().color(p.text_muted));
            });
        });
    }

    fn ui_scanning_state(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.add_space((ui.available_height() * 0.20).max(32.0));
        let card_w = 500.0_f32.min((ui.available_width() - 32.0).max(320.0));
        let side_pad = ((ui.available_width() - card_w) * 0.5).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side_pad);
            theme::card_frame(&p).show(ui, |ui| {
                ui.set_width((card_w - 28.0).max(280.0));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Scanning folders locally...")
                            .size(17.0)
                            .strong()
                            .color(p.text),
                    );
                    if let Some(started) = self.scan_started_at {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{:.1}s", started.elapsed().as_secs_f32()))
                                    .monospace()
                                    .small()
                                    .color(p.text_muted),
                            );
                        });
                    }
                });
                ui.add_space(12.0);
                if let Some(progress) = &self.progress {
                    let snap = progress.snapshot();
                    let frac = if snap.files_seen > 0 {
                        (snap.files_hashed as f32 / snap.files_seen as f32).clamp(0.06, 1.0)
                    } else {
                        0.06
                    };
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .fill(p.accent)
                            .animate(true)
                            .desired_height(8.0),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} files seen  |  {} hashed  |  {}",
                                snap.files_seen,
                                snap.files_hashed,
                                human_bytes(snap.bytes_seen)
                            ))
                            .monospace()
                            .small()
                            .color(p.text),
                        );
                    });
                    if !snap.current_root.is_empty() {
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(shorten_home(&snap.current_root))
                                    .small()
                                    .color(p.text_muted),
                            )
                            .truncate(),
                        );
                    }
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::danger_button("Cancel scan", &p)).clicked() {
                        self.cancel_scan();
                    }
                    ui.label(
                        RichText::new("Read-only scan - no files are touched.")
                            .small()
                            .color(p.text_muted),
                    );
                });
            });
        });
    }

    fn ui_results(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let (_included_groups, non_keepers, reclaim_bytes) = self.active_reclaim_stats();
        let total_groups = match self.tab {
            Tab::Duplicates => self.exact_groups.len(),
            Tab::Similar => self.similar_groups.len(),
            Tab::History => 0,
        };

        // Compact Operate-mode KPI & Filter bar (one crisp band, zero nested cards).
        egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(s) = &self.summary {
                        ui.label(
                            RichText::new(format!(
                                "{} {} ({}) in {} ms",
                                s.files_scanned,
                                plural(s.files_scanned as usize, "file", "files"),
                                human_bytes(s.total_bytes),
                                s.duration_ms
                            ))
                            .strong()
                            .color(p.text),
                        );
                        ui.separator();
                    }
                    let summary_text = if non_keepers > 0 {
                        format!(
                            "{} {} reclaimable ({} {})",
                            human_bytes(reclaim_bytes),
                            "selected",
                            non_keepers,
                            plural(non_keepers, "file", "files")
                        )
                    } else {
                        format!("{total_groups} groups reviewed")
                    };
                    ui.label(RichText::new(summary_text).color(if non_keepers > 0 {
                        p.accent
                    } else {
                        p.text_muted
                    }));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Expand / Collapse
                        if ui.add(theme::chip_button("Collapse", false, &p)).clicked() {
                            self.expanded_groups.clear();
                        }
                        if ui.add(theme::chip_button("Expand", false, &p)).clicked() {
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
                                Tab::History => {}
                            }
                        }

                        // Select all / None
                        let tab_key: u8 = if self.tab == Tab::Duplicates { 0 } else { 1 };
                        let all_selected =
                            self.excluded_groups.iter().all(|(tk, _)| *tk != tab_key);
                        if ui
                            .add(theme::chip_button(
                                if all_selected {
                                    "Skip all"
                                } else {
                                    "Select all"
                                },
                                false,
                                &p,
                            ))
                            .clicked()
                        {
                            if all_selected {
                                match self.tab {
                                    Tab::Duplicates => {
                                        for g in &self.exact_groups {
                                            self.excluded_groups.insert((0, g.id));
                                        }
                                    }
                                    Tab::Similar => {
                                        for g in &self.similar_groups {
                                            self.excluded_groups.insert((1, g.id));
                                        }
                                    }
                                    Tab::History => {}
                                }
                            } else {
                                self.excluded_groups.retain(|(tk, _)| *tk != tab_key);
                            }
                        }

                        ui.separator();

                        // Sort pills
                        for (order, label) in [
                            (SortOrder::NameAsc, "Name"),
                            (SortOrder::CopiesDesc, "Copies"),
                            (SortOrder::ReclaimDesc, "Savings"),
                        ] {
                            if ui
                                .add(theme::chip_button(label, self.sort_order == order, &p))
                                .clicked()
                            {
                                self.sort_order = order;
                            }
                        }

                        // Search box with inline clear button
                        if !self.search_query.is_empty()
                            && icons::icon_button(
                                ui,
                                Icon::Close,
                                12.0,
                                p.text_muted,
                                p.card_hover,
                                "Clear search (Esc)",
                            )
                            .clicked()
                        {
                            self.search_query.clear();
                        }
                        let search_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.search_query)
                                .hint_text("Filter path or filename (Ctrl+F)")
                                .desired_width(210.0),
                        );
                        if self.focus_search_requested {
                            search_resp.request_focus();
                            self.focus_search_requested = false;
                        }
                        icons::inline(ui, Icon::Search, 14.0, p.text_muted);
                    });
                });
            });

        ui.add_space(10.0);

        if total_groups == 0 {
            ui.vertical_centered(|ui| {
                ui.add_space(48.0);
                icons::inline(ui, Icon::ShieldCheck, 32.0, p.keep);
                ui.add_space(10.0);
                ui.label(
                    RichText::new(match self.tab {
                        Tab::Duplicates => "No exact duplicates found",
                        Tab::Similar => "No visually similar image groups found",
                        Tab::History => "",
                    })
                    .size(17.0)
                    .strong()
                    .color(p.text),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(match self.tab {
                        Tab::Duplicates => {
                            "Every file in the scanned folders is unique. Try adding another folder or checking Similar photos."
                        }
                        Tab::Similar => {
                            "Open Scan options in the sidebar to raise dHash/pHash thresholds if you want looser photo matching."
                        }
                        Tab::History => "",
                    })
                    .small()
                    .color(p.text_muted),
                );
            });
            return;
        }

        let needle = self.search_query.trim().to_lowercase();
        let tab_key: u8 = if self.tab == Tab::Duplicates { 0 } else { 1 };
        let mut keeper_override: Option<(usize, usize)> = None;
        let mut quarantine_single: Option<(u8, u32)> = None;

        // Build sorted index list without cloning entire group vectors up front.
        let visible_indices: Vec<usize> = match self.tab {
            Tab::Duplicates => {
                let mut idxs: Vec<usize> = (0..self.exact_groups.len())
                    .filter(|&gi| {
                        needle.is_empty()
                            || self.exact_groups[gi]
                                .files
                                .iter()
                                .any(|f| f.path.to_lowercase().contains(&needle))
                    })
                    .collect();
                idxs.sort_by(|&a, &b| match self.sort_order {
                    SortOrder::ReclaimDesc => self.exact_groups[b]
                        .reclaimable_bytes
                        .cmp(&self.exact_groups[a].reclaimable_bytes),
                    SortOrder::CopiesDesc => self.exact_groups[b]
                        .files
                        .len()
                        .cmp(&self.exact_groups[a].files.len()),
                    SortOrder::NameAsc => {
                        let na = self.exact_groups[a]
                            .files
                            .first()
                            .map(|f| f.filename().to_lowercase())
                            .unwrap_or_default();
                        let nb = self.exact_groups[b]
                            .files
                            .first()
                            .map(|f| f.filename().to_lowercase())
                            .unwrap_or_default();
                        na.cmp(&nb)
                    }
                });
                idxs
            }
            Tab::Similar => {
                let mut idxs: Vec<usize> = (0..self.similar_groups.len())
                    .filter(|&gi| {
                        needle.is_empty()
                            || self.similar_groups[gi]
                                .files
                                .iter()
                                .any(|f| f.path.to_lowercase().contains(&needle))
                    })
                    .collect();
                idxs.sort_by(|&a, &b| match self.sort_order {
                    SortOrder::ReclaimDesc => {
                        let ba: u64 = self.similar_groups[a].files.iter().map(|f| f.size).sum();
                        let bb: u64 = self.similar_groups[b].files.iter().map(|f| f.size).sum();
                        bb.cmp(&ba)
                    }
                    SortOrder::CopiesDesc => self.similar_groups[b]
                        .files
                        .len()
                        .cmp(&self.similar_groups[a].files.len()),
                    SortOrder::NameAsc => {
                        let na = self.similar_groups[a]
                            .files
                            .first()
                            .map(|f| f.filename().to_lowercase())
                            .unwrap_or_default();
                        let nb = self.similar_groups[b]
                            .files
                            .first()
                            .map(|f| f.filename().to_lowercase())
                            .unwrap_or_default();
                        na.cmp(&nb)
                    }
                });
                idxs
            }
            Tab::History => Vec::new(),
        };

        // Explicit empty-filter recovery state (never show a blank void).
        if visible_indices.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(44.0);
                icons::inline(ui, Icon::Search, 28.0, p.text_muted);
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("No groups match \"{}\"", self.search_query.trim()))
                        .size(16.0)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(8.0);
                if ui
                    .add(theme::secondary_button("Clear filter", &p))
                    .clicked()
                {
                    self.search_query.clear();
                }
            });
            return;
        }

        if !needle.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Showing {} of {} {}",
                    visible_indices.len(),
                    total_groups,
                    plural(total_groups, "group", "groups")
                ))
                .small()
                .color(p.text_muted),
            );
            ui.add_space(4.0);
        }

        egui::ScrollArea::vertical()
            .id_salt(("results_scroll", tab_key))
            .show(ui, |ui| {
                for gi in visible_indices {
                    match self.tab {
                        Tab::Duplicates => {
                            let gid = self.exact_groups[gi].id;
                            let file_count = self.exact_groups[gi].files.len();
                            let size = self.exact_groups[gi].size;
                            let reclaim = self.exact_groups[gi].reclaimable_bytes;
                            let total_bytes = size.saturating_mul(file_count as u64).max(1);
                            let kept_ratio = size as f32 / total_bytes as f32;
                            let reason = self.exact_groups[gi].keeper_reason.clone();
                            let keeper_idx = self.exact_groups[gi].keeper_index;
                            let files = self.exact_groups[gi].files.clone();
                            let lead_name = files
                                .get(keeper_idx)
                                .or_else(|| files.first())
                                .map(|f| f.filename().to_owned())
                                .unwrap_or_else(|| format!("Group #{gid}"));
                            let subtitle = format!("{file_count} copies of {}", human_bytes(size));
                            let badge_text = format!("Reclaim {}", human_bytes(reclaim));

                            let (override_idx, run_one) = self.ui_group_card(
                                ui,
                                gi,
                                (tab_key, gid),
                                &lead_name,
                                &subtitle,
                                &badge_text,
                                kept_ratio,
                                &reason,
                                keeper_idx,
                                &files,
                            );
                            if let Some(new_k) = override_idx {
                                keeper_override = Some((gi, new_k));
                            }
                            if run_one {
                                quarantine_single = Some((tab_key, gid));
                            }
                        }
                        Tab::Similar => {
                            let gid = self.similar_groups[gi].id;
                            let file_count = self.similar_groups[gi].files.len();
                            let sim_pct = self.similar_groups[gi].similarity * 100.0;
                            let reason = self.similar_groups[gi].keeper_reason.clone();
                            let keeper_idx = self.similar_groups[gi].keeper_index;
                            let files = self.similar_groups[gi].files.clone();
                            let total_bytes: u64 = files.iter().map(|f| f.size).sum::<u64>().max(1);
                            let kept_bytes = files.get(keeper_idx).map(|f| f.size).unwrap_or(0);
                            let kept_ratio = kept_bytes as f32 / total_bytes as f32;
                            let lead_name = files
                                .get(keeper_idx)
                                .or_else(|| files.first())
                                .map(|f| f.filename().to_owned())
                                .unwrap_or_else(|| format!("Similar #{gid}"));
                            let subtitle = format!("{file_count} visually similar images");
                            let badge_text = format!("{sim_pct:.0}% alike");

                            let (override_idx, run_one) = self.ui_group_card(
                                ui,
                                gi,
                                (tab_key, gid),
                                &lead_name,
                                &subtitle,
                                &badge_text,
                                kept_ratio,
                                &reason,
                                keeper_idx,
                                &files,
                            );
                            if let Some(new_k) = override_idx {
                                keeper_override = Some((gi, new_k));
                            }
                            if run_one {
                                quarantine_single = Some((tab_key, gid));
                            }
                        }
                        Tab::History => {}
                    }
                    ui.add_space(8.0);
                }
            });

        if let Some((gi, new_keeper)) = keeper_override {
            self.set_keeper(self.tab, gi, new_keeper);
        }
        if let Some(single) = quarantine_single {
            self.quarantine_files(Some(single));
        }
    }

    fn set_keeper(&mut self, tab: Tab, group_index: usize, new_keeper: usize) {
        match tab {
            Tab::Duplicates => {
                if let Some(g) = self.exact_groups.get_mut(group_index) {
                    if new_keeper < g.files.len() {
                        g.keeper_index = new_keeper;
                        g.keeper_reason = "Manual keeper selection".into();
                    }
                }
            }
            Tab::Similar => {
                if let Some(g) = self.similar_groups.get_mut(group_index) {
                    if new_keeper < g.files.len() {
                        g.keeper_index = new_keeper;
                        g.keeper_reason = "Manual keeper selection".into();
                    }
                }
            }
            Tab::History => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ui_group_card(
        &mut self,
        ui: &mut egui::Ui,
        group_index: usize,
        key: (u8, u32),
        lead_name: &str,
        subtitle: &str,
        badge_text: &str,
        kept_ratio: f32,
        reason: &str,
        keeper_idx: usize,
        files: &[FileRecord],
    ) -> (Option<usize>, bool) {
        let p = self.palette;
        let mut new_keeper: Option<usize> = None;
        let mut quarantine_this_group = false;
        let is_open = self.expanded_groups.contains(&key);
        let mut included = !self.excluded_groups.contains(&key);

        let card_stroke = if included {
            Stroke::new(1.0_f32, p.border)
        } else {
            Stroke::new(1.0_f32, p.border_subtle)
        };

        egui::Frame::new()
            .fill(if included { p.card } else { p.surface_subtle })
            .stroke(card_stroke)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .checkbox(&mut included, "")
                        .on_hover_text(if included {
                            "Included in quarantine (uncheck to skip this group)"
                        } else {
                            "Skipped (check to include in quarantine)"
                        })
                        .changed()
                    {
                        if included {
                            self.excluded_groups.remove(&key);
                        } else {
                            self.excluded_groups.insert(key);
                        }
                    }

                    let chev_icon = if is_open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    let toggle_btn = icons::icon_button(
                        ui,
                        chev_icon,
                        14.0,
                        p.text_muted,
                        p.card_hover,
                        if is_open {
                            "Collapse group"
                        } else {
                            "Expand group"
                        },
                    );
                    let title_resp = ui.add(
                        egui::Label::new(
                            RichText::new(lead_name)
                                .size(14.5)
                                .strong()
                                .color(if included { p.text } else { p.text_muted }),
                        )
                        .sense(egui::Sense::click()),
                    );
                    ui.label(RichText::new(subtitle).small().color(p.text_muted));

                    if toggle_btn.clicked() || title_resp.clicked() {
                        if is_open {
                            self.expanded_groups.remove(&key);
                        } else {
                            self.expanded_groups.insert(key);
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if included {
                            theme::badge(ui, badge_text, None, p.warn, p.warn_soft);
                        } else {
                            theme::badge(ui, "SKIPPED", None, p.text_muted, p.card);
                        }
                    });
                });

                ui.add_space(8.0);
                theme::reclaim_bar(ui, kept_ratio, included, &p);

                if is_open {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        icons::inline(ui, Icon::ShieldCheck, 13.0, p.keep);
                        ui.label(
                            RichText::new(format!("Smart Select: {reason}"))
                                .small()
                                .color(p.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !self.quarantining
                                && ui
                                    .add(theme::chip_button("Quarantine this group", false, &p))
                                    .clicked()
                            {
                                quarantine_this_group = true;
                            }
                        });
                    });
                    ui.add_space(8.0);

                    // Order rows so the Keeper appears first (clear Gestalt hierarchy).
                    let mut row_order: Vec<usize> = Vec::with_capacity(files.len());
                    if keeper_idx < files.len() {
                        row_order.push(keeper_idx);
                    }
                    for fi in 0..files.len() {
                        if fi != keeper_idx {
                            row_order.push(fi);
                        }
                    }

                    for (pos, fi) in row_order.into_iter().enumerate() {
                        let f = &files[fi];
                        let is_keeper = fi == keeper_idx;
                        let is_img = safedupes_core::scanner::is_image_path(&f.path);
                        let thumb = if is_img {
                            self.request_image(&f.path, 96)
                        } else {
                            None
                        };
                        let parent_full = Path::new(&f.path)
                            .parent()
                            .map(|dir| dir.display().to_string())
                            .unwrap_or_default();
                        let parent_short = relative_to_roots(&parent_full, &self.folders);

                        let row_bg = if is_keeper {
                            p.keep_soft.linear_multiply(0.55)
                        } else {
                            Color32::TRANSPARENT
                        };

                        egui::Frame::new()
                            .fill(row_bg)
                            .stroke(if is_keeper {
                                Stroke::new(1.0_f32, p.keep.linear_multiply(0.35))
                            } else {
                                Stroke::new(1.0_f32, p.border_subtle)
                            })
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if is_img {
                                        if let Some(handle) = thumb {
                                            let img_resp = ui
                                                .add(
                                                    egui::Image::new((
                                                        handle.id(),
                                                        Vec2::new(44.0, 44.0),
                                                    ))
                                                    .corner_radius(CornerRadius::same(6))
                                                    .sense(egui::Sense::click()),
                                                )
                                                .on_hover_text("Click to inspect side-by-side");
                                            if img_resp.clicked() {
                                                if let Some(keeper_file) = files.get(keeper_idx) {
                                                    self.preview = Some(PreviewModal {
                                                        tab: self.tab,
                                                        group_index,
                                                        keeper_file: keeper_file.clone(),
                                                        selected_index: fi,
                                                        selected_file: f.clone(),
                                                        is_selected_keeper: is_keeper,
                                                    });
                                                }
                                            }
                                        } else {
                                            // Reserved skeleton box (prevents layout shift while decoding).
                                            let (rect, _) = ui.allocate_exact_size(
                                                Vec2::new(44.0, 44.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(6),
                                                p.surface_subtle,
                                            );
                                        }
                                    }

                                    if is_keeper {
                                        theme::badge(
                                            ui,
                                            "KEEP",
                                            Some(Icon::Check),
                                            p.keep,
                                            p.keep_soft,
                                        );
                                    } else if included {
                                        theme::badge(ui, "QUARANTINE", None, p.warn, p.warn_soft);
                                    } else {
                                        theme::badge(
                                            ui,
                                            "SKIPPED",
                                            None,
                                            p.text_muted,
                                            p.surface_subtle,
                                        );
                                    }

                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(
                                            RichText::new(f.filename()).strong().color(p.text),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&parent_short)
                                                    .small()
                                                    .color(p.text_muted),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&f.path);
                                    });

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !is_keeper
                                                && ui
                                                    .add(theme::secondary_button(
                                                        "Set as keeper",
                                                        &p,
                                                    ))
                                                    .clicked()
                                            {
                                                new_keeper = Some(fi);
                                            }
                                            if icons::icon_button(
                                                ui,
                                                Icon::ExternalFolder,
                                                14.0,
                                                p.text_muted,
                                                p.card_hover,
                                                "Open containing folder",
                                            )
                                            .clicked()
                                            {
                                                open_containing_folder(&f.path);
                                            }
                                            if is_img
                                                && icons::icon_button(
                                                    ui,
                                                    Icon::Eye,
                                                    15.0,
                                                    p.text_muted,
                                                    p.card_hover,
                                                    "Compare image preview",
                                                )
                                                .clicked()
                                            {
                                                if let Some(keeper_file) = files.get(keeper_idx) {
                                                    self.preview = Some(PreviewModal {
                                                        tab: self.tab,
                                                        group_index,
                                                        keeper_file: keeper_file.clone(),
                                                        selected_index: fi,
                                                        selected_file: f.clone(),
                                                        is_selected_keeper: is_keeper,
                                                    });
                                                }
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  |  {}",
                                                    format_mtime(f.mtime),
                                                    human_bytes(f.size)
                                                ))
                                                .monospace()
                                                .small()
                                                .color(p.text_muted),
                                            );
                                        },
                                    );
                                });
                            });
                        if pos + 1 < files.len() {
                            ui.add_space(5.0);
                        }
                    }
                }
            });

        (new_keeper, quarantine_this_group)
    }

    fn ui_history_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;

        egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    icons::inline(ui, Icon::Undo, 16.0, p.keep);
                    ui.label(
                        RichText::new("Quarantine history")
                            .size(15.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} {} on disk",
                            self.history.len(),
                            plural(self.history.len(), "manifest", "manifests")
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::chip_button("Refresh", false, &p)).clicked() {
                            self.refresh_history();
                        }
                        if icons::icon_button(
                            ui,
                            Icon::ExternalFolder,
                            14.0,
                            p.text_muted,
                            p.card_hover,
                            "Open manifests folder",
                        )
                        .clicked()
                        {
                            let _ = std::fs::create_dir_all(&self.config.manifest_root);
                            open_directory(&self.config.manifest_root);
                        }
                    });
                });
            });

        ui.add_space(12.0);

        if self.history.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(52.0);
                icons::inline(ui, Icon::ShieldCheck, 34.0, p.text_muted);
                ui.add_space(10.0);
                ui.label(
                    RichText::new("No quarantine history yet")
                        .size(17.0)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Every time you quarantine duplicates, SafeDupes writes an atomic manifest here so you can restore any batch safely.",
                    )
                    .small()
                    .color(p.text_muted),
                );
            });
            return;
        }

        let mut restore_target: Option<PathBuf> = None;

        egui::ScrollArea::vertical()
            .id_salt("history_scroll")
            .show(ui, |ui| {
                for idx in 0..self.history.len() {
                    let path = self.history[idx].path.clone();
                    let created_label = self.history[idx].created_label.clone();
                    let file_count = self.history[idx].file_count;
                    let total_bytes = self.history[idx].total_bytes;
                    let remaining = self.history[idx].remaining_in_quarantine;
                    let entries = self.history[idx].entries.clone();
                    let is_open = self.expanded_manifests.contains(&path);

                    theme::card_frame(&p).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let chev = if is_open {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            };
                            if icons::icon_button(
                                ui,
                                chev,
                                14.0,
                                p.text_muted,
                                p.card_hover,
                                "Toggle file list",
                            )
                            .clicked()
                            {
                                if is_open {
                                    self.expanded_manifests.remove(&path);
                                } else {
                                    self.expanded_manifests.insert(path.clone());
                                }
                            }

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new(&created_label).strong().color(p.text),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}  |  {}",
                                        file_count,
                                        plural(file_count, "file", "files"),
                                        human_bytes(total_bytes)
                                    ))
                                    .small()
                                    .color(p.text_muted),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if remaining > 0 {
                                        if ui
                                            .add(theme::secondary_button("Restore batch", &p))
                                            .on_hover_text(
                                                "Re-verify SHA-256 and move quarantined files back without overwriting",
                                            )
                                            .clicked()
                                        {
                                            restore_target = Some(path.clone());
                                        }
                                        theme::badge(
                                            ui,
                                            &format!("{remaining} in quarantine"),
                                            None,
                                            p.warn,
                                            p.warn_soft,
                                        );
                                    } else {
                                        theme::badge(
                                            ui,
                                            "RESTORED",
                                            Some(Icon::Check),
                                            p.keep,
                                            p.keep_soft,
                                        );
                                    }
                                },
                            );
                        });

                        if is_open && !entries.is_empty() {
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(6.0);
                            for (orig, qpath, sz) in entries.iter().take(50) {
                                let in_q = Path::new(qpath).exists();
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(if in_q { "QUARANTINED" } else { "RESTORED" })
                                            .small()
                                            .monospace()
                                            .color(if in_q { p.warn } else { p.keep }),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(shorten_home(orig))
                                                .small()
                                                .color(p.text),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(orig);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(human_bytes(*sz))
                                                    .small()
                                                    .monospace()
                                                    .color(p.text_muted),
                                            );
                                        },
                                    );
                                });
                            }
                            if entries.len() > 50 {
                                ui.label(
                                    RichText::new(format!("... and {} more", entries.len() - 50))
                                        .small()
                                        .color(p.text_muted),
                                );
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
            });

        if let Some(target) = restore_target {
            self.restore_manifest_path(&target);
        }
    }

    fn ui_preview_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.preview.as_ref() else {
            return;
        };
        let p = self.palette;
        let keeper_file = modal.keeper_file.clone();
        let selected_file = modal.selected_file.clone();
        let is_selected_keeper = modal.is_selected_keeper;
        let tab = modal.tab;
        let group_index = modal.group_index;
        let selected_index = modal.selected_index;

        let keeper_tex = self.request_image(&keeper_file.path, 520);
        let selected_tex = if is_selected_keeper {
            None
        } else {
            self.request_image(&selected_file.path, 520)
        };

        let mut close_modal = false;
        let mut promote_selected = false;

        let screen = ctx.content_rect();
        // Scrim backdrop isolating the preview modal.
        egui::Area::new(egui::Id::new("preview_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let resp = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(10, 15, 13, 200),
                );
                if resp.1.clicked() {
                    close_modal = true;
                }
            });

        egui::Window::new("Image comparison")
            .id(egui::Id::new("preview_modal_window"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(
                (screen.width() * 0.82).clamp(640.0, 1020.0),
                (screen.height() * 0.78).clamp(420.0, 660.0),
            ))
            .frame(
                egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if is_selected_keeper {
                            "Keeper preview"
                        } else {
                            "Side-by-side comparison"
                        })
                        .size(16.5)
                        .strong()
                        .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::secondary_button("Close (Esc)", &p)).clicked() {
                            close_modal = true;
                        }
                        if !is_selected_keeper
                            && theme::primary_action(
                                ui,
                                "Make right copy keeper",
                                true,
                                0.0,
                                32.0,
                                &p,
                            )
                            .clicked()
                        {
                            promote_selected = true;
                        }
                    });
                });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(12.0);

                if is_selected_keeper {
                    ui_preview_pane(ui, "KEEP", &keeper_file, keeper_tex.as_ref(), true, &p);
                } else {
                    ui.columns(2, |cols| {
                        ui_preview_pane(
                            &mut cols[0],
                            "KEEP",
                            &keeper_file,
                            keeper_tex.as_ref(),
                            true,
                            &p,
                        );
                        ui_preview_pane(
                            &mut cols[1],
                            "QUARANTINE",
                            &selected_file,
                            selected_tex.as_ref(),
                            false,
                            &p,
                        );
                    });
                }
            });

        if promote_selected {
            self.set_keeper(tab, group_index, selected_index);
            self.preview = None;
        } else if close_modal {
            self.preview = None;
        }
    }
}

fn ui_preview_pane(
    ui: &mut egui::Ui,
    role: &str,
    file: &FileRecord,
    tex: Option<&egui::TextureHandle>,
    is_keeper: bool,
    p: &Palette,
) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if is_keeper {
                theme::badge(ui, role, Some(Icon::Check), p.keep, p.keep_soft);
            } else {
                theme::badge(ui, role, None, p.warn, p.warn_soft);
            }
            ui.label(RichText::new(file.filename()).strong().color(p.text));
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "{}  |  {}  |  {}",
                human_bytes(file.size),
                format_mtime(file.mtime),
                shorten_home(
                    Path::new(&file.path)
                        .parent()
                        .and_then(|d| d.to_str())
                        .unwrap_or("")
                )
            ))
            .small()
            .color(p.text_muted),
        );
        ui.add_space(8.0);

        let avail = ui.available_size();
        let box_h = (avail.y - 12.0).max(240.0);
        egui::Frame::new()
            .fill(p.input_bg)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_size(Vec2::new(avail.x - 16.0, box_h));
                ui.centered_and_justified(|ui| {
                    if let Some(handle) = tex {
                        let [tw, th] = handle.size();
                        let max_w = (avail.x - 32.0).max(120.0);
                        let max_h = (box_h - 16.0).max(120.0);
                        let scale = (max_w / tw.max(1) as f32)
                            .min(max_h / th.max(1) as f32)
                            .min(1.0);
                        ui.add(
                            egui::Image::new((
                                handle.id(),
                                Vec2::new(tw as f32 * scale, th as f32 * scale),
                            ))
                            .corner_radius(CornerRadius::same(6)),
                        );
                    } else {
                        ui.spinner();
                    }
                });
            });
    });
}

impl eframe::App for SafeDupesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_dropped_files(ctx);
        self.handle_shortcuts(ctx);

        if let Some(rx) = self.rx.take() {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    WorkerMsg::ScanDone { summary, records } => {
                        self.summary = Some(summary.clone());
                        self.records = records;
                        self.scanning = false;
                        self.scan_started_at = None;
                        self.progress = None;
                        self.images.clear();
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
                        if self.exact_groups.is_empty() && !self.similar_groups.is_empty() {
                            self.tab = Tab::Similar;
                        }
                    }
                    WorkerMsg::QuarantineDone {
                        moved,
                        refused,
                        reclaimed_bytes,
                        manifest,
                    } => {
                        self.quarantining = false;
                        let undo_manifest = manifest.as_ref().map(PathBuf::from);
                        let title = format!(
                            "Quarantined {} {} ({} reclaimed)",
                            moved,
                            plural(moved, "file", "files"),
                            human_bytes(reclaimed_bytes)
                        );
                        let detail = if refused > 0 {
                            format!(
                                "{refused} {} changed after scan and left untouched. Logged in manifest.",
                                plural(refused, "file", "files")
                            )
                        } else {
                            "Verified before move and logged in an atomic manifest. Click Undo to restore instantly."
                                .into()
                        };
                        self.status_line = format!("{title}.");
                        self.banner = Some(ActionBanner {
                            kind: if moved > 0 {
                                BannerKind::Success
                            } else {
                                BannerKind::Info
                            },
                            title,
                            detail,
                            undo_manifest,
                        });
                        self.records.retain(|r| Path::new(&r.path).exists());
                        self.rebuild_groups();
                        self.refresh_history();
                    }
                    WorkerMsg::ImageDecoded {
                        cache_key,
                        width,
                        height,
                        rgba,
                    } => {
                        let color_img =
                            egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                        let handle = ctx.load_texture(
                            cache_key.clone(),
                            color_img,
                            egui::TextureOptions::LINEAR,
                        );
                        self.images.insert(cache_key, ImageState::Ready(handle));
                    }
                    WorkerMsg::ImageFailed { cache_key } => {
                        self.images.insert(cache_key, ImageState::Failed);
                    }
                }
            }
            self.rx = Some(rx);
        }

        if self.scanning || self.quarantining {
            ctx.request_repaint_after(std::time::Duration::from_millis(90));
        }

        self.ui_topbar(ctx);
        self.ui_statusbar(ctx);
        self.ui_sidebar(ctx);

        let p = self.palette;
        let center_frame = egui::Frame::new()
            .fill(p.canvas)
            .inner_margin(Margin::same(18));

        egui::CentralPanel::default()
            .frame(center_frame)
            .show(ctx, |ui| {
                self.ui_action_banner(ui);

                if self.tab == Tab::History {
                    self.ui_history_tab(ui);
                } else if self.scanning {
                    self.ui_scanning_state(ui);
                } else if self.summary.is_none() {
                    self.ui_empty_state(ui);
                } else {
                    self.ui_results(ui);
                }
            });

        self.ui_preview_modal(ctx);

        // Drag-and-drop hover overlay.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::new("drop_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    let painter = ui.painter();
                    painter.rect_filled(
                        screen,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(13, 21, 18, 215),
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
                        egui::FontId::proportional(21.0),
                        Color32::WHITE,
                    );
                });
        }
    }
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

fn normalize_folder_input(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed == "~" {
        if let Some(home) = user_home_dir() {
            return home.display().to_string();
        }
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Some(home) = user_home_dir() {
            return home.join(rest).display().to_string();
        }
    }
    trimmed.to_owned()
}

fn detect_quick_folders() -> Vec<(String, String)> {
    let Some(home) = user_home_dir() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in ["Pictures", "Downloads", "Documents", "Desktop"] {
        let candidate = home.join(name);
        if candidate.is_dir() {
            out.push((name.to_owned(), candidate.display().to_string()));
        }
    }
    out
}

fn shorten_home(path: &str) -> String {
    if let Some(home) = user_home_dir() {
        let home_str = home.display().to_string();
        if path == home_str {
            return "~".into();
        }
        if let Some(rest) = path.strip_prefix(&home_str) {
            if rest.starts_with('/') || rest.starts_with('\\') {
                return format!("~{rest}");
            }
        }
    }
    path.to_owned()
}

fn relative_to_roots(dir: &str, roots: &[String]) -> String {
    for root in roots {
        let trimmed_root = root.trim_end_matches(['/', '\\']);
        if dir == trimmed_root {
            let leaf = Path::new(trimmed_root)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(dir);
            return format!("{leaf}/");
        }
        if let Some(rest) = dir.strip_prefix(trimmed_root) {
            if let Some(rel) = rest.strip_prefix('/').or_else(|| rest.strip_prefix('\\')) {
                let leaf = Path::new(trimmed_root)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                if leaf.is_empty() {
                    return rel.to_owned();
                }
                return format!("{leaf}/{rel}");
            }
        }
    }
    shorten_home(dir)
}

fn load_manifest_history(dir: &Path) -> Vec<ManifestRecord> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            files.push((modified, path));
        }
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut out = Vec::new();
    for (_, path) in files.into_iter().take(40) {
        let Ok(data) = manifests::load_manifest(&path) else {
            continue;
        };
        let created_raw = data
            .get("created_at")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let created_label = DateTime::parse_from_rfc3339(created_raw)
            .map(|dt| {
                dt.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|_| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Quarantine batch")
                    .to_owned()
            });
        let mut parsed_entries = Vec::new();
        let mut total_bytes = 0u64;
        let mut remaining = 0usize;
        if let Some(actions) = data.get("actions").and_then(|v| v.as_array()) {
            for item in actions {
                let orig = item
                    .get("original_path")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let qpath = item
                    .get("quarantine_path")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let sz = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                total_bytes = total_bytes.saturating_add(sz);
                if !qpath.is_empty() && Path::new(&qpath).exists() {
                    remaining += 1;
                }
                parsed_entries.push((orig, qpath, sz));
            }
        }
        out.push(ManifestRecord {
            path,
            created_label,
            file_count: parsed_entries.len(),
            total_bytes,
            remaining_in_quarantine: remaining,
            entries: parsed_entries,
        });
    }
    out
}

fn open_containing_folder(file_path: &str) {
    if let Some(parent) = Path::new(file_path).parent() {
        open_directory(parent);
    }
}

fn open_directory(dir: &Path) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

fn format_mtime(mtime: f64) -> String {
    let secs = mtime.trunc() as i64;
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "-".into())
}

fn plural<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 {
        singular
    } else {
        plural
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
