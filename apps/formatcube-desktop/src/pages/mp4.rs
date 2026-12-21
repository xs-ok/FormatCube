//! “音视频 › 转为 MP4”页面：真实 FFmpeg 转换、按源文件能力显示的参数，以及显卡加速状态。

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, DragValue, Frame, Label, Layout, Margin, RichText, Sense,
    Slider, Stroke, StrokeKind, Ui, Vec2,
};
use formatcube_core::{TargetEntry, format_size};
use formatcube_media::{
    EncoderChoice, HardwareVendor, MediaInfo, Mp4Options, ToneMapCurve, VideoCodec, choose_encoder,
};

use crate::app::{FormatCubeApp, HardwareLogos};
use crate::icons::Glyph;
use crate::mp4::Mp4Status;
use crate::theme;
use crate::widgets::{self, BannerKind, DropZone, RowPill};

const MP4_SOURCE_EXTS: &[&str] = &["mkv", "webm", "mov", "avi", "flv", "wmv"];

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::regular(12.5))
            .color(theme::TEXT_SECONDARY),
    );
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn fps_label(fps: Option<f64>) -> String {
    match fps {
        Some(value) if (value - value.round()).abs() < 0.05 => format!("{value:.0} fps"),
        Some(value) => format!("{value:.2} fps"),
        None => "帧率未知".to_owned(),
    }
}

fn media_summary(info: &MediaInfo) -> String {
    let video_codec = info.video_codec.to_ascii_uppercase();
    let audio = match &info.audio_codec {
        Some(codec) => format!("音频 {}", codec.to_ascii_uppercase()),
        None => "无音频".to_owned(),
    };
    let mut summary = format!(
        "{}×{} · {} · {video_codec} · {audio}",
        info.width,
        info.height,
        fps_label(info.fps)
    );
    if info.is_hdr {
        summary.push_str(" · HDR");
    }
    summary
}

fn status_pill(status: &Mp4Status) -> RowPill<'static> {
    match status {
        Mp4Status::Pending => RowPill {
            text: "等待转换",
            fg: theme::TEXT_SECONDARY,
            bg: theme::SIDEBAR_BG,
        },
        Mp4Status::Running { .. } => RowPill {
            text: "转换中",
            fg: theme::ON_ACCENT,
            bg: theme::ACCENT,
        },
        Mp4Status::Done { .. } => RowPill {
            text: "已完成",
            fg: theme::SUCCESS,
            bg: theme::SUCCESS_SOFT,
        },
        Mp4Status::Failed { .. } => RowPill {
            text: "失败",
            fg: theme::DANGER,
            bg: theme::DANGER_SOFT,
        },
        Mp4Status::Cancelled => RowPill {
            text: "已取消",
            fg: theme::TEXT_SECONDARY,
            bg: theme::SIDEBAR_BG,
        },
    }
}

fn detail_line(ui: &mut Ui, text: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.add_space(52.0);
        ui.add(Label::new(RichText::new(text).font(theme::regular(12.0)).color(color)).wrap());
    });
    ui.add_space(2.0);
}

fn open_folder(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
    }
}

// ── 硬件加速厂商卡片 ──────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChipState {
    Active,
    Available,
    Unsupported,
}

#[derive(Clone, Copy)]
struct ChipStyle {
    primary: Color32,
    soft: Color32,
}

fn vendor_style(vendor: HardwareVendor) -> ChipStyle {
    match vendor {
        HardwareVendor::Nvidia => ChipStyle {
            primary: Color32::from_rgb(0x4F, 0x8A, 0x00),
            soft: Color32::from_rgb(0xEF, 0xF6, 0xE3),
        },
        HardwareVendor::Intel => ChipStyle {
            primary: Color32::from_rgb(0x00, 0x68, 0xB5),
            soft: Color32::from_rgb(0xE8, 0xF3, 0xFB),
        },
        HardwareVendor::Amd => ChipStyle {
            primary: Color32::from_rgb(0xC9, 0x34, 0x28),
            soft: Color32::from_rgb(0xFC, 0xED, 0xEA),
        },
    }
}

fn vendor_mark(vendor: HardwareVendor) -> &'static str {
    match vendor {
        HardwareVendor::Nvidia => "N",
        HardwareVendor::Intel => "I",
        HardwareVendor::Amd => "A",
    }
}

fn cpu_style() -> ChipStyle {
    ChipStyle {
        primary: theme::ACCENT,
        soft: theme::ACCENT_SOFT,
    }
}

fn vendor_logo(logos: Option<&HardwareLogos>, vendor: HardwareVendor) -> Option<&egui::TextureHandle> {
    let logos = logos?;
    Some(match vendor {
        HardwareVendor::Nvidia => &logos.nvidia,
        HardwareVendor::Intel => &logos.intel,
        HardwareVendor::Amd => &logos.amd,
    })
}

fn provider_chip(
    ui: &mut Ui,
    width: f32,
    mark: &str,
    name: &str,
    state: ChipState,
    style: ChipStyle,
    logo: Option<&egui::TextureHandle>,
) -> egui::Response {
    let interactive = state != ChipState::Unsupported;
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 54.0), sense);
    let hovered = interactive && response.hovered();
    let painter = ui.painter();

    let (bg, border, name_color, status_color, mark_bg, mark_fg) = match state {
        ChipState::Active => (
            style.soft,
            style.primary,
            style.primary,
            style.primary,
            style.primary,
            Color32::WHITE,
        ),
        ChipState::Available => (
            theme::CARD,
            if hovered {
                style.primary
            } else {
                theme::BORDER_STRONG
            },
            theme::TEXT,
            theme::TEXT_SECONDARY,
            style.primary,
            Color32::WHITE,
        ),
        ChipState::Unsupported => (
            Color32::from_rgb(0xF2, 0xF4, 0xF6),
            theme::BORDER,
            theme::MUTED,
            theme::MUTED,
            Color32::from_rgb(0xDF, 0xE4, 0xE9),
            theme::MUTED,
        ),
    };
    painter.rect(
        rect,
        CornerRadius::same(10),
        bg,
        Stroke::new(if state == ChipState::Active { 1.5 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    let status = match state {
        ChipState::Active => "已开启",
        ChipState::Available => "可用",
        ChipState::Unsupported => "不支持",
    };
    if let Some(texture) = logo {
        // 使用用户提供的厂商图标：居中放在卡片上方，下方显示支持/开启状态。
        let size = texture.resolution();
        let tex_w = size[0].max(1) as f32;
        let tex_h = size[1].max(1) as f32;
        let scale = ((width - 20.0) / tex_w).min(26.0 / tex_h);
        let dest_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 19.0),
            Vec2::new(tex_w * scale, tex_h * scale),
        );
        let tint = if state == ChipState::Unsupported {
            Color32::from_white_alpha(70)
        } else {
            Color32::WHITE
        };
        painter.image(
            texture.id(),
            dest_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            tint,
        );
        painter.text(
            Pos2::new(rect.center().x, rect.top() + 42.0),
            Align2::CENTER_CENTER,
            status,
            theme::regular(10.5),
            status_color,
        );
    } else {
        let mark_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 10.0, rect.center().y - 13.0),
            Vec2::splat(26.0),
        );
        painter.rect_filled(mark_rect, CornerRadius::same(7), mark_bg);
        painter.text(
            mark_rect.center(),
            Align2::CENTER_CENTER,
            mark,
            if mark == "CPU" {
                theme::bold(8.0)
            } else {
                theme::bold(12.0)
            },
            mark_fg,
        );
        let text_left = mark_rect.right() + 8.0;
        painter.text(
            Pos2::new(text_left, rect.center().y - 8.5),
            Align2::LEFT_CENTER,
            name,
            theme::bold(12.5),
            name_color,
        );
        painter.text(
            Pos2::new(text_left, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            status,
            theme::regular(10.5),
            status_color,
        );
    }

    let response = if interactive {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    response.on_hover_text(match state {
        ChipState::Active => "当前正在使用这个编码器",
        ChipState::Available => "点击切换到这个编码器",
        ChipState::Unsupported => "当前设备或驱动不支持这个硬件编码器",
    })
}

use eframe::egui::{Pos2, Rect};

impl FormatCubeApp {
    pub(crate) fn pick_mp4_files(&mut self) {
        if self.mp4_receiver.is_some() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title("选择要转为 MP4 的视频 · 格式魔方")
            .add_filter("视频（MKV、WebM、MOV、AVI、FLV、WMV）", MP4_SOURCE_EXTS)
            .pick_files();
        if let Some(paths) = picked {
            self.add_to_mp4(paths);
        }
    }

    pub(crate) fn mp4_page(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        self.ensure_hardware_probe(ui.ctx());
        widgets::centered(ui, 920.0, |ui| {
            ui.label(
                RichText::new(entry.label)
                    .font(theme::bold(32.0))
                    .color(theme::TEXT),
            );
            ui.add_space(16.0);

            if self.tools.ffmpeg.found.is_none() {
                widgets::notice_banner(
                    ui,
                    "未检测到 FFmpeg，暂时无法转换视频。请先安装 FFmpeg，或在「设置」中查看探测结果。",
                    BannerKind::Warning,
                );
                ui.add_space(12.0);
            }

            let gap = 18.0;
            let right_width = 300.0;
            let left_width = (ui.available_width() - right_width - gap).max(280.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(Vec2::new(left_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_width);
                    self.mp4_left_column(ui, entry);
                });
                ui.add_space(gap);
                ui.allocate_ui_with_layout(Vec2::new(right_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(right_width);
                    self.mp4_options_panel(ui, entry);
                });
            });
            ui.add_space(24.0);
        });
    }

    fn mp4_left_column(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        let converting = self.mp4_receiver.is_some();
        let has_files = !self.mp4_entries.is_empty();
        let dragging = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let title = if converting {
            "正在转换视频"
        } else if has_files {
            "继续添加视频"
        } else {
            "把视频拖到这里"
        };
        let hint = if converting {
            "完成或取消后可继续添加"
        } else if has_files {
            "拖入或点击选择文件"
        } else {
            "或点击选择文件 · 支持 MKV、WebM、MOV、AVI、FLV、WMV"
        };
        let response = widgets::drop_zone(
            ui,
            DropZone {
                height: if has_files { 108.0 } else { 176.0 },
                title,
                hint,
                glyph: Glyph::Media,
                active: dragging && !converting,
            },
        );
        if response.clicked() {
            if converting {
                self.mp4_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
            } else {
                self.pick_mp4_files();
            }
        }
        ui.add_space(12.0);

        if let Some(notice) = self.mp4_notice.clone() {
            widgets::notice_banner(ui, &notice, BannerKind::Warning);
            ui.add_space(10.0);
        }

        if !has_files {
            Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new("支持的源格式")
                            .font(theme::bold(14.5))
                            .color(theme::TEXT),
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for format in entry.accepts {
                            widgets::badge(ui, format, theme::TEXT_SECONDARY, theme::SIDEBAR_BG);
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("输出为 MP4（H.264 或 H.265 视频 + AAC 音频）。")
                            .font(theme::regular(13.0))
                            .color(theme::TEXT_SECONDARY),
                    );
                });
            return;
        }

        let mut remove_index: Option<usize> = None;
        let mut clear = false;
        Frame::new()
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("待转换文件")
                            .font(theme::bold(15.0))
                            .color(theme::TEXT),
                    );
                    ui.add_space(2.0);
                    widgets::badge(
                        ui,
                        &format!("{} 个", self.mp4_entries.len()),
                        theme::TEXT_SECONDARY,
                        theme::SIDEBAR_BG,
                    );
                    if !converting {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::text_button(ui, "清空", theme::TEXT_SECONDARY).clicked() {
                                clear = true;
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                let count = self.mp4_entries.len();
                for (index, entry) in self.mp4_entries.iter().enumerate() {
                    if widgets::file_row(
                        ui,
                        &entry.file,
                        index,
                        Some(status_pill(&entry.status)),
                        !converting,
                    ) {
                        remove_index = Some(index);
                    }
                    match &entry.status {
                        Mp4Status::Pending => {
                            detail_line(ui, &media_summary(&entry.info), theme::MUTED);
                        }
                        Mp4Status::Running { fraction } => {
                            ui.horizontal(|ui| {
                                ui.add_space(52.0);
                                ui.add(egui::Spinner::new().size(12.0));
                                let label = match fraction {
                                    Some(fraction) => format!(
                                        "正在转换… {}%",
                                        (fraction * 100.0).round().clamp(0.0, 100.0) as u32
                                    ),
                                    None => "正在启动 FFmpeg…".to_owned(),
                                };
                                ui.label(
                                    RichText::new(label)
                                        .font(theme::regular(12.0))
                                        .color(theme::TEXT_SECONDARY),
                                );
                            });
                            ui.add_space(2.0);
                        }
                        Mp4Status::Done { output, bytes } => {
                            detail_line(
                                ui,
                                &format!("已输出 {} · {}", file_name_of(output), format_size(*bytes)),
                                theme::SUCCESS,
                            );
                        }
                        Mp4Status::Failed { message } => {
                            detail_line(ui, &format!("转换失败：{message}"), theme::DANGER);
                        }
                        Mp4Status::Cancelled => {
                            detail_line(ui, "已取消", theme::MUTED);
                        }
                    }
                    if index + 1 < count {
                        widgets::row_divider(ui);
                    }
                }
            });

        if clear {
            self.mp4_entries.clear();
            self.mp4_notice = None;
        } else if let Some(index) = remove_index {
            if index < self.mp4_entries.len() {
                self.mp4_entries.remove(index);
            }
        }
    }

    fn mp4_options_panel(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        let ctx = ui.ctx().clone();
        let converting = self.mp4_receiver.is_some();
        let cancel_requested = self.is_mp4_cancel_requested();
        let file_count = self.mp4_entries.len();
        let has_files = file_count > 0;
        let ffmpeg_available = self.tools.ffmpeg.found.is_some();
        let probes_opt = self.hardware_probes;
        let probes = probes_opt.unwrap_or_default();
        let any_audio = self.mp4_entries.iter().any(|entry| entry.info.has_audio);
        let any_hdr = self.mp4_entries.iter().any(|entry| entry.info.is_hdr);
        let max_short_side = self
            .mp4_entries
            .iter()
            .map(|entry| entry.info.short_side())
            .max()
            .unwrap_or(0);
        let max_fps = self
            .mp4_entries
            .iter()
            .filter_map(|entry| entry.info.fps)
            .fold(0.0_f64, f64::max);

        let done = self
            .mp4_entries
            .iter()
            .filter(|entry| matches!(entry.status, Mp4Status::Done { .. }))
            .count();
        let failed = self
            .mp4_entries
            .iter()
            .filter(|entry| matches!(entry.status, Mp4Status::Failed { .. }))
            .count();
        let cancelled = self
            .mp4_entries
            .iter()
            .filter(|entry| matches!(entry.status, Mp4Status::Cancelled))
            .count();
        let processed = done + failed + cancelled;

        let summary = if converting {
            if cancel_requested {
                "正在取消，等待当前文件结束…".to_owned()
            } else {
                let running_position = self
                    .mp4_entries
                    .iter()
                    .position(|entry| matches!(entry.status, Mp4Status::Running { .. }))
                    .map(|index| index + 1)
                    .unwrap_or((processed + 1).min(file_count));
                format!("正在转换 {running_position}/{file_count}")
            }
        } else if processed > 0 {
            let mut parts = vec![format!("已完成 {done} 个")];
            if failed > 0 {
                parts.push(format!("失败 {failed} 个"));
            }
            if cancelled > 0 {
                parts.push(format!("已取消 {cancelled} 个"));
            }
            parts.join(" · ")
        } else if has_files {
            format!("{file_count} 个文件 · 输出为 {}", entry.output)
        } else {
            "添加视频后即可开始".to_owned()
        };

        let output_folder: Option<PathBuf> = self.mp4_entries.iter().find_map(|entry| {
            if let Mp4Status::Done { output, .. } = &entry.status {
                output.parent().map(Path::to_path_buf)
            } else {
                None
            }
        });

        let mut start_clicked = false;
        let mut cancel_clicked = false;
        let mut open_clicked = false;
        let hw_logos = self.hw_logos.as_ref();
        let options = &mut self.mp4_options;

        Frame::new()
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(
                    RichText::new("输出设置")
                        .font(theme::bold(15.5))
                        .color(theme::TEXT),
                );
                ui.add_space(4.0);

                ui.add_enabled_ui(!converting, |ui| {
                    // 视频编码
                    field_label(ui, "视频编码");
                    let mut codec_index = if options.codec == VideoCodec::H265 { 1 } else { 0 };
                    if widgets::segmented(ui, "mp4-codec", &["H.264", "H.265"], &mut codec_index) {
                        options.codec = if codec_index == 1 {
                            VideoCodec::H265
                        } else {
                            VideoCodec::H264
                        };
                    }
                    ui.add_space(3.0);

                    // 视频质量
                    ui.horizontal(|ui| {
                        field_label(ui, "质量（CRF）");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{}", options.quality))
                                    .font(theme::bold(13.5))
                                    .color(theme::ACCENT_TEXT),
                            );
                        });
                    });
                    ui.add(Slider::new(&mut options.quality, 16..=32).show_value(false));
                    ui.add_space(3.0);

                    // 分辨率：只显示比至少一个源视频更小的档位
                    if has_files {
                        let mut choices: Vec<(Option<u32>, &'static str)> = vec![(None, "保持原始")];
                        for (target, label) in [(1080u32, "1080p"), (720, "720p"), (480, "480p")] {
                            if max_short_side > target {
                                choices.push((Some(target), label));
                            }
                        }
                        let mut index = choices
                            .iter()
                            .position(|(value, _)| *value == options.target_short_side)
                            .unwrap_or(0);
                        if index == 0 {
                            options.target_short_side = None;
                        }
                        let labels: Vec<&str> = choices.iter().map(|(_, label)| *label).collect();
                        field_label(ui, "分辨率");
                        if widgets::segmented(ui, "mp4-resolution", &labels, &mut index) {
                            options.target_short_side = choices[index].0;
                        }
                        ui.add_space(3.0);

                        // 帧率：只显示比至少一个源视频更低的档位
                        let mut fps_choices: Vec<(Option<f64>, String)> =
                            vec![(None, "保持原帧率".to_owned())];
                        for (target, label) in [(60.0_f64, "60 fps"), (30.0, "30 fps"), (24.0, "24 fps")] {
                            if max_fps > target + 0.5 {
                                fps_choices.push((Some(target), label.to_owned()));
                            }
                        }
                        let mut index = fps_choices
                            .iter()
                            .position(|(value, _)| *value == options.target_fps)
                            .unwrap_or(0);
                        if index == 0 {
                            options.target_fps = None;
                        }
                        let labels: Vec<&str> = fps_choices.iter().map(|(_, label)| label.as_str()).collect();
                        field_label(ui, "帧率");
                        if widgets::segmented(ui, "mp4-fps", &labels, &mut index) {
                            options.target_fps = fps_choices[index].0;
                        }
                        ui.add_space(3.0);
                    }

                    // 音频：只有至少一个源文件带音轨时才出现
                    if has_files && any_audio {
                        let mut index = match options.audio_bitrate_kbps {
                            128 => 0,
                            256 => 2,
                            _ => 1,
                        };
                        field_label(ui, "音频码率（AAC）");
                        if widgets::segmented(
                            ui,
                            "mp4-audio",
                            &["128 kbps", "192 kbps", "256 kbps"],
                            &mut index,
                        ) {
                            options.audio_bitrate_kbps = [128, 192, 256][index];
                        }
                        ui.add_space(3.0);
                    }

                    // HDR 源：色调映射与 NPL，仅当至少一个文件是 HDR 时出现
                    if has_files && any_hdr {
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("HDR → SDR")
                                .font(theme::bold(13.0))
                                .color(theme::TEXT),
                        );
                        field_label(ui, "色调映射");
                        let mut curve_index = match options.tone_map {
                            ToneMapCurve::Hable => 0,
                            ToneMapCurve::Mobius => 1,
                            ToneMapCurve::Reinhard => 2,
                        };
                        if widgets::segmented_with_tooltips(
                            ui,
                            "mp4-tonemap",
                            &["Hable", "Mobius", "Reinhard"],
                            &[
                                "电影感曲线：对比更强、高光压缩更明显，适合风景。",
                                "过渡柔和，肤色更自然，适合人像与日常视频。",
                                "最简单的曲线，画面更平缓，适合快速预览。",
                            ],
                            &mut curve_index,
                        ) {
                            options.tone_map =
                                [ToneMapCurve::Hable, ToneMapCurve::Mobius, ToneMapCurve::Reinhard]
                                    [curve_index];
                        }
                        ui.horizontal(|ui| {
                            field_label(ui, "NPL（峰值亮度）");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(
                                    DragValue::new(&mut options.npl)
                                        .range(50..=2000)
                                        .speed(1.0)
                                        .suffix(" cd/m²"),
                                );
                            });
                        });
                        ui.label(
                            RichText::new("仅对 HDR 源生效；数值越低画面越亮。")
                                .font(theme::regular(11.5))
                                .color(theme::MUTED),
                        );
                        ui.add_space(3.0);
                    }

                    // 硬件加速
                    ui.add_space(3.0);
                    if ffmpeg_available {
                        let choice = choose_encoder(
                            options.codec,
                            options.hardware_enabled,
                            options.preferred_vendor,
                            &probes,
                        );
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("显卡加速")
                                    .font(theme::bold(13.0))
                                    .color(theme::TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::toggle_switch(ui, options.hardware_enabled).clicked() {
                                    options.hardware_enabled = !options.hardware_enabled;
                                }
                                ui.add_space(4.0);
                                let (text, color) = if probes_opt.is_none() {
                                    ("检测中…".to_owned(), theme::MUTED)
                                } else if !options.hardware_enabled {
                                    ("未开启".to_owned(), theme::TEXT_SECONDARY)
                                } else if choice.is_hardware() {
                                    ("已开启".to_owned(), theme::SUCCESS)
                                } else {
                                    ("无可用显卡，使用 CPU".to_owned(), theme::MUTED)
                                };
                                ui.label(RichText::new(text).font(theme::regular(11.5)).color(color));
                            });
                        });

                        match probes_opt {
                            None => {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Spinner::new().size(12.0));
                                    ui.label(
                                        RichText::new("正在检测显卡编码器支持情况…")
                                            .font(theme::regular(11.5))
                                            .color(theme::MUTED),
                                    );
                                });
                            }
                            Some(probes) => {
                                let choice = choose_encoder(
                                    options.codec,
                                    options.hardware_enabled,
                                    options.preferred_vendor,
                                    &probes,
                                );
                                let active_vendor = match choice {
                                    EncoderChoice::Hardware { vendor, .. } => Some(vendor),
                                    EncoderChoice::Software(_) => None,
                                };
                                let cpu_active = !choice.is_hardware();
                                let chip_width = ((ui.available_width() - 8.0) / 2.0).floor();

                                let vendor_chip =
                                    |ui: &mut Ui, vendor: HardwareVendor, options: &mut Mp4Options| {
                                        let supported = probes[vendor.index()].supports(options.codec);
                                        let active = active_vendor == Some(vendor);
                                        let state = if active {
                                            ChipState::Active
                                        } else if supported {
                                            ChipState::Available
                                        } else {
                                            ChipState::Unsupported
                                        };
                                        let response = provider_chip(
                                            ui,
                                            chip_width,
                                            vendor_mark(vendor),
                                            vendor.name(),
                                            state,
                                            vendor_style(vendor),
                                            vendor_logo(hw_logos, vendor),
                                        );
                                        if response.clicked() && supported {
                                            options.hardware_enabled = true;
                                            options.preferred_vendor = Some(vendor);
                                        }
                                    };

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    vendor_chip(ui, HardwareVendor::Nvidia, options);
                                    vendor_chip(ui, HardwareVendor::Intel, options);
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    vendor_chip(ui, HardwareVendor::Amd, options);
                                    let state = if cpu_active {
                                        ChipState::Active
                                    } else {
                                        ChipState::Available
                                    };
                                    let response = provider_chip(
                                        ui,
                                        chip_width,
                                        "CPU",
                                        "CPU",
                                        state,
                                        cpu_style(),
                                        hw_logos.map(|logos| &logos.cpu),
                                    );
                                    if response.clicked() && !cpu_active {
                                        options.hardware_enabled = false;
                                    }
                                });
                            }
                        }
                    } else {
                        ui.label(
                            RichText::new("需要安装 FFmpeg 后才能检测硬件加速")
                                .font(theme::regular(12.0))
                                .color(theme::MUTED),
                        );
                    }
                });

                ui.add_space(7.0);
                let (line_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().line_segment(
                    [line_rect.left_center(), line_rect.right_center()],
                    Stroke::new(1.0, theme::BORDER),
                );
                ui.add_space(6.0);

                ui.label(
                    RichText::new(summary)
                        .font(theme::regular(12.5))
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(3.0);
                if converting {
                    let label = if cancel_requested {
                        "正在取消…"
                    } else {
                        "取消转换"
                    };
                    if widgets::primary_button(ui, label, !cancel_requested, ui.available_width()).clicked() {
                        cancel_clicked = true;
                    }
                } else {
                    let can_start = has_files && ffmpeg_available;
                    let response = widgets::primary_button(ui, "开始转换", can_start, ui.available_width());
                    if can_start {
                        if response.clicked() {
                            start_clicked = true;
                        }
                    } else if !ffmpeg_available {
                        let _ = response.on_hover_text("未检测到 FFmpeg");
                    } else {
                        let _ = response.on_hover_text("请先添加视频");
                    }
                }
                if output_folder.is_some() {
                    ui.add_space(2.0);
                    ui.vertical_centered(|ui| {
                        if widgets::text_button(ui, "打开输出文件夹", theme::TEXT_SECONDARY).clicked()
                        {
                            open_clicked = true;
                        }
                    });
                }
            });

        if start_clicked {
            self.start_mp4_conversion(&ctx);
        }
        if cancel_clicked {
            self.cancel_mp4_conversion();
        }
        if open_clicked {
            if let Some(folder) = output_folder {
                open_folder(&folder);
            }
        }
    }
}
