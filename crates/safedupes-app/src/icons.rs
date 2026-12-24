//! Crisp vector icon primitives drawn with egui's painter.
//!
//! Uses a uniform 1.6 px stroke weight across every glyph so controls stay
//! sharp at any DPI without relying on system emoji or ASCII placeholders.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    ChevronRight,
    ChevronDown,
    Folder,
    Plus,
    Close,
    Search,
    ShieldCheck,
    Undo,
    Sun,
    Moon,
    ExternalFolder,
    Eye,
    Check,
    Alert,
    Sliders,
}

/// Paint a vector icon centered inside `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let stroke = Stroke::new(1.6_f32, color);
    let thin = Stroke::new(1.4_f32, color);

    match icon {
        Icon::ChevronRight => {
            let dx = s * 0.16;
            let dy = s * 0.28;
            painter.line_segment(
                [Pos2::new(c.x - dx, c.y - dy), Pos2::new(c.x + dx, c.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + dx, c.y), Pos2::new(c.x - dx, c.y + dy)],
                stroke,
            );
        }
        Icon::ChevronDown => {
            let dx = s * 0.28;
            let dy = s * 0.16;
            painter.line_segment(
                [Pos2::new(c.x - dx, c.y - dy), Pos2::new(c.x, c.y + dy)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y + dy), Pos2::new(c.x + dx, c.y - dy)],
                stroke,
            );
        }
        Icon::Folder => {
            let w = s * 0.78;
            let h = s * 0.62;
            let left = c.x - w * 0.5;
            let top = c.y - h * 0.5;
            let pts = vec![
                Pos2::new(left, top + h * 0.15),
                Pos2::new(left, top),
                Pos2::new(left + w * 0.38, top),
                Pos2::new(left + w * 0.48, top + h * 0.18),
                Pos2::new(left + w, top + h * 0.18),
                Pos2::new(left + w, top + h),
                Pos2::new(left, top + h),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
        }
        Icon::Plus => {
            let r = s * 0.30;
            painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], stroke);
        }
        Icon::Close => {
            let r = s * 0.26;
            painter.line_segment(
                [Pos2::new(c.x - r, c.y - r), Pos2::new(c.x + r, c.y + r)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r, c.y - r), Pos2::new(c.x - r, c.y + r)],
                stroke,
            );
        }
        Icon::Search => {
            let r = s * 0.24;
            let lens = Pos2::new(c.x - s * 0.08, c.y - s * 0.08);
            painter.circle_stroke(lens, r, thin);
            let handle_start = Pos2::new(lens.x + r * 0.72, lens.y + r * 0.72);
            let handle_end = Pos2::new(c.x + s * 0.34, c.y + s * 0.34);
            painter.line_segment([handle_start, handle_end], stroke);
        }
        Icon::ShieldCheck => {
            let w = s * 0.68;
            let h = s * 0.78;
            let top = c.y - h * 0.5;
            let pts = vec![
                Pos2::new(c.x, top),
                Pos2::new(c.x + w * 0.5, top + h * 0.18),
                Pos2::new(c.x + w * 0.44, top + h * 0.62),
                Pos2::new(c.x, top + h),
                Pos2::new(c.x - w * 0.44, top + h * 0.62),
                Pos2::new(c.x - w * 0.5, top + h * 0.18),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.16, c.y + s * 0.02),
                    Pos2::new(c.x - s * 0.03, c.y + s * 0.15),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.03, c.y + s * 0.15),
                    Pos2::new(c.x + s * 0.19, c.y - s * 0.11),
                ],
                stroke,
            );
        }
        Icon::Undo => {
            let r = s * 0.26;
            let left = Pos2::new(c.x - r, c.y - s * 0.06);
            // Arrow head pointing left.
            painter.line_segment(
                [left, Pos2::new(left.x + s * 0.16, left.y - s * 0.15)],
                stroke,
            );
            painter.line_segment(
                [left, Pos2::new(left.x + s * 0.16, left.y + s * 0.15)],
                stroke,
            );
            // Stem curving down-right.
            let pts = vec![
                left,
                Pos2::new(c.x + r * 0.55, left.y),
                Pos2::new(c.x + r, c.y + s * 0.08),
                Pos2::new(c.x + r * 0.55, c.y + s * 0.26),
                Pos2::new(c.x - r * 0.35, c.y + s * 0.26),
            ];
            painter.add(egui::Shape::line(pts, thin));
        }
        Icon::Sun => {
            let r = s * 0.18;
            painter.circle_stroke(c, r, thin);
            let inner = s * 0.28;
            let outer = s * 0.40;
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                painter.line_segment(
                    [
                        Pos2::new(c.x + cos * inner, c.y + sin * inner),
                        Pos2::new(c.x + cos * outer, c.y + sin * outer),
                    ],
                    thin,
                );
            }
        }
        Icon::Moon => {
            let r = s * 0.30;
            let pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let t = i as f32 / 14.0;
                    let a = -0.35 + t * (std::f32::consts::PI * 1.45);
                    Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
            let inner_pts: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let t = i as f32 / 10.0;
                    let a = -0.25 + t * (std::f32::consts::PI * 1.2);
                    Pos2::new(
                        c.x + s * 0.10 + a.cos() * (r * 0.72),
                        c.y - s * 0.06 + a.sin() * (r * 0.72),
                    )
                })
                .collect();
            painter.add(egui::Shape::line(inner_pts, thin));
        }
        Icon::ExternalFolder => {
            let r = s * 0.28;
            let box_rect = Rect::from_min_max(
                Pos2::new(c.x - r, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.55, c.y + r),
            );
            painter.line_segment([box_rect.left_top(), box_rect.left_bottom()], thin);
            painter.line_segment([box_rect.left_bottom(), box_rect.right_bottom()], thin);
            painter.line_segment(
                [
                    box_rect.right_bottom(),
                    Pos2::new(box_rect.right(), c.y + r * 0.1),
                ],
                thin,
            );
            painter.line_segment(
                [
                    box_rect.left_top(),
                    Pos2::new(c.x - r * 0.1, box_rect.top()),
                ],
                thin,
            );
            let tip = Pos2::new(c.x + r, c.y - r);
            painter.line_segment([Pos2::new(c.x - r * 0.1, c.y + r * 0.1), tip], stroke);
            painter.line_segment([tip, Pos2::new(tip.x - s * 0.22, tip.y)], stroke);
            painter.line_segment([tip, Pos2::new(tip.x, tip.y + s * 0.22)], stroke);
        }
        Icon::Eye => {
            let rx = s * 0.36;
            let ry = s * 0.22;
            let top: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = (i as f32 / 8.0) * 2.0 - 1.0;
                    Pos2::new(c.x + t * rx, c.y - (1.0 - t * t) * ry)
                })
                .collect();
            let bot: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = (i as f32 / 8.0) * 2.0 - 1.0;
                    Pos2::new(c.x + t * rx, c.y + (1.0 - t * t) * ry)
                })
                .collect();
            painter.add(egui::Shape::line(top, thin));
            painter.add(egui::Shape::line(bot, thin));
            painter.circle_filled(c, s * 0.10, color);
        }
        Icon::Check => {
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.26, c.y + s * 0.02),
                    Pos2::new(c.x - s * 0.06, c.y + s * 0.22),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.06, c.y + s * 0.22),
                    Pos2::new(c.x + s * 0.28, c.y - s * 0.20),
                ],
                stroke,
            );
        }
        Icon::Alert => {
            let h = s * 0.72;
            let w = s * 0.76;
            let pts = vec![
                Pos2::new(c.x, c.y - h * 0.5),
                Pos2::new(c.x + w * 0.5, c.y + h * 0.45),
                Pos2::new(c.x - w * 0.5, c.y + h * 0.45),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y - h * 0.12),
                    Pos2::new(c.x, c.y + h * 0.16),
                ],
                stroke,
            );
            painter.circle_filled(Pos2::new(c.x, c.y + h * 0.30), 1.1_f32, color);
        }
        Icon::Sliders => {
            let left = c.x - s * 0.34;
            let right = c.x + s * 0.34;
            let y1 = c.y - s * 0.18;
            let y2 = c.y + s * 0.18;
            painter.line_segment([Pos2::new(left, y1), Pos2::new(right, y1)], thin);
            painter.line_segment([Pos2::new(left, y2), Pos2::new(right, y2)], thin);
            painter.circle_filled(Pos2::new(c.x - s * 0.10, y1), s * 0.10, color);
            painter.circle_filled(Pos2::new(c.x + s * 0.12, y2), s * 0.10, color);
        }
    }
}

/// Allocate and paint a standalone non-interactive icon.
pub fn inline(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint(ui.painter(), rect, icon, color);
}

/// Compact clickable icon button with hover background and accessible tooltip.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> egui::Response {
    let hit = (size + 10.0).max(26.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(hit), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), hover_bg);
    }
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size));
    paint(ui.painter(), icon_rect, icon, color);
    resp.on_hover_text(tooltip)
}
