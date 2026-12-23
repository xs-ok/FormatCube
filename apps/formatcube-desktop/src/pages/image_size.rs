//! 各图片转换页共用的宽×高尺寸设置控件。

use eframe::egui::{Color32, CornerRadius, CursorIcon, DragValue, RichText, Sense, TextStyle, Ui, Vec2};
use formatcube_image::SizeSpec;

use crate::icons::{self, Glyph};
use crate::theme;

pub(crate) const MIN_SIDE: u32 = 64;
pub(crate) const MAX_SIDE: u32 = 8192;

/// 绘制“宽 × 高”两个数值框和锁比例按钮，返回本帧是否有改动。
///
/// 锁定比例时修改任意一边会按当前比例联动另一边；普通位图与矢量图都复用这一套设置。
pub(crate) fn size_fields(ui: &mut Ui, id_salt: &str, size: &mut SizeSpec) -> bool {
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.style_mut().drag_value_text_style = TextStyle::Small;

            ui.label(
                RichText::new("宽")
                    .font(theme::regular(12.0))
                    .color(theme::TEXT_SECONDARY),
            );
            let old_width = size.width;
            let old_height = size.height;
            let width_response = ui.add(
                DragValue::new(&mut size.width)
                    .range(MIN_SIDE..=MAX_SIDE)
                    .speed(1.0)
                    .suffix(" px"),
            );
            if width_response.changed() {
                changed = true;
                if size.keep_aspect && old_width > 0 && old_height > 0 {
                    let linked = (size.width as f64 * old_height as f64 / old_width as f64).round() as u32;
                    size.height = linked.clamp(MIN_SIDE, MAX_SIDE);
                }
            }

            ui.label(
                RichText::new("×")
                    .font(theme::regular(12.0))
                    .color(theme::TEXT_SECONDARY),
            );
            ui.label(
                RichText::new("高")
                    .font(theme::regular(12.0))
                    .color(theme::TEXT_SECONDARY),
            );
            let old_width = size.width;
            let old_height = size.height;
            let height_response = ui.add(
                DragValue::new(&mut size.height)
                    .range(MIN_SIDE..=MAX_SIDE)
                    .speed(1.0)
                    .suffix(" px"),
            );
            if height_response.changed() {
                changed = true;
                if size.keep_aspect && old_width > 0 && old_height > 0 {
                    let linked = (size.height as f64 * old_width as f64 / old_height as f64).round() as u32;
                    size.width = linked.clamp(MIN_SIDE, MAX_SIDE);
                }
            }

            if lock_toggle(ui, &mut size.keep_aspect) {
                changed = true;
            }
        });
    });
    changed
}

fn lock_toggle(ui: &mut Ui, locked: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let painter = ui.painter();
    let background = if *locked {
        theme::ACCENT_SOFT
    } else if response.hovered() {
        theme::SIDEBAR_BG
    } else {
        Color32::TRANSPARENT
    };
    if background != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(6), background);
    }
    let color = if *locked {
        theme::ACCENT_TEXT
    } else {
        theme::TEXT_SECONDARY
    };
    icons::paint(
        painter,
        rect.center(),
        17.0,
        if *locked { Glyph::Lock } else { Glyph::LockOpen },
        color,
    );
    let clicked = response.clicked();
    let _ = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if *locked { "解锁比例" } else { "锁定比例" });
    if clicked {
        *locked = !*locked;
        true
    } else {
        false
    }
}
