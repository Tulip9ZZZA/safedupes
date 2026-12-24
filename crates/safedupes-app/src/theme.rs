//! SafeDupes v2 visual theme, semantic tokens, and reusable UI primitives.
//!
//! Built directly from `docs/brand-guidelines.md`:
//! - Ink: #142821
//! - Paper: #F7F5F0
//! - Archive Blue: #3D5A80
//! - Signal Orange: #D95B2B (scarce accent for the single active primary CTA)

use crate::icons::{self, Icon};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Rect, Stroke, TextStyle, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

/// Semantic color roles derived from the SafeDupes brand identity.
/// Every normal text token maintains >= 4.5:1 contrast against its ground.
#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub surface_subtle: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub keep: Color32,
    pub keep_soft: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                canvas: Color32::from_rgb(13, 21, 18),
                panel: Color32::from_rgb(19, 29, 26),
                card: Color32::from_rgb(24, 37, 33),
                card_hover: Color32::from_rgb(31, 47, 42),
                surface_subtle: Color32::from_rgb(16, 25, 22),
                input_bg: Color32::from_rgb(11, 17, 15),
                border: Color32::from_rgb(46, 66, 59),
                border_subtle: Color32::from_rgb(33, 49, 44),
                text: Color32::from_rgb(239, 244, 241),
                text_muted: Color32::from_rgb(159, 181, 172),
                accent: Color32::from_rgb(217, 91, 43),
                accent_hover: Color32::from_rgb(234, 108, 59),
                accent_soft: Color32::from_rgba_unmultiplied(217, 91, 43, 38),
                on_accent: Color32::WHITE,
                info: Color32::from_rgb(118, 162, 212),
                info_soft: Color32::from_rgba_unmultiplied(61, 90, 128, 56),
                keep: Color32::from_rgb(78, 201, 146),
                keep_soft: Color32::from_rgba_unmultiplied(45, 157, 111, 40),
                warn: Color32::from_rgb(236, 169, 84),
                warn_soft: Color32::from_rgba_unmultiplied(217, 132, 43, 38),
                danger: Color32::from_rgb(240, 114, 114),
                danger_soft: Color32::from_rgba_unmultiplied(224, 82, 82, 42),
            },
            ThemeMode::Light => Self {
                // Warm archival Paper (#F7F5F0) and Forest Ink (#142821).
                canvas: Color32::from_rgb(247, 245, 240),
                panel: Color32::from_rgb(255, 254, 251),
                card: Color32::from_rgb(255, 255, 255),
                card_hover: Color32::from_rgb(242, 239, 232),
                surface_subtle: Color32::from_rgb(239, 236, 229),
                input_bg: Color32::from_rgb(251, 250, 247),
                border: Color32::from_rgb(214, 209, 199),
                border_subtle: Color32::from_rgb(231, 227, 218),
                text: Color32::from_rgb(20, 40, 33),
                text_muted: Color32::from_rgb(74, 96, 88),
                accent: Color32::from_rgb(217, 91, 43),
                accent_hover: Color32::from_rgb(193, 75, 31),
                accent_soft: Color32::from_rgba_unmultiplied(217, 91, 43, 24),
                on_accent: Color32::WHITE,
                info: Color32::from_rgb(47, 79, 117),
                info_soft: Color32::from_rgba_unmultiplied(61, 90, 128, 28),
                keep: Color32::from_rgb(22, 118, 78),
                keep_soft: Color32::from_rgba_unmultiplied(28, 138, 92, 26),
                warn: Color32::from_rgb(168, 86, 18),
                warn_soft: Color32::from_rgba_unmultiplied(217, 91, 43, 24),
                danger: Color32::from_rgb(184, 44, 44),
                danger_soft: Color32::from_rgba_unmultiplied(204, 56, 56, 24),
            },
        }
    }
}

/// Apply the SafeDupes theme (visuals, typography, and spacing) to egui.
pub fn apply(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut style = (*ctx.style()).clone();

    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(20.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
        (TextStyle::Small, FontId::proportional(12.0)),
    ]
    .into();

    // 4/8px spacing rhythm.
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size = Vec2::new(36.0, 30.0);
    style.spacing.slider_width = 148.0;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;

    let mut v = match mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };

    v.panel_fill = p.canvas;
    v.window_fill = p.panel;
    v.faint_bg_color = p.surface_subtle;
    v.extreme_bg_color = p.input_bg;
    v.code_bg_color = p.input_bg;
    v.override_text_color = Some(p.text);
    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.selection.bg_fill = p.info_soft;
    v.selection.stroke = Stroke::new(1.0_f32, p.info);
    v.slider_trailing_fill = true;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);

    let r = CornerRadius::same(8);
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = p.card;
    v.widgets.inactive.weak_bg_fill = p.card;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = p.card_hover;
    v.widgets.hovered.weak_bg_fill = p.card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.info);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.hovered.corner_radius = r;

    v.widgets.active.bg_fill = p.info_soft;
    v.widgets.active.weak_bg_fill = p.info_soft;
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.info);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.active.corner_radius = r;

    v.widgets.open.bg_fill = p.card_hover;
    v.widgets.open.weak_bg_fill = p.card_hover;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.info);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.open.corner_radius = r;

    style.visuals = v;
    ctx.set_style(style);
    p
}

/// Primary Signal Orange CTA button.
/// When `enabled` is false, renders as a calm neutral surface so Signal Orange
/// stays scarce and points only at the currently actionable step.
pub fn primary_action(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    min_width: f32,
    height: f32,
    p: &Palette,
) -> egui::Response {
    let btn = if enabled {
        egui::Button::new(egui::RichText::new(label).strong().color(p.on_accent))
            .fill(p.accent)
            .stroke(Stroke::new(1.0_f32, p.accent_hover))
            .corner_radius(CornerRadius::same(8))
    } else {
        egui::Button::new(egui::RichText::new(label).color(p.text_muted))
            .fill(p.surface_subtle)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(8))
    };

    if min_width > 0.0 {
        if enabled {
            ui.add_sized(Vec2::new(min_width, height), btn)
        } else {
            ui.add_enabled_ui(false, |ui| ui.add_sized(Vec2::new(min_width, height), btn))
                .inner
        }
    } else if enabled {
        ui.add(btn.min_size(Vec2::new(0.0, height)))
    } else {
        ui.add_enabled(false, btn.min_size(Vec2::new(0.0, height)))
    }
}

/// Danger / Cancel button.
pub fn danger_button(label: &str, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(label.to_owned())
            .strong()
            .color(p.danger),
    )
    .fill(p.danger_soft)
    .stroke(Stroke::new(1.0_f32, p.danger))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 32.0))
}

/// Secondary outlined button.
pub fn secondary_button(label: &str, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(label.to_owned()).color(p.text))
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 32.0))
}

/// Compact chip button (for quick-add folders, sort pills, or inline actions).
pub fn chip_button(label: &str, active: bool, p: &Palette) -> egui::Button<'static> {
    let (fill, stroke, fg) = if active {
        (p.info_soft, Stroke::new(1.0_f32, p.info), p.text)
    } else {
        (
            p.surface_subtle,
            Stroke::new(1.0_f32, p.border_subtle),
            p.text_muted,
        )
    };
    egui::Button::new(egui::RichText::new(label.to_owned()).small().color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(0.0, 26.0))
}

/// Small status pill badge, optionally paired with a non-color vector icon.
pub fn badge(ui: &mut egui::Ui, label: &str, icon: Option<Icon>, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.5)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let Some(ic) = icon {
                    icons::inline(ui, ic, 12.0, fg);
                }
                ui.label(egui::RichText::new(label).small().strong().color(fg));
            });
        });
}

/// Flat bordered card container with 16px rhythm.
pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

/// Proportional reclaim bar: visualizes kept vs. reclaimable ratio in a group.
/// Signature visual motif echoing the SafeDupes two-card seam.
pub fn reclaim_bar(ui: &mut egui::Ui, kept_ratio: f32, active: bool, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), egui::Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same(2);

    // Track (reclaimable portion).
    let reclaim_color = if active {
        p.accent.linear_multiply(0.75)
    } else {
        p.border_subtle
    };
    painter.rect_filled(rect, radius, reclaim_color);

    // Kept portion on left, separated by a crisp 2px paper/canvas seam.
    let kept_w = (rect.width() * kept_ratio.clamp(0.08, 0.92)).max(6.0);
    let kept_rect = Rect::from_min_size(rect.min, Vec2::new(kept_w, rect.height()));
    let keep_color = if active { p.keep } else { p.text_muted };
    painter.rect_filled(kept_rect, radius, keep_color);

    let seam_x = kept_rect.right();
    if seam_x + 2.0 < rect.right() {
        let seam = Rect::from_min_size(
            egui::Pos2::new(seam_x, rect.top()),
            Vec2::new(2.0, rect.height()),
        );
        painter.rect_filled(seam, CornerRadius::ZERO, p.card);
    }
}
