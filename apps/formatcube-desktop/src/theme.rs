//! 灰白主题的配色、字体与全局样式。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    ThemePreference, Vec2,
};
use formatcube_core::{Category, FileKind};

use crate::icons::Glyph;

// ── 基础灰白 ──────────────────────────────────────────────────────────────
pub const BG: Color32 = Color32::from_rgb(0xF5, 0xF6, 0xF8);
pub const SIDEBAR_BG: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF1);
pub const CARD: Color32 = Color32::WHITE;
pub const BORDER: Color32 = Color32::from_rgb(0xE2, 0xE5, 0xE9);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0xCB, 0xD1, 0xD8);
pub const HOVER_BG: Color32 = Color32::from_rgb(0xDF, 0xE3, 0xE8);
pub const TEXT: Color32 = Color32::from_rgb(0x1E, 0x23, 0x29);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x56, 0x60, 0x6C);
pub const MUTED: Color32 = Color32::from_rgb(0x88, 0x92, 0x9E);
pub const PLANNED: Color32 = Color32::from_rgb(0x8C, 0x95, 0xA1);

// ── 主强调色：墨灰 ────────────────────────────────────────────────────────
pub const ACCENT: Color32 = Color32::from_rgb(0x2D, 0x35, 0x40);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x22, 0x29, 0x32);
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(0x16, 0x1B, 0x22);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xE2, 0xE6, 0xEB);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x2B, 0x33, 0x3E);
pub const ON_ACCENT: Color32 = Color32::WHITE;
pub const ON_ACCENT_MUTED: Color32 = Color32::from_rgb(0xC2, 0xCA, 0xD4);

/// 标志的四块灰度“魔方面”。
pub const LOGO_SHADES: [Color32; 4] = [
    Color32::from_rgb(0x2D, 0x35, 0x40),
    Color32::from_rgb(0x6E, 0x7A, 0x88),
    Color32::from_rgb(0xA3, 0xAD, 0xB8),
    Color32::from_rgb(0xD2, 0xD8, 0xDF),
];

// ── 小面积语义色（只用于成功 / 失败状态） ──────────────────────────────────
pub const SUCCESS: Color32 = Color32::from_rgb(0x2E, 0x7D, 0x5B);
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(0xE6, 0xF1, 0xEB);
pub const DANGER: Color32 = Color32::from_rgb(0xB0, 0x44, 0x36);
pub const DANGER_SOFT: Color32 = Color32::from_rgb(0xFA, 0xEB, 0xE8);
pub const DANGER_BORDER: Color32 = Color32::from_rgb(0xEF, 0xCF, 0xC9);

// ── 中性提示条 ────────────────────────────────────────────────────────────
pub const NOTICE_BG: Color32 = Color32::from_rgb(0xF0, 0xF2, 0xF5);
pub const NOTICE_BORDER: Color32 = Color32::from_rgb(0xDD, 0xE2, 0xE8);
pub const NOTICE_TEXT: Color32 = Color32::from_rgb(0x44, 0x4F, 0x5D);

/// 常规字重。
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// 粗体字族（由系统的微软雅黑粗体提供）。
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("fc-bold".into()))
}

/// 分类对应的（图标前景色，图标底色）。灰白主题下统一为墨灰。
pub const fn category_palette(_category: Category) -> (Color32, Color32) {
    (ACCENT_TEXT, ACCENT_SOFT)
}

pub const fn category_glyph(category: Category) -> Glyph {
    match category {
        Category::Image => Glyph::Image,
        Category::Media => Glyph::Media,
        Category::Document => Glyph::Document,
    }
}

/// 文件类型对应的（前景色，底色）。灰白主题下统一为墨灰。
pub const fn kind_palette(_kind: FileKind) -> (Color32, Color32) {
    (ACCENT_TEXT, ACCENT_SOFT)
}

/// 一次性安装字体、主题与控件样式。
pub fn install(ctx: &Context) {
    install_fonts(ctx);
    ctx.set_theme(ThemePreference::Light);
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.10;
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
        style.spacing.interact_size = Vec2::new(40.0, 34.0);
        style.spacing.combo_width = 170.0;
        style.spacing.slider_width = 200.0;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = true;

        style.text_styles.insert(TextStyle::Body, regular(14.0));
        style.text_styles.insert(TextStyle::Button, bold(14.0));
        style.text_styles.insert(TextStyle::Small, regular(12.0));
        style.text_styles.insert(TextStyle::Heading, bold(26.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.0));

        let v = &mut style.visuals;
        v.dark_mode = false;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = CARD;
        v.faint_bg_color = Color32::from_rgb(0xF0, 0xF2, 0xF5);
        v.hyperlink_color = ACCENT_TEXT;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.slider_trailing_fill = true;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
        w.noninteractive.corner_radius = CornerRadius::same(10);

        // 滑块轨道与手柄使用 bg_fill，因此保持中性灰；按钮底色用 weak_bg_fill。
        w.inactive.bg_fill = Color32::from_rgb(0xD8, 0xDE, 0xE5);
        w.inactive.weak_bg_fill = CARD;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = CornerRadius::same(9);

        w.hovered.bg_fill = ACCENT;
        w.hovered.weak_bg_fill = Color32::from_rgb(0xF1, 0xF3, 0xF6);
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.corner_radius = CornerRadius::same(9);
        w.hovered.expansion = 1.0;

        w.active.bg_fill = ACCENT;
        w.active.weak_bg_fill = ACCENT_SOFT;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.corner_radius = CornerRadius::same(9);
        w.active.expansion = 0.0;

        w.open.bg_fill = Color32::from_rgb(0xD8, 0xDE, 0xE5);
        w.open.weak_bg_fill = Color32::from_rgb(0xF1, 0xF3, 0xF6);
        w.open.bg_stroke = Stroke::new(1.0, ACCENT);
        w.open.fg_stroke = Stroke::new(1.0, TEXT);
        w.open.corner_radius = CornerRadius::same(9);
    });
}

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir = fonts_dir();

    let cjk_name = "fc-cjk".to_owned();
    let mut has_cjk = false;
    if let Some(bytes) = read_first(&dir, &["msyh.ttc", "Deng.ttf", "simhei.ttf", "NotoSansSC-VF.ttf"]) {
        fonts
            .font_data
            .insert(cjk_name.clone(), Arc::new(FontData::from_owned(bytes)));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, cjk_name.clone());
        }
        has_cjk = true;
    }

    // 单独的粗体字族，用于标题与按钮。
    let bold_family = FontFamily::Name("fc-bold".into());
    let mut bold_chain: Vec<String> = Vec::new();
    if let Some(bytes) = read_first(&dir, &["msyhbd.ttc", "Dengb.ttf", "simhei.ttf"]) {
        let bold_name = "fc-cjk-bold".to_owned();
        fonts
            .font_data
            .insert(bold_name.clone(), Arc::new(FontData::from_owned(bytes)));
        bold_chain.push(bold_name);
    }
    if has_cjk {
        bold_chain.push(cjk_name);
    }
    if let Some(proportional) = fonts.families.get(&FontFamily::Proportional) {
        for name in proportional {
            if !bold_chain.contains(name) {
                bold_chain.push(name.clone());
            }
        }
    }
    fonts.families.insert(bold_family, bold_chain);

    ctx.set_fonts(fonts);
}

fn fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

fn read_first(dir: &Path, names: &[&str]) -> Option<Vec<u8>> {
    names.iter().find_map(|name| std::fs::read(dir.join(name)).ok())
}
