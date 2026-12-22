//! 各图片转换页共用的宽×高尺寸设置控件。

use eframe::egui::{Checkbox, DragValue, RichText, TextStyle, Ui};
use formatcube_image::SizeSpec;

use crate::theme;

pub(crate) const MIN_SIDE: u32 = 64;
pub(crate) const MAX_SIDE: u32 = 8192;

/// 绘制“宽 × 高”两个数值框和“锁定比例”开关，返回本帧是否有改动。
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

            let lock_label = RichText::new("锁定比例")
                .font(theme::regular(12.0))
                .color(theme::TEXT_SECONDARY);
            if ui.add(Checkbox::new(&mut size.keep_aspect, lock_label)).changed() {
                changed = true;
            }
        });
    });
    changed
}
