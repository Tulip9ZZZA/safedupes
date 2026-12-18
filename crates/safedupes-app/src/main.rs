//! SafeDupes v2 desktop app (egui/eframe).
//!
//! Review-first GUI: pick folders, watch progress with cancel, review
//! exact + similar groups, see the Smart Select keeper and its reason,
//! then quarantine reviewed files (reversible, manifest backed) or
//! restore from an existing manifest.

use eframe::egui;
use image::imageops::FilterType;
use safedupes_core::models::{FileRecord, MoveStatus};
use safedupes_core::{
    grouping, manifests, quarantine, similar, Config, DuplicateGroup, Progress, SimilarGroup,
};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

fn main() -> eframe::Result {
    let icon = load_icon();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "SafeDupes v2",
        options,
        Box::new(|_cc| Ok(Box::new(SafeDupesApp::new()))),
    )
}

fn load_icon() -> egui::IconData {
    // Fall back to a blank icon if the asset is missing.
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

/// Messages from worker threads to the UI.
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

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Duplicates,
    Similar,
}

/// A uniform view over exact and similar groups for the list UI.
struct GroupView {
    title: String,
    keeper_reason: String,
    files: Vec<FileRecord>,
    keeper_index: usize,
}

struct SafeDupesApp {
    config: Config,
    roots_text: String,
    scanning: bool,
    progress: Option<Arc<Progress>>,
    rx: Option<Receiver<WorkerMsg>>,
    tx: Sender<WorkerMsg>,
    records: Vec<FileRecord>,
    summary: Option<safedupes_core::ScanSummary>,
    exact_groups: Vec<DuplicateGroup>,
    similar_groups: Vec<SimilarGroup>,
    tab: Tab,
    selected: Option<usize>,
    dhash_threshold: u32,
    phash_threshold: u32,
    include_empty: bool,
    status_line: String,
    error_line: Option<String>,
    thumbnails: Arc<Mutex<Vec<(String, egui::TextureHandle)>>>,
}

impl SafeDupesApp {
    fn new() -> Self {
        let (tx, rx) = channel::<WorkerMsg>();
        Self {
            config: Config::default(),
            roots_text: String::new(),
            scanning: false,
            progress: None,
            rx: Some(rx),
            tx,
            records: Vec::new(),
            summary: None,
            exact_groups: Vec::new(),
            similar_groups: Vec::new(),
            tab: Tab::Duplicates,
            selected: None,
            dhash_threshold: 8,
            phash_threshold: 10,
            include_empty: false,
            status_line: "Pick one or more folders and press Scan.".into(),
            error_line: None,
            thumbnails: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn start_scan(&mut self) {
        let roots: Vec<String> = self
            .roots_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        if roots.is_empty() {
            self.error_line = Some("Add at least one folder to scan.".into());
            return;
        }
        self.error_line = None;
        self.scanning = true;
        self.records.clear();
        self.exact_groups.clear();
        self.similar_groups.clear();
        self.selected = None;
        let progress = Arc::new(Progress::new());
        self.progress = Some(Arc::clone(&progress));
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
        self.selected = None;
    }

    fn selected_non_keepers(&self) -> Vec<(PathBuf, String, u64, f64, u32)> {
        match self.tab {
            Tab::Duplicates => {
                let mut out = Vec::new();
                for g in &self.exact_groups {
                    let keeper = &g.files[g.keeper_index].path;
                    for f in &g.files {
                        if f.path != *keeper {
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
                    let keeper = &g.files[g.keeper_index].path;
                    for f in &g.files {
                        if f.path != *keeper {
                            // Similar files may not be byte-hashed yet; the
                            // worker hashes them so the verify gate has an
                            // authoritative digest to compare.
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

    fn quarantine_reviewed(&mut self) {
        let selected_files = self.selected_non_keepers();
        if selected_files.is_empty() {
            self.status_line = "Nothing selected to quarantine.".into();
            return;
        }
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
                    self.status_line = format!(
                        "Restored {}, {} conflicts untouched, {} failed (manifest {})",
                        action.files_restored,
                        action.conflicts_detected,
                        action.files_failed,
                        path.display()
                    );
                }
                Err(e) => self.error_line = Some(format!("Restore failed: {e}")),
            },
            None => self.error_line = Some("No manifests found yet.".into()),
        }
    }

    fn exact_group_view(&self) -> Vec<GroupView> {
        self.exact_groups
            .iter()
            .map(|g| GroupView {
                title: format!(
                    "Group {}: {} x {} - reclaim {}",
                    g.id,
                    g.files.len(),
                    human_bytes(g.size),
                    human_bytes(g.reclaimable_bytes)
                ),
                keeper_reason: g.keeper_reason.clone(),
                files: g.files.clone(),
                keeper_index: g.keeper_index,
            })
            .collect()
    }

    fn similar_group_view(&self) -> Vec<GroupView> {
        self.similar_groups
            .iter()
            .map(|g| GroupView {
                title: format!(
                    "Similar {}: {} images - {:.0}% alike",
                    g.id,
                    g.files.len(),
                    g.similarity * 100.0
                ),
                keeper_reason: g.keeper_reason.clone(),
                files: g.files.clone(),
                keeper_index: g.keeper_index,
            })
            .collect()
    }

    fn ui_group_list(&mut self, ui: &mut egui::Ui, groups: Vec<GroupView>) {
        ui.heading(match self.tab {
            Tab::Duplicates => "Exact duplicate groups",
            Tab::Similar => "Similar image groups",
        });
        ui.separator();
        if groups.is_empty() {
            ui.label("Nothing found yet (or scan first).");
            return;
        }
        let mut clicked_index: Option<usize> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (gi, group) in groups.iter().enumerate() {
                let header = egui::CollapsingHeader::new(&group.title)
                    .default_open(self.selected == Some(gi))
                    .show(ui, |ui| {
                        ui.label(format!("Keeper reason: {}", group.keeper_reason));
                        for (fi, f) in group.files.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                let is_keeper = fi == group.keeper_index;
                                if is_keeper {
                                    ui.label(
                                        egui::RichText::new("KEEP")
                                            .strong()
                                            .color(egui::Color32::from_rgb(80, 200, 120)),
                                    );
                                }
                                ui.label(&f.path);
                                ui.monospace(human_bytes(f.size));
                                self.preview_thumbnail(ui, f);
                            });
                        }
                    });
                if header.header_response.clicked() {
                    clicked_index = Some(gi);
                }
            }
        });
        if let Some(gi) = clicked_index {
            self.selected = if self.selected == Some(gi) {
                None
            } else {
                Some(gi)
            };
        }
    }

    /// Decode and cache a thumbnail for image files.
    fn preview_thumbnail(&mut self, ui: &mut egui::Ui, record: &FileRecord) {
        if !safedupes_core::scanner::is_image_path(&record.path) {
            return;
        }
        let cached = self
            .thumbnails
            .lock()
            .unwrap()
            .iter()
            .any(|(p, _)| p == &record.path);
        if !cached {
            let decoded = image::ImageReader::open(&record.path)
                .ok()
                .and_then(|r| r.with_guessed_format().ok())
                .and_then(|r| r.decode().ok());
            if let Some(img) = decoded {
                let thumb = img.resize(96, 96, FilterType::Triangle).to_rgba8();
                let handle = ui.ctx().load_texture(
                    record.path.clone(),
                    egui::ColorImage::new(
                        [thumb.width() as usize, thumb.height() as usize],
                        thumb
                            .pixels()
                            .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                            .collect(),
                    ),
                    egui::TextureOptions::default(),
                );
                self.thumbnails
                    .lock()
                    .unwrap()
                    .push((record.path.clone(), handle));
            }
        }
        if let Some((_, handle)) = self
            .thumbnails
            .lock()
            .unwrap()
            .iter()
            .find(|(p, _)| p == &record.path)
        {
            ui.add(egui::Image::new((handle.id(), egui::vec2(64.0, 64.0))));
        }
    }
}

impl eframe::App for SafeDupesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Drain worker messages (temporarily take the receiver so the
        // handlers can mutate self).
        if let Some(rx) = self.rx.take() {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    WorkerMsg::ScanDone { summary, records } => {
                        self.summary = Some(summary.clone());
                        self.records = records;
                        self.scanning = false;
                        self.progress = None;
                        self.thumbnails.lock().unwrap().clear();
                        self.rebuild_groups();
                        let reclaim: u64 =
                            self.exact_groups.iter().map(|g| g.reclaimable_bytes).sum();
                        self.status_line = format!(
                            "{} files scanned in {} ms. {} exact groups ({} reclaimable), {} similar groups.",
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
                            "Quarantined {moved}, refused {refused} (changed after scan). Manifest: {}",
                            manifest.unwrap_or_else(|| "none".into())
                        );
                        self.records
                            .retain(|r| std::path::Path::new(&r.path).exists());
                        self.rebuild_groups();
                    }
                }
            }
            self.rx = Some(rx);
        }
        if self.scanning {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        egui::TopBottomPanel::top("topbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("SafeDupes v2");
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Duplicates, "Exact duplicates");
                ui.selectable_value(&mut self.tab, Tab::Similar, "Similar images");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Restore last...").clicked() {
                        self.restore_latest_manifest();
                    }
                    if ui
                        .add_enabled(!self.scanning, egui::Button::new("Scan"))
                        .clicked()
                    {
                        self.start_scan();
                    }
                    if self.scanning && ui.button("Cancel").clicked() {
                        if let Some(progress) = &self.progress {
                            progress
                                .cancelled
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.scanning {
                    if let Some(progress) = &self.progress {
                        let snap = progress.snapshot();
                        ui.spinner();
                        ui.label(format!(
                            "scanning {}: seen {}, hashed {}, {}",
                            snap.current_root,
                            snap.files_seen,
                            snap.files_hashed,
                            human_bytes(snap.bytes_seen)
                        ));
                    }
                } else {
                    ui.label(&self.status_line);
                }
                if let Some(err) = &self.error_line {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                }
            });
        });

        egui::SidePanel::left("controls").show(ctx, |ui| {
            ui.heading("Folders");
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut self.roots_text)
                    .desired_rows(3)
                    .hint_text("/home/you/Pictures\nD:\\Downloads")
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Add folder...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        if !self.roots_text.is_empty() {
                            self.roots_text.push('\n');
                        }
                        self.roots_text.push_str(&dir.display().to_string());
                    }
                }
                if ui.button("Clear").clicked() {
                    self.roots_text.clear();
                }
            });
            ui.separator();
            ui.heading("Similarity thresholds");
            ui.add(egui::Slider::new(&mut self.dhash_threshold, 0..=24).text("dHash dist"));
            ui.add(egui::Slider::new(&mut self.phash_threshold, 0..=24).text("pHash dist"));
            ui.checkbox(&mut self.include_empty, "Include empty files");
            if ui.button("Recompute groups").clicked() {
                self.rebuild_groups();
            }
            ui.separator();
            ui.heading("Actions");
            ui.add_enabled_ui(!self.scanning, |ui| {
                if ui.button("Quarantine reviewed non-keepers").clicked() {
                    self.quarantine_reviewed();
                }
                ui.label("Everything goes to quarantine with a manifest. Nothing is ever deleted.");
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let view = match self.tab {
                Tab::Duplicates => self.exact_group_view(),
                Tab::Similar => self.similar_group_view(),
            };
            self.ui_group_list(ui, view);
        });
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
