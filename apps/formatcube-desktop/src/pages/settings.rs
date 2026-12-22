//! 设置：外部程序探测、手动路径、下载入口与关于软件。

use std::path::{Path, PathBuf};

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
};
use formatcube_core::ToolProbe;

use crate::app::{FormatCubeApp, ToolState};
use crate::theme;
use crate::widgets::{self, BannerKind};

const FFMPEG_DOWNLOAD_URL: &str = "https://ffmpeg.org/download.html";
const LIBREOFFICE_DOWNLOAD_URL: &str = "https://www.libreoffice.org/download/download-libreoffice/";
const GITHUB_REPO_URL: &str = "https://github.com/xs-ok/FormatCube";
const CNB_REPO_URL: &str = "https://cnb.cool/xsok/FormatCube";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolKind {
    Ffmpeg,
    LibreOffice,
}

enum SettingsAction {
    Refresh,
    Pick(ToolKind),
    Download(ToolKind),
    Reset(ToolKind),
    OpenGithub,
    OpenCnb,
}

impl FormatCubeApp {
    pub(crate) fn settings_page(&mut self, ui: &mut Ui) {
        let mut actions = Vec::new();
        let notice = self.settings_notice.clone();
        let notice_warning = self.settings_notice_warning;
        let ffmpeg_manual = manual_active(&self.tool_overrides.ffmpeg, &self.tools.ffmpeg);
        let soffice_manual = manual_active(&self.tool_overrides.soffice, &self.tools.soffice);
        let ffmpeg_probe = &self.tools.ffmpeg;
        let soffice_probe = &self.tools.soffice;
        let cnb_logo = self.cnb_logo.as_ref();
        let github_logo = self.github_logo.as_ref();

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
                        actions.push(SettingsAction::Refresh);
                    }
                });
            });
            ui.add_space(8.0);
            tool_card(
                ui,
                "FFmpeg",
                "FF",
                "音视频转码、转封装与 GIF 输出。",
                ffmpeg_probe,
                ffmpeg_manual,
                theme::ACCENT_TEXT,
                theme::ACCENT_SOFT,
                ToolKind::Ffmpeg,
                &mut actions,
            );
            ui.add_space(12.0);
            tool_card(
                ui,
                "LibreOffice",
                "LO",
                "Word、Excel、PowerPoint 等文档的版式转换。",
                soffice_probe,
                soffice_manual,
                theme::ACCENT_TEXT,
                theme::ACCENT_SOFT,
                ToolKind::LibreOffice,
                &mut actions,
            );

            if let Some(text) = &notice {
                ui.add_space(16.0);
                widgets::notice_banner(
                    ui,
                    text,
                    if notice_warning {
                        BannerKind::Warning
                    } else {
                        BannerKind::Info
                    },
                );
            }

            ui.add_space(22.0);
            ui.label(
                RichText::new("关于软件")
                    .font(theme::bold(17.0))
                    .color(theme::TEXT),
            );
            ui.add_space(8.0);
            about_card(ui, github_logo, cnb_logo, &mut actions);
            ui.add_space(24.0);
        });

        let had_actions = !actions.is_empty();
        for action in actions {
            match action {
                SettingsAction::Refresh => {
                    self.tools = ToolState::detect_with(&self.tool_overrides);
                    self.hardware_probes = None;
                    self.hardware_receiver = None;
                    self.settings_notice = None;
                    self.settings_notice_warning = false;
                }
                SettingsAction::Pick(kind) => self.pick_tool_path(kind),
                SettingsAction::Download(kind) => self.open_tool_download(kind),
                SettingsAction::Reset(kind) => self.reset_tool_override(kind),
                SettingsAction::OpenGithub => self.open_repo(GITHUB_REPO_URL),
                SettingsAction::OpenCnb => self.open_repo(CNB_REPO_URL),
            }
        }
        if had_actions {
            ui.ctx().request_repaint();
        }
    }

    fn pick_tool_path(&mut self, kind: ToolKind) {
        let title = match kind {
            ToolKind::Ffmpeg => "选择 FFmpeg 程序 ffmpeg.exe",
            ToolKind::LibreOffice => "选择 LibreOffice 程序 soffice.exe",
        };
        let picked = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("可执行文件 (*.exe)", &["exe"])
            .pick_file();
        let Some(path) = picked else {
            return;
        };

        match kind {
            ToolKind::Ffmpeg => {
                if !is_named_exe(&path, "ffmpeg") {
                    self.set_settings_notice("请选择 FFmpeg 程序文件 ffmpeg.exe。", true);
                    return;
                }
                if formatcube_media::ffprobe_path(&path).is_none() {
                    self.set_settings_notice(
                        "所选目录中没有找到 ffprobe.exe，请选择包含 ffprobe.exe 的 FFmpeg 目录中的 ffmpeg.exe。",
                        true,
                    );
                    return;
                }
                self.tool_overrides.ffmpeg = Some(path);
                self.hardware_probes = None;
                self.hardware_receiver = None;
            }
            ToolKind::LibreOffice => {
                if !is_named_exe(&path, "soffice") {
                    self.set_settings_notice("请选择 LibreOffice 程序文件 soffice.exe。", true);
                    return;
                }
                self.tool_overrides.soffice = Some(path);
            }
        }

        self.tools = ToolState::detect_with(&self.tool_overrides);
        match self.tool_overrides.save() {
            Ok(()) => {
                self.settings_notice = None;
                self.settings_notice_warning = false;
            }
            Err(error) => {
                self.set_settings_notice(&format!("路径已应用，但保存设置失败：{error}"), true);
            }
        }
    }

    fn reset_tool_override(&mut self, kind: ToolKind) {
        match kind {
            ToolKind::Ffmpeg => {
                self.tool_overrides.ffmpeg = None;
                self.hardware_probes = None;
                self.hardware_receiver = None;
            }
            ToolKind::LibreOffice => self.tool_overrides.soffice = None,
        }
        self.tools = ToolState::detect_with(&self.tool_overrides);
        match self.tool_overrides.save() {
            Ok(()) => {
                self.settings_notice = None;
                self.settings_notice_warning = false;
            }
            Err(error) => {
                self.set_settings_notice(&format!("已恢复自动检测，但保存设置失败：{error}"), true);
            }
        }
    }

    fn open_tool_download(&mut self, kind: ToolKind) {
        let (url, message) = match kind {
            ToolKind::Ffmpeg => (
                FFMPEG_DOWNLOAD_URL,
                "已打开 FFmpeg 官方下载页面。下载并解压后，点击「选择路径…」指定 ffmpeg.exe；同目录还需要 ffprobe.exe。",
            ),
            ToolKind::LibreOffice => (
                LIBREOFFICE_DOWNLOAD_URL,
                "已打开 LibreOffice 官方下载页面。安装后点击「选择路径…」指定 soffice.exe。",
            ),
        };
        if open_url(url) {
            self.set_settings_notice(message, false);
        } else {
            self.set_settings_notice(&format!("无法自动打开浏览器，请手动访问：{url}"), true);
        }
    }

    fn open_repo(&mut self, url: &str) {
        if !open_url(url) {
            self.set_settings_notice(&format!("无法自动打开浏览器，请手动访问：{url}"), true);
        }
    }

    fn set_settings_notice(&mut self, text: &str, warning: bool) {
        self.settings_notice = Some(text.to_owned());
        self.settings_notice_warning = warning;
    }
}

fn manual_active(override_path: &Option<PathBuf>, probe: &ToolProbe) -> bool {
    match (override_path.as_ref(), probe.found.as_ref()) {
        (Some(custom), Some(found)) => custom == found,
        _ => false,
    }
}

fn is_named_exe(path: &Path, stem: &str) -> bool {
    path.file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(stem))
}

fn open_url(url: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd.exe")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .is_ok()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn tool_card(
    ui: &mut Ui,
    name: &str,
    monogram: &str,
    description: &str,
    probe: &ToolProbe,
    manual: bool,
    fg: Color32,
    soft: Color32,
    kind: ToolKind,
    actions: &mut Vec<SettingsAction>,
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
                            if manual {
                                widgets::badge(ui, "已手动指定", theme::ACCENT_TEXT, theme::ACCENT_SOFT);
                            } else {
                                widgets::badge(ui, "已检测到", theme::SUCCESS, theme::SUCCESS_SOFT);
                            }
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
                        .truncate()
                        .show_tooltip_when_elided(false),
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
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let pick_label = if manual {
                    "更换路径…"
                } else {
                    "选择路径…"
                };
                if widgets::soft_button(ui, pick_label, 0.0).clicked() {
                    actions.push(SettingsAction::Pick(kind));
                }
                let download =
                    widgets::soft_button(ui, "下载", 0.0).on_hover_text("在浏览器中打开官方下载页面");
                if download.clicked() {
                    actions.push(SettingsAction::Download(kind));
                }
                if manual && widgets::text_button(ui, "恢复自动检测", theme::TEXT_SECONDARY).clicked() {
                    actions.push(SettingsAction::Reset(kind));
                }
            });
        });
}

fn about_card(
    ui: &mut Ui,
    github_logo: Option<&TextureHandle>,
    cnb_logo: Option<&TextureHandle>,
    actions: &mut Vec<SettingsAction>,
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
                ui.label(
                    RichText::new("格式魔方 FormatCube")
                        .font(theme::bold(15.5))
                        .color(theme::TEXT),
                );
                ui.add_space(2.0);
                widgets::badge(
                    ui,
                    &format!("v{}", env!("CARGO_PKG_VERSION")),
                    theme::ACCENT_TEXT,
                    theme::ACCENT_SOFT,
                );
            });
            ui.label(
                RichText::new("简洁易用的本地格式转换工具。")
                    .font(theme::regular(12.5))
                    .color(theme::MUTED),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if repo_button(ui, github_logo, "GitHub 仓库", 150.0).clicked() {
                    actions.push(SettingsAction::OpenGithub);
                }
                if repo_button(ui, cnb_logo, "CNB 仓库", 150.0).clicked() {
                    actions.push(SettingsAction::OpenCnb);
                }
            });
            ui.add_space(2.0);
            ui.label(
                RichText::new("MIT 许可")
                    .font(theme::regular(11.5))
                    .color(theme::MUTED),
            );
        });
}

fn repo_button(
    ui: &mut Ui,
    texture: Option<&TextureHandle>,
    label: &str,
    width: f32,
) -> eframe::egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(10),
        if hovered { theme::ACCENT_SOFT } else { theme::CARD },
        Stroke::new(
            1.0,
            if hovered {
                theme::ACCENT
            } else {
                theme::BORDER_STRONG
            },
        ),
        StrokeKind::Inside,
    );

    let icon_height = 18.0;
    let icon_width = texture
        .map(|texture| {
            let size = texture.resolution();
            icon_height * size[0] as f32 / size[1].max(1) as f32
        })
        .unwrap_or(0.0);
    let gap = if texture.is_some() { 8.0 } else { 0.0 };
    let text_galley = painter.layout_no_wrap(label.to_owned(), theme::regular(13.0), theme::TEXT);
    let total_width = icon_width + gap + text_galley.size().x;
    let start_x = rect.center().x - total_width / 2.0;

    if let Some(texture) = texture {
        let icon_rect = Rect::from_center_size(
            Pos2::new(start_x + icon_width / 2.0, rect.center().y),
            Vec2::new(icon_width, icon_height),
        );
        painter.image(
            texture.id(),
            icon_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.galley(
        Pos2::new(
            start_x + icon_width + gap,
            rect.center().y - text_galley.size().y / 2.0,
        ),
        text_galley,
        theme::TEXT,
    );

    response.on_hover_cursor(CursorIcon::PointingHand)
}
