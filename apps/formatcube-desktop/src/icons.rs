//! 全部图标都用 egui 的 Painter 直接绘制，不依赖 emoji 或图标字体。

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Grid,
    Image,
    Media,
    Audio,
    Document,
    Sliders,
    Upload,
    Clock,
    Info,
    Lock,
    LockOpen,
    ChevronDown,
    ChevronRight,
}

/// 在 `center` 处绘制一个边长为 `size` 的线条图标。
pub fn paint(painter: &Painter, center: Pos2, size: f32, glyph: Glyph, color: Color32) {
    let s = size;
    let p = |x: f32, y: f32| center + vec2(x * s, y * s);
    let stroke = Stroke::new((s * 0.085).clamp(1.3, 2.1), color);

    match glyph {
        Glyph::Grid => {
            let tile = s * 0.36;
            for dy in [-0.24_f32, 0.24] {
                for dx in [-0.24_f32, 0.24] {
                    let rect = Rect::from_center_size(p(dx, dy), Vec2::splat(tile));
                    painter.rect_filled(rect, CornerRadius::same((s * 0.1) as u8), color);
                }
            }
        }
        Glyph::Image => {
            let rect = Rect::from_center_size(center, vec2(s * 0.92, s * 0.82));
            painter.rect_stroke(
                rect,
                CornerRadius::same((s * 0.17) as u8),
                stroke,
                eframe::egui::StrokeKind::Inside,
            );
            painter.circle_filled(p(-0.2, -0.14), s * 0.085, color);
            painter.add(Shape::line(
                vec![
                    p(-0.34, 0.25),
                    p(-0.07, -0.01),
                    p(0.06, 0.11),
                    p(0.16, 0.02),
                    p(0.35, 0.21),
                ],
                stroke,
            ));
        }
        Glyph::Media => {
            painter.add(Shape::convex_polygon(
                vec![p(-0.22, -0.3), p(0.34, 0.0), p(-0.22, 0.3)],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::Audio => {
            painter.circle_filled(p(-0.18, 0.27), s * 0.14, color);
            painter.circle_filled(p(0.22, 0.2), s * 0.14, color);
            painter.line_segment(
                [p(-0.05, 0.26), p(-0.05, -0.3)],
                Stroke::new(stroke.width * 1.25, color),
            );
            painter.line_segment(
                [p(0.35, 0.19), p(0.35, -0.38)],
                Stroke::new(stroke.width * 1.25, color),
            );
            painter.add(Shape::line(
                vec![p(-0.05, -0.3), p(0.35, -0.38)],
                Stroke::new(stroke.width * 2.2, color),
            ));
        }
        Glyph::Document => {
            let rect = Rect::from_center_size(center, vec2(s * 0.68, s * 0.88));
            painter.rect_stroke(
                rect,
                CornerRadius::same((s * 0.12) as u8),
                stroke,
                eframe::egui::StrokeKind::Inside,
            );
            for (y, x1) in [(-0.13, 0.19), (0.04, 0.19), (0.21, 0.06)] {
                painter.line_segment([p(-0.19, y), p(x1, y)], stroke);
            }
        }
        Glyph::Sliders => {
            for (y, knob) in [(-0.27, -0.14), (0.0, 0.2), (0.27, -0.22)] {
                painter.line_segment([p(-0.42, y), p(0.42, y)], stroke);
                painter.circle_filled(p(knob, y), s * 0.1, color);
            }
        }
        Glyph::Upload => {
            painter.add(Shape::line(
                vec![p(0.0, 0.3), p(0.0, -0.28)],
                Stroke::new(stroke.width * 1.1, color),
            ));
            painter.add(Shape::line(
                vec![p(-0.22, -0.06), p(0.0, -0.29), p(0.22, -0.06)],
                Stroke::new(stroke.width * 1.1, color),
            ));
            painter.add(Shape::line(
                vec![p(-0.4, 0.1), p(-0.4, 0.36), p(0.4, 0.36), p(0.4, 0.1)],
                Stroke::new(stroke.width * 1.1, color),
            ));
        }
        Glyph::Clock => {
            painter.circle_stroke(center, s * 0.42, stroke);
            painter.line_segment([center, p(0.0, -0.23)], stroke);
            painter.line_segment([center, p(0.16, 0.08)], stroke);
        }
        Glyph::Info => {
            painter.circle_stroke(center, s * 0.42, stroke);
            painter.circle_filled(p(0.0, -0.2), s * 0.06, color);
            painter.line_segment([p(0.0, -0.02), p(0.0, 0.24)], stroke);
        }
        // 锁与解锁图标参考 Tabler Icons（MIT）。
        Glyph::Lock | Glyph::LockOpen => {
            let body = Rect::from_min_max(p(-7.0 / 24.0, -1.0 / 24.0), p(7.0 / 24.0, 9.0 / 24.0));
            painter.rect_stroke(
                body,
                CornerRadius::same((s * 0.085).round() as u8),
                stroke,
                eframe::egui::StrokeKind::Inside,
            );
            let locked = matches!(glyph, Glyph::Lock);
            let arc_center = p(0.0, if locked { -5.0 / 24.0 } else { -6.0 / 24.0 });
            let radius = s * 4.0 / 24.0;
            let mut shackle = vec![p(-4.0 / 24.0, -1.0 / 24.0), arc_center - Vec2::new(radius, 0.0)];
            for step in 0..=12 {
                let angle = std::f32::consts::PI + std::f32::consts::PI * step as f32 / 12.0;
                shackle.push(arc_center + Vec2::new(radius * angle.cos(), radius * angle.sin()));
            }
            if locked {
                shackle.push(p(4.0 / 24.0, -1.0 / 24.0));
            }
            painter.add(Shape::line(shackle, stroke));
            painter.circle_stroke(p(0.0, 4.0 / 24.0), s / 24.0, stroke);
        }
        Glyph::ChevronDown => {
            painter.add(Shape::line(
                vec![p(-0.3, -0.14), p(0.0, 0.16), p(0.3, -0.14)],
                stroke,
            ));
        }
        Glyph::ChevronRight => {
            painter.add(Shape::line(
                vec![p(-0.14, -0.3), p(0.16, 0.0), p(-0.14, 0.3)],
                stroke,
            ));
        }
    }
}

/// 品牌标志：四块颜色不同的“魔方小方块”。
pub fn paint_logo(painter: &Painter, rect: Rect) {
    let gap = rect.width() * 0.09;
    let tile = (rect.width() - gap) / 2.0;
    let radius = CornerRadius::same((tile * 0.3).round() as u8);
    for (i, color) in theme::LOGO_SHADES.into_iter().enumerate() {
        let min = rect.min + vec2((i % 2) as f32 * (tile + gap), (i / 2) as f32 * (tile + gap));
        painter.rect_filled(Rect::from_min_size(min, Vec2::splat(tile)), radius, color);
    }
}
