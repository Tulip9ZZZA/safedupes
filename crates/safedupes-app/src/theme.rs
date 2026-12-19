//! SafeDupes v2 visual theme and reusable UI primitives.
//!
//! Built directly from the SafeDupes brand palette:
//! - Forest ink: #142821
//! - Signal orange: #D95B2B
//! - Archive slate blue: #3D5A80
//! - Soft archive paper: #F4F7F8

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Stroke, TextStyle, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

/// Semantic color roles derived from the SafeDupes brand identity.
#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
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
                canvas: Color32::from_rgb(15, 22, 20),
                panel: Color32::from_rgb(20, 30, 27),
                card: Color32::from_rgb(26, 39, 35),
                card_hover: Color32::from_rgb(33, 49, 44),
                input_bg: Color32::from_rgb(13, 19, 17),
                border: Color32::from_rgb(44, 62, 56),
                text: Color32::from_rgb(237, 243, 240),
                text_muted: Color32::from_rgb(156, 176, 168),
                accent: Color32::from_rgb(217, 91, 43),
                accent_hover: Color32::from_rgb(232, 108, 59),
                on_accent: Color32::WHITE,
                info: Color32::from_rgb(98, 146, 198),
                info_soft: Color32::from_rgba_unmultiplied(61, 90, 128, 58),
                keep: Color32::from_rgb(76, 196, 140),
                keep_soft: Color32::from_rgba_unmultiplied(45, 157, 111, 46),
                warn: Color32::from_rgb(235, 163, 76),
                warn_soft: Color32::from_rgba_unmultiplied(217, 91, 43, 42),
                danger: Color32::from_rgb(235, 107, 107),
                danger_soft: Color32::from_rgba_unmultiplied(224, 82, 82, 42),
            },
            ThemeMode::Light => Self {
                canvas: Color32::from_rgb(244, 247, 248),
                panel: Color32::from_rgb(255, 255, 255),
                card: Color32::from_rgb(255, 255, 255),
                card_hover: Color32::from_rgb(237, 243, 246),
                input_bg: Color32::from_rgb(248, 250, 251),
                border: Color32::from_rgb(209, 221, 228),
                text: Color32::from_rgb(20, 40, 33),
                text_muted: Color32::from_rgb(82, 105, 97),
                accent: Color32::from_rgb(217, 91, 43),
                accent_hover: Color32::from_rgb(196, 77, 32),
                on_accent: Color32::WHITE,
                info: Color32::from_rgb(47, 79, 117),
                info_soft: Color32::from_rgba_unmultiplied(61, 90, 128, 30),
                keep: Color32::from_rgb(24, 122, 82),
                keep_soft: Color32::from_rgba_unmultiplied(45, 157, 111, 30),
                warn: Color32::from_rgb(176, 94, 24),
                warn_soft: Color32::from_rgba_unmultiplied(217, 91, 43, 26),
                danger: Color32::from_rgb(189, 48, 48),
                danger_soft: Color32::from_rgba_unmultiplied(212, 64, 64, 26),
            },
        }
    }
}

/// Apply the SafeDupes theme (visuals, typography, and spacing) to egui.
pub fn apply(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut style = (*ctx.style()).clone();

    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(19.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
        (TextStyle::Small, FontId::proportional(11.5)),
    ]
    .into();

    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.interact_size = Vec2::new(40.0, 30.0);
    style.spacing.slider_width = 148.0;
    style.spacing.scroll.bar_width = 8.0;

    let mut v = match mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };

    v.panel_fill = p.canvas;
    v.window_fill = p.panel;
    v.faint_bg_color = p.card;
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
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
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
pub fn primary_button(label: &str, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(label.to_owned())
            .strong()
            .color(p.on_accent),
    )
    .fill(p.accent)
    .stroke(Stroke::new(1.0_f32, p.accent_hover))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 32.0))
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

/// Small status pill badge.
pub fn badge(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.55)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).small().strong().color(fg));
        });
}

/// Flat bordered card container with consistent padding.
pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}
