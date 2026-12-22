//! 自绘的通用控件：导航行、按钮、拖放区、文件行、分类卡片等。

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Galley, Label, Layout, Margin, Pos2,
    Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
    text::{LayoutJob, TextFormat},
};
use formatcube_core::{Category, Stage, TargetEntry, category_targets};

use crate::app::FileItem;
use crate::icons::{self, Glyph};
use crate::theme;

// ── 布局辅助 ──────────────────────────────────────────────────────────────

/// 在可用宽度内居中放置一列，最大宽度为 `max_width`。
pub fn centered<R>(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let available = ui.available_width();
    let width = available.min(max_width);
    let pad = ((available - width) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}

/// 圆角胶囊标签，用于标题旁的阶段徽标。
pub fn badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::regular(11.5), fg);
    let size = Vec2::new(galley.size().x + 14.0, galley.size().y + 2.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(20), bg);
    painter.galley(
        Pos2::new(rect.left() + 7.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
}

/// 一个可点击的背景色色块；选中时带墨灰外圈。
pub fn color_swatch(ui: &mut Ui, rgb: [u8; 3], selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let painter = ui.painter();
    let inner = rect.shrink(3.0);
    let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let border = if selected {
        theme::ACCENT
    } else {
        theme::BORDER_STRONG
    };
    painter.rect(
        inner,
        CornerRadius::same(6),
        color,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.5, theme::ACCENT),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, theme::BORDER_STRONG),
            StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// 画一个当前颜色的色块，一级入口与二级面板共用同一套样式。
pub fn paint_color_chip(painter: &egui::Painter, rect: Rect, rgb: [u8; 3], border: Color32) {
    let radius = CornerRadius::same((rect.width() * 0.24).round().clamp(4.0, 14.0) as u8);
    painter.rect(
        rect,
        radius,
        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
}

/// 只读的当前颜色预览色块。
pub fn color_preview(ui: &mut Ui, rgb: [u8; 3], size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_color_chip(ui.painter(), rect, rgb, theme::BORDER_STRONG);
    response
}

/// 一级入口：只显示“透明背景颜色”和当前颜色色块，点击后展开二级面板。
pub fn color_setting_row(ui: &mut Ui, rgb: [u8; 3], open: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(8), theme::BG);
    }
    painter.text(
        Pos2::new(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        "透明背景颜色",
        theme::regular(12.5),
        theme::TEXT_SECONDARY,
    );
    let chip_rect =
        Rect::from_center_size(Pos2::new(rect.right() - 44.0, rect.center().y), Vec2::splat(24.0));
    paint_color_chip(painter, chip_rect, rgb, theme::BORDER_STRONG);
    icons::paint(
        painter,
        Pos2::new(rect.right() - 12.0, rect.center().y),
        10.0,
        if open {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        },
        theme::MUTED,
    );
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("展开或收起颜色设置")
}

/// 内联分段选择器，用于替代会遮挡下方内容的下拉菜单。
/// 返回 true 表示选中项发生了变化。
pub fn segmented(ui: &mut Ui, id_salt: &str, labels: &[&str], selected: &mut usize) -> bool {
    segmented_with_tooltips(ui, id_salt, labels, &[], selected)
}

/// 与 [`segmented`] 相同，但可为每个选项提供悬停说明。
pub fn segmented_with_tooltips(
    ui: &mut Ui,
    id_salt: &str,
    labels: &[&str],
    tooltips: &[&str],
    selected: &mut usize,
) -> bool {
    let width = ui.available_width();
    let height = 34.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(10),
        theme::BG,
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    let count = labels.len() as f32;
    let gap = 2.0;
    let inner_pad = 2.0;
    let seg_width = (width - inner_pad * 2.0 - gap * (count - 1.0)) / count;
    let mut changed = false;
    for (index, label) in labels.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + inner_pad + index as f32 * (seg_width + gap),
                rect.top() + inner_pad,
            ),
            Vec2::new(seg_width, height - inner_pad * 2.0),
        );
        let response = ui.interact(
            seg_rect,
            ui.scope_id().with(("segmented", id_salt, index)),
            Sense::click(),
        );
        let is_selected = *selected == index;
        if is_selected {
            painter.rect_filled(seg_rect, CornerRadius::same(8), theme::ACCENT);
        } else if response.hovered() {
            painter.rect_filled(seg_rect, CornerRadius::same(8), theme::HOVER_BG);
        }
        let color = if is_selected {
            theme::ON_ACCENT
        } else {
            theme::TEXT_SECONDARY
        };
        painter.text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            *label,
            theme::regular(12.5),
            color,
        );
        if response.clicked() && !is_selected {
            *selected = index;
            changed = true;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if let Some(tooltip) = tooltips.get(index).filter(|tooltip| !tooltip.is_empty()) {
            let _ = response.on_hover_text(*tooltip);
        }
    }
    changed
}

/// 小型开关，用于硬件加速这类布尔选项。
pub fn toggle_switch(ui: &mut Ui, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    let painter = ui.painter();
    let track = if on {
        theme::ACCENT
    } else {
        Color32::from_rgb(0xC9, 0xD0, 0xD8)
    };
    painter.rect_filled(rect, CornerRadius::same(11), track);
    let knob_x = if on {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), 8.0, Color32::WHITE);
    if response.hovered() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(11),
            Stroke::new(1.0, if on { theme::ACCENT } else { theme::BORDER_STRONG }),
            StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

// ── 提示条 ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Info,
    Warning,
}

pub fn notice_banner(ui: &mut Ui, text: &str, kind: BannerKind) {
    let (bg, border, fg) = match kind {
        BannerKind::Info => (theme::NOTICE_BG, theme::NOTICE_BORDER, theme::DANGER),
        BannerKind::Warning => (theme::DANGER_SOFT, theme::DANGER_BORDER, theme::DANGER),
    };
    let width = ui.available_width();
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(13, 9))
        .show(ui, |ui| {
            ui.set_width((width - 28.0).max(40.0));
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                icons::paint(ui.painter(), icon_rect.center(), 15.0, Glyph::Info, fg);
                ui.add_space(1.0);
                ui.add(Label::new(RichText::new(text).font(theme::regular(13.0)).color(fg)).wrap());
            });
        });
}

// ── 按钮 ──────────────────────────────────────────────────────────────────

/// 墨灰主按钮。`enabled == false` 时呈禁用样式。
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool, min_width: f32) -> Response {
    let font = theme::bold(15.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
    let width = (galley.size().x + 52.0).max(min_width).max(120.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 46.0), sense);

    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, fg) = if !enabled {
        (
            Color32::from_rgb(0xE7, 0xEA, 0xEE),
            Color32::from_rgb(0x9A, 0xA3, 0xAE),
        )
    } else if pressed {
        (theme::ACCENT_PRESSED, Color32::WHITE)
    } else if hovered {
        (theme::ACCENT_HOVER, Color32::WHITE)
    } else {
        (theme::ACCENT, Color32::WHITE)
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), fill);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, fg);

    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// 白底描边的次级按钮。
pub fn soft_button(ui: &mut Ui, text: &str, min_width: f32) -> Response {
    let font = theme::regular(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme::TEXT);
    let width = (galley.size().x + 32.0).max(min_width).max(60.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let (fill, border) = if pressed {
        (theme::ACCENT_SOFT, theme::ACCENT)
    } else if hovered {
        (Color32::from_rgb(0xF6, 0xF8, 0xFA), theme::ACCENT)
    } else {
        (theme::CARD, theme::BORDER_STRONG)
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(9),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, theme::TEXT);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// 只有文字、没有边框的小按钮，例如“清空”。
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let font = theme::regular(12.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), color);
    let width = galley.size().x + 16.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), theme::ACCENT_SOFT);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

// ── 拖放区 ────────────────────────────────────────────────────────────────

pub struct DropZone<'a> {
    pub height: f32,
    pub title: &'a str,
    pub hint: &'a str,
    pub glyph: Glyph,
    /// 正在把文件拖到窗口上方时为 true。
    pub active: bool,
}

pub fn drop_zone(ui: &mut Ui, spec: DropZone<'_>) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, spec.height), Sense::click());
    let hovered = response.hovered();
    let highlight = hovered || spec.active;
    let compact = spec.height < 140.0;

    let bg = if highlight {
        Color32::from_rgb(0xFB, 0xFC, 0xFD)
    } else {
        theme::CARD
    };
    let border = if highlight {
        theme::ACCENT
    } else {
        theme::BORDER_STRONG
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(18),
        bg,
        Stroke::new(if highlight { 1.6 } else { 1.2 }, border),
        StrokeKind::Inside,
    );

    let icon_box = if compact { 32.0 } else { 46.0 };
    let title_size = if compact { 15.0 } else { 17.5 };
    let hint_size = if compact { 12.0 } else { 13.0 };
    let title_h = title_size * 1.5;
    let hint_h = hint_size * 1.6;
    let gap1 = if compact { 7.0 } else { 12.0 };
    let gap2 = if compact { 2.0 } else { 5.0 };
    let total = icon_box + gap1 + title_h + gap2 + hint_h;
    let top = rect.center().y - total / 2.0;

    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, top + icon_box / 2.0),
        Vec2::splat(icon_box),
    );
    painter.rect_filled(
        icon_rect,
        CornerRadius::same((icon_box * 0.3) as u8),
        theme::ACCENT_SOFT,
    );
    icons::paint(
        painter,
        icon_rect.center(),
        icon_box * 0.56,
        spec.glyph,
        theme::ACCENT,
    );
    painter.text(
        Pos2::new(rect.center().x, top + icon_box + gap1 + title_h / 2.0),
        Align2::CENTER_CENTER,
        spec.title,
        theme::bold(title_size),
        theme::TEXT,
    );
    painter.text(
        Pos2::new(
            rect.center().x,
            top + icon_box + gap1 + title_h + gap2 + hint_h / 2.0,
        ),
        Align2::CENTER_CENTER,
        spec.hint,
        theme::regular(hint_size),
        theme::TEXT_SECONDARY,
    );

    response.on_hover_cursor(CursorIcon::PointingHand)
}

// ── 侧边栏 ────────────────────────────────────────────────────────────────

pub fn nav_row(
    ui: &mut Ui,
    label: &str,
    suffix: Option<&str>,
    selected: bool,
    height: f32,
    indent: f32,
    icon: Option<Glyph>,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(12), theme::ACCENT);
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(12), theme::HOVER_BG);
    }
    let is_top_level = height >= 40.0;

    let text_color = if selected {
        theme::ON_ACCENT
    } else if suffix.is_some() {
        theme::PLANNED
    } else {
        theme::TEXT_SECONDARY
    };
    if let Some(icon) = icon {
        let icon_size = if is_top_level {
            (height * 0.4).clamp(14.0, 18.0)
        } else {
            14.0
        };
        icons::paint(
            painter,
            Pos2::new(rect.left() + indent + 9.0, rect.center().y),
            icon_size,
            icon,
            text_color,
        );
    }
    let text_left = if icon.is_some() { indent + 30.0 } else { indent };
    let label_font = if is_top_level {
        theme::bold(15.0)
    } else {
        theme::regular(14.0)
    };
    let galley = painter.layout_no_wrap(label.to_owned(), label_font, text_color);
    let text_pos = Pos2::new(rect.left() + text_left, rect.center().y - galley.size().y / 2.0);
    painter.galley(text_pos, galley.clone(), text_color);
    if let Some(suffix) = suffix {
        let suffix_color = if selected {
            theme::ON_ACCENT_MUTED
        } else {
            theme::PLANNED
        };
        let suffix_size = if is_top_level { 11.5 } else { 11.0 };
        let sg = painter.layout_no_wrap(suffix.to_owned(), theme::regular(suffix_size), suffix_color);
        let pos = Pos2::new(
            text_pos.x + galley.size().x + 1.0,
            rect.center().y - sg.size().y / 2.0 + 0.5,
        );
        painter.galley(pos, sg, suffix_color);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn category_header(ui: &mut Ui, category: Category, expanded: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(12), theme::BG);
    }
    let (fg, soft) = theme::category_palette(category);
    let tile = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 18.0),
        Vec2::splat(36.0),
    );
    painter.rect_filled(tile, CornerRadius::same(10), soft);
    icons::paint(painter, tile.center(), 21.0, theme::category_glyph(category), fg);
    painter.text(
        Pos2::new(rect.left() + 52.0, rect.center().y - 10.0),
        Align2::LEFT_CENTER,
        category.label(),
        theme::bold(15.5),
        theme::TEXT,
    );
    painter.text(
        Pos2::new(rect.left() + 52.0, rect.center().y + 11.0),
        Align2::LEFT_CENTER,
        category.subtitle(),
        theme::regular(11.5),
        theme::MUTED,
    );
    let chevron = if expanded {
        Glyph::ChevronDown
    } else {
        Glyph::ChevronRight
    };
    icons::paint(
        painter,
        Pos2::new(rect.right() - 16.0, rect.center().y),
        12.0,
        chevron,
        theme::MUTED,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn target_row(ui: &mut Ui, entry: &TargetEntry, selected: bool) -> Response {
    let suffix = (entry.stage == Stage::Planned).then_some(entry.stage.suffix());
    nav_row(
        ui,
        entry.label,
        suffix,
        selected,
        30.0,
        10.0,
        Some(target_glyph(entry)),
    )
}

/// 给侧边栏的每个子功能配一个对应类别的小图标，而不是统一的小圆点。
fn target_glyph(entry: &TargetEntry) -> Glyph {
    match entry.category {
        Category::Image => {
            if entry.output == "PDF" {
                Glyph::Document
            } else {
                Glyph::Image
            }
        }
        Category::Media => match entry.output {
            "MP3" | "WAV" => Glyph::Audio,
            "GIF" => Glyph::Image,
            _ => Glyph::Media,
        },
        Category::Document => {
            if entry.output.contains("PNG") {
                Glyph::Image
            } else {
                Glyph::Document
            }
        }
    }
}

// ── 文件行 ────────────────────────────────────────────────────────────────

pub struct RowPill<'a> {
    pub text: &'a str,
    pub fg: Color32,
    pub bg: Color32,
}

/// 绘制一行文件。返回 true 表示用户点击了移除。
pub fn file_row(
    ui: &mut Ui,
    file: &FileItem,
    index: usize,
    pill: Option<RowPill<'_>>,
    removable: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::hover());
    let painter = ui.painter();

    // 左侧格式方块
    let tile = Rect::from_min_size(
        Pos2::new(rect.left() + 2.0, rect.center().y - 19.0),
        Vec2::splat(38.0),
    );
    let (fg, soft) = theme::kind_palette(file.kind);
    painter.rect_filled(tile, CornerRadius::same(10), soft);
    let format_short: String = file.format.chars().take(4).collect();
    painter.text(
        tile.center(),
        Align2::CENTER_CENTER,
        format_short,
        theme::bold(10.0),
        fg,
    );

    // 右侧移除按钮（转换进行中不显示）
    let remove_rect =
        Rect::from_center_size(Pos2::new(rect.right() - 15.0, rect.center().y), Vec2::splat(26.0));
    let mut remove_clicked = false;
    if removable {
        let remove_response = ui
            .interact(
                remove_rect,
                ui.scope_id().with(("file-remove", index, &file.path)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("移除");
        if remove_response.hovered() {
            painter.rect_filled(remove_rect, CornerRadius::same(7), theme::HOVER_BG);
        }
        painter.text(
            remove_rect.center(),
            Align2::CENTER_CENTER,
            "×",
            theme::regular(17.0),
            if remove_response.hovered() {
                theme::TEXT
            } else {
                theme::MUTED
            },
        );
        remove_clicked = remove_response.clicked();
    }

    // 右侧状态 / 类别胶囊
    let mut text_right = if removable {
        remove_rect.left() - 8.0
    } else {
        rect.right() - 14.0
    };
    if let Some(pill) = &pill {
        let pg = painter.layout_no_wrap(pill.text.to_owned(), theme::regular(11.0), pill.fg);
        let pill_size = Vec2::new(pg.size().x + 16.0, pg.size().y + 8.0);
        let pr = Rect::from_center_size(
            Pos2::new(text_right - pill_size.x / 2.0, rect.center().y),
            pill_size,
        );
        painter.rect_filled(pr, CornerRadius::same(10), pill.bg);
        painter.galley(
            Pos2::new(
                pr.center().x - pg.size().x / 2.0,
                pr.center().y - pg.size().y / 2.0,
            ),
            pg,
            pill.fg,
        );
        text_right = pr.left() - 10.0;
    }

    // 文件名与元信息
    let text_left = tile.right() + 12.0;
    let max_width = (text_right - text_left).max(40.0);
    let name_galley = layout_truncated(painter, &file.name, theme::regular(14.5), theme::TEXT, max_width);
    painter.galley(
        Pos2::new(text_left, rect.center().y - 18.0),
        name_galley,
        theme::TEXT,
    );
    let meta = format!(
        "{} · {} · {}",
        file.format,
        file.size_label(),
        file.parent_label()
    );
    let meta_galley = layout_truncated(painter, &meta, theme::regular(12.0), theme::MUTED, max_width);
    painter.galley(
        Pos2::new(text_left, rect.center().y + 2.0),
        meta_galley,
        theme::MUTED,
    );

    remove_clicked
}

fn layout_truncated(
    painter: &egui::Painter,
    text: &str,
    font_id: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_width.max(10.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

/// 在两个文件行之间画一条细分隔线。
pub fn row_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0, theme::BORDER),
    );
}

// ── 工作台的分类卡片 ──────────────────────────────────────────────────────

pub fn category_card(ui: &mut Ui, category: Category, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 176.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(16),
        theme::CARD,
        Stroke::new(1.0, if hovered { theme::ACCENT } else { theme::BORDER }),
        StrokeKind::Inside,
    );

    let (fg, soft) = theme::category_palette(category);
    let tile = Rect::from_min_size(rect.min + Vec2::new(18.0, 18.0), Vec2::splat(36.0));
    painter.rect_filled(tile, CornerRadius::same(10), soft);
    icons::paint(painter, tile.center(), 22.0, theme::category_glyph(category), fg);
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.top() + 64.0),
        Align2::LEFT_TOP,
        category.label(),
        theme::bold(18.0),
        theme::TEXT,
    );
    let blurb = painter.layout(
        category.blurb().to_owned(),
        theme::regular(13.0),
        theme::TEXT_SECONDARY,
        width - 36.0,
    );
    painter.galley(
        Pos2::new(rect.left() + 18.0, rect.top() + 95.0),
        blurb,
        theme::TEXT_SECONDARY,
    );

    let total = category_targets(category).count();
    let ready = category_targets(category)
        .filter(|entry| entry.stage == Stage::Ready)
        .count();
    let footer = if ready > 0 {
        format!("{total} 个入口 · {ready} 个可用")
    } else {
        format!("{total} 个入口 · 待开发")
    };
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.bottom() - 16.0),
        Align2::LEFT_BOTTOM,
        footer,
        theme::regular(12.0),
        theme::MUTED,
    );
    painter.text(
        Pos2::new(rect.right() - 18.0, rect.bottom() - 16.0),
        Align2::RIGHT_BOTTOM,
        "→",
        theme::bold(16.0),
        if hovered || ready > 0 {
            theme::ACCENT
        } else {
            theme::MUTED
        },
    );

    response.on_hover_cursor(CursorIcon::PointingHand)
}
