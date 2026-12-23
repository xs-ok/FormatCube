//! “音视频 › 转为 MP3”页面：从音频或视频中提取第一条音轨并编码为 MP3。

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Label, Layout, Margin, RichText, Sense, Stroke, Ui, Vec2,
};
use formatcube_core::{TargetEntry, format_size};
use formatcube_media::AudioInfo;

use crate::app::FormatCubeApp;
use crate::icons::Glyph;
use crate::mp3::Mp3Status;
use crate::theme;
use crate::widgets::{self, BannerKind, DropZone, RowPill};

const MP3_SOURCE_EXTS: &[&str] = &["mp4", "mkv", "mov", "wav", "flac", "aac", "m4a"];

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

fn duration_label(seconds: Option<f64>) -> String {
    let Some(total) = seconds.filter(|value| value.is_finite() && *value >= 0.0) else {
        return "时长未知".to_owned();
    };
    let total = total.round() as u64;
    let (hours, minutes, secs) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

fn channels_label(channels: Option<u32>) -> String {
    match channels {
        Some(1) => "单声道".to_owned(),
        Some(2) => "立体声".to_owned(),
        Some(count) => format!("{count} 声道"),
        None => "声道未知".to_owned(),
    }
}

fn audio_summary(info: &AudioInfo) -> String {
    let mut parts = vec![info.codec.to_ascii_uppercase()];
    if let Some(rate) = info.sample_rate {
        parts.push(format!("{:.1} kHz", rate as f64 / 1000.0));
    }
    parts.push(channels_label(info.channels));
    parts.push(duration_label(info.duration_secs));
    parts.join(" · ")
}

fn status_pill(status: &Mp3Status) -> RowPill<'static> {
    match status {
        Mp3Status::Pending => RowPill {
            text: "等待转换",
            fg: theme::TEXT_SECONDARY,
            bg: theme::SIDEBAR_BG,
        },
        Mp3Status::Running { .. } => RowPill {
            text: "转换中",
            fg: theme::ON_ACCENT,
            bg: theme::ACCENT,
        },
        Mp3Status::Done { .. } => RowPill {
            text: "已完成",
            fg: theme::SUCCESS,
            bg: theme::SUCCESS_SOFT,
        },
        Mp3Status::Failed { .. } => RowPill {
            text: "失败",
            fg: theme::DANGER,
            bg: theme::DANGER_SOFT,
        },
        Mp3Status::Cancelled => RowPill {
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

impl FormatCubeApp {
    pub(crate) fn pick_mp3_files(&mut self) {
        if self.mp3_receiver.is_some() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title("选择要转为 MP3 的音频或视频 · 格式魔方")
            .add_filter(
                "音频或视频（MP4、MKV、MOV、WAV、FLAC、AAC、M4A）",
                MP3_SOURCE_EXTS,
            )
            .pick_files();
        if let Some(paths) = picked {
            self.add_to_mp3(paths);
        }
    }

    pub(crate) fn mp3_page(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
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
                    "未检测到 FFmpeg，暂时无法转换音频。请先安装 FFmpeg，或在「设置」中查看探测结果。",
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
                    self.mp3_left_column(ui, entry);
                });
                ui.add_space(gap);
                ui.allocate_ui_with_layout(Vec2::new(right_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(right_width);
                    self.mp3_options_panel(ui, entry);
                });
            });
            ui.add_space(24.0);
        });
    }

    fn mp3_left_column(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        let converting = self.mp3_receiver.is_some();
        let has_files = !self.mp3_entries.is_empty();
        let dragging = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let title = if converting {
            "正在转换音频"
        } else if has_files {
            "继续添加音频或视频"
        } else {
            "把音频或视频拖到这里"
        };
        let hint = if converting {
            "完成或取消后可继续添加"
        } else if has_files {
            "拖入或点击选择文件"
        } else {
            "或点击选择文件 · 支持 MP4、MKV、MOV、WAV、FLAC、AAC、M4A"
        };
        let response = widgets::drop_zone(
            ui,
            DropZone {
                height: if has_files { 108.0 } else { 176.0 },
                title,
                hint,
                glyph: Glyph::Audio,
                active: dragging && !converting,
            },
        );
        if response.clicked() {
            if converting {
                self.mp3_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
            } else {
                self.pick_mp3_files();
            }
        }
        ui.add_space(12.0);

        if let Some(notice) = self.mp3_notice.clone() {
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
                        RichText::new("从音频或视频中提取第一条音轨，输出为 MP3（LAME 编码）。")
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
                        &format!("{} 个", self.mp3_entries.len()),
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
                let count = self.mp3_entries.len();
                for (index, entry) in self.mp3_entries.iter().enumerate() {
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
                        Mp3Status::Pending => {
                            detail_line(ui, &audio_summary(&entry.info), theme::MUTED);
                        }
                        Mp3Status::Running { fraction } => {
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
                        Mp3Status::Done { output, bytes } => {
                            detail_line(
                                ui,
                                &format!("已输出 {} · {}", file_name_of(output), format_size(*bytes)),
                                theme::SUCCESS,
                            );
                        }
                        Mp3Status::Failed { message } => {
                            detail_line(ui, &format!("转换失败：{message}"), theme::DANGER);
                        }
                        Mp3Status::Cancelled => {
                            detail_line(ui, "已取消", theme::MUTED);
                        }
                    }
                    if index + 1 < count {
                        widgets::row_divider(ui);
                    }
                }
            });

        if clear {
            self.mp3_entries.clear();
            self.mp3_notice = None;
        } else if let Some(index) = remove_index {
            if index < self.mp3_entries.len() {
                self.mp3_entries.remove(index);
            }
        }
    }

    fn mp3_options_panel(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        let ctx = ui.ctx().clone();
        let converting = self.mp3_receiver.is_some();
        let cancel_requested = self.is_mp3_cancel_requested();
        let file_count = self.mp3_entries.len();
        let has_files = file_count > 0;
        let ffmpeg_available = self.tools.ffmpeg.found.is_some();

        let done = self
            .mp3_entries
            .iter()
            .filter(|entry| matches!(entry.status, Mp3Status::Done { .. }))
            .count();
        let failed = self
            .mp3_entries
            .iter()
            .filter(|entry| matches!(entry.status, Mp3Status::Failed { .. }))
            .count();
        let cancelled = self
            .mp3_entries
            .iter()
            .filter(|entry| matches!(entry.status, Mp3Status::Cancelled))
            .count();
        let processed = done + failed + cancelled;

        let summary = if converting {
            if cancel_requested {
                "正在取消，等待正在处理的文件结束…".to_owned()
            } else {
                let running = self
                    .mp3_entries
                    .iter()
                    .filter(|entry| matches!(entry.status, Mp3Status::Running { .. }))
                    .count();
                if running > 1 {
                    format!("正在转换 {running} 个 · 已完成 {processed}/{file_count}")
                } else {
                    format!("正在转换 · 已完成 {processed}/{file_count}")
                }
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
            "添加音频后即可开始".to_owned()
        };

        let output_folder: Option<PathBuf> = self.mp3_entries.iter().find_map(|entry| {
            if let Mp3Status::Done { output, .. } = &entry.status {
                output.parent().map(Path::to_path_buf)
            } else {
                None
            }
        });

        let mut start_clicked = false;
        let mut cancel_clicked = false;
        let mut open_clicked = false;
        let options = &mut self.mp3_options;

        Frame::new()
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(
                    RichText::new("输出设置")
                        .font(theme::bold(15.5))
                        .color(theme::TEXT),
                );
                ui.add_space(5.0);

                ui.add_enabled_ui(!converting, |ui| {
                    field_label(ui, "音频码率");
                    let mut index = match options.bitrate_kbps {
                        128 => 0,
                        256 => 2,
                        320 => 3,
                        _ => 1,
                    };
                    if widgets::segmented(
                        ui,
                        "mp3-bitrate",
                        &["128 kbps", "192 kbps", "256 kbps", "320 kbps"],
                        &mut index,
                    ) {
                        options.bitrate_kbps = [128, 192, 256, 320][index];
                    }
                });

                ui.add_space(9.0);
                let (line_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().line_segment(
                    [line_rect.left_center(), line_rect.right_center()],
                    Stroke::new(1.0, theme::BORDER),
                );
                ui.add_space(7.0);

                ui.label(
                    RichText::new(summary)
                        .font(theme::regular(12.5))
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(4.0);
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
                        let _ = response.on_hover_text("请先添加音频或视频");
                    }
                }
                if output_folder.is_some() {
                    ui.add_space(3.0);
                    ui.vertical_centered(|ui| {
                        if widgets::text_button(ui, "打开输出文件夹", theme::TEXT_SECONDARY).clicked()
                        {
                            open_clicked = true;
                        }
                    });
                }
            });

        if start_clicked {
            self.start_mp3_conversion(&ctx);
        }
        if cancel_clicked {
            self.cancel_mp3_conversion();
        }
        if open_clicked {
            if let Some(folder) = output_folder {
                open_folder(&folder);
            }
        }
    }
}
