//! 设置：展示外部程序的探测结果；路径指定与下载按钮先占位并标记“待开发”。

use eframe::egui::{
    Align, Align2, Button, Color32, CornerRadius, Frame, Label, Layout, Margin, RichText, Sense, Stroke, Ui,
    Vec2,
};
use formatcube_core::ToolProbe;

use crate::app::{FormatCubeApp, ToolState};
use crate::theme;
use crate::widgets::{self, BannerKind};

impl FormatCubeApp {
    pub(crate) fn settings_page(&mut self, ui: &mut Ui) {
        let mut refresh = false;
        widgets::centered(ui, 800.0, |ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("设置").font(theme::bold(32.0)).color(theme::TEXT));
            ui.add_space(4.0);
            ui.label(
                RichText::new("格式魔方不捆绑外部程序：优先使用电脑上已有的，也允许你自行指定路径。")
                    .font(theme::regular(15.0))
                    .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("外部程序")
                        .font(theme::bold(17.0))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::soft_button(ui, "重新检测", 0.0).clicked() {
                        refresh = true;
                    }
                });
            });
            ui.add_space(8.0);
            tool_card(
                ui,
                "FFmpeg",
                "FF",
                "音视频转码、转封装与 GIF 输出。",
                &self.tools.ffmpeg,
                theme::ACCENT_TEXT,
                theme::ACCENT_SOFT,
            );
            ui.add_space(12.0);
            tool_card(
                ui,
                "LibreOffice",
                "LO",
                "Word、Excel、PowerPoint 等文档的版式转换。",
                &self.tools.soffice,
                theme::ACCENT_TEXT,
                theme::ACCENT_SOFT,
            );
            ui.add_space(16.0);
            widgets::notice_banner(
                ui,
                "手动指定路径与「下载」按钮已经列入计划。当前版本先展示探测结果，按钮将在后续版本开放（待开发）。",
                BannerKind::Info,
            );
            ui.add_space(24.0);
            ui.label(
                RichText::new(format!(
                    "格式魔方 FormatCube · v{} · MIT 许可",
                    env!("CARGO_PKG_VERSION")
                ))
                .font(theme::regular(12.0))
                .color(theme::MUTED),
            );
            ui.add_space(24.0);
        });
        if refresh {
            self.tools = ToolState::detect();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tool_card(
    ui: &mut Ui,
    name: &str,
    monogram: &str,
    description: &str,
    probe: &ToolProbe,
    fg: Color32,
    soft: Color32,
) {
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                ui.painter().rect_filled(tile, CornerRadius::same(10), soft);
                ui.painter().text(
                    tile.center(),
                    Align2::CENTER_CENTER,
                    monogram,
                    theme::bold(12.5),
                    fg,
                );
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).font(theme::bold(15.5)).color(theme::TEXT));
                        ui.add_space(2.0);
                        if probe.is_found() {
                            widgets::badge(ui, "已检测到", theme::SUCCESS, theme::SUCCESS_SOFT);
                        } else {
                            widgets::badge(ui, "未检测到", theme::TEXT_SECONDARY, theme::SIDEBAR_BG);
                        }
                    });
                    ui.label(
                        RichText::new(description)
                            .font(theme::regular(12.5))
                            .color(theme::MUTED),
                    );
                });
            });
            ui.add_space(4.0);
            if let Some(path) = &probe.found {
                ui.horizontal(|ui| {
                    ui.add_space(50.0);
                    ui.label(
                        RichText::new("位置")
                            .font(theme::regular(12.5))
                            .color(theme::MUTED),
                    );
                    ui.add_space(4.0);
                    let text = path.display().to_string();
                    ui.add(
                        Label::new(
                            RichText::new(text.clone())
                                .font(theme::regular(12.5))
                                .color(theme::TEXT_SECONDARY),
                        )
                        .truncate(),
                    )
                    .on_hover_text(text);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(50.0);
                    ui.label(
                        RichText::new("未在 PATH 或默认安装位置找到。")
                            .font(theme::regular(12.5))
                            .color(theme::TEXT_SECONDARY),
                    );
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_enabled(
                    false,
                    Button::new(RichText::new("选择路径…（待开发）").font(theme::regular(13.0)))
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                        .corner_radius(CornerRadius::same(9)),
                );
                ui.add_enabled(
                    false,
                    Button::new(RichText::new("下载（待开发）").font(theme::regular(13.0)))
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                        .corner_radius(CornerRadius::same(9)),
                );
            });
        });
}
