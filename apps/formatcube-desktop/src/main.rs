#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod batch;
mod color;
mod convert;
mod ico;
mod icons;
mod mp3;
mod mp4;
mod pages;
mod theme;
mod tool_settings;
mod widgets;

use std::sync::Arc;

use eframe::egui;

fn main() -> eframe::Result {
    #[allow(unused_mut)]
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("格式魔方 FormatCube")
        .with_app_id("FormatCube")
        .with_inner_size([1220.0, 840.0])
        .with_min_inner_size([1020.0, 700.0])
        .with_icon(Arc::new(app_icon()));
    // 仅开发截图时用于检查最小尺寸下的布局，例如 FORMATCUBE_PREVIEW_SIZE=1020x700。
    #[cfg(feature = "screenshot")]
    if let Ok(size) = std::env::var("FORMATCUBE_PREVIEW_SIZE") {
        if let Some((width, height)) = size.split_once('x') {
            if let (Ok(width), Ok(height)) = (width.trim().parse::<f32>(), height.trim().parse::<f32>()) {
                viewport = viewport.with_inner_size([width, height]);
            }
        }
    }
    // 启用 screenshot 特性时会在下方重新赋值 renderer，其余构建不需要 mut。
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    // 截图特性只在开发时启用：强制走支持 EFRAME_SCREENSHOT_TO 的 Glow 后端。
    #[cfg(feature = "screenshot")]
    {
        options.renderer = eframe::Renderer::Glow;
    }
    eframe::run_native(
        "格式魔方 FormatCube",
        options,
        Box::new(|cc| Ok(Box::new(app::FormatCubeApp::new(cc)))),
    )
}

/// 程序图标：由 `assets/logo.svg` 栅格化得到的 256×256 PNG，与侧边栏使用同一个新标志。
fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../../../assets/icon.png"))
        .expect("内置的 FormatCube 图标应当可以解码")
        .to_rgba8();
    egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}
