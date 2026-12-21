//! 目标格式页面：可用的“转为 JPG”，以及其余入口的“待开发”占位页。

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, DragValue, Frame, Label, Layout, Margin, Rect, RichText,
    Sense, Slider, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use formatcube_core::{Category, TargetEntry, format_size};

use crate::app::{FormatCubeApp, JpgStatus, Page};
use crate::color;
use crate::icons::{self, Glyph};
use crate::theme;
use crate::widgets::{self, BannerKind, DropZone, RowPill};

const JPG_SOURCE_EXTS: &[&str] = &["png", "webp", "bmp", "tif", "tiff", "gif"];

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::regular(12.5))
            .color(theme::TEXT_SECONDARY),
    );
}

fn status_pill(status: &JpgStatus) -> RowPill<'static> {
    match status {
        JpgStatus::Pending => RowPill {
            text: "等待转换",
            fg: theme::TEXT_SECONDARY,
            bg: theme::SIDEBAR_BG,
        },
        JpgStatus::Running => RowPill {
            text: "转换中",
            fg: theme::ON_ACCENT,
            bg: theme::ACCENT,
        },
        JpgStatus::Done { .. } => RowPill {
            text: "已完成",
            fg: theme::SUCCESS,
            bg: theme::SUCCESS_SOFT,
        },
        JpgStatus::Skipped { .. } => RowPill {
            text: "已跳过",
            fg: theme::TEXT_SECONDARY,
            bg: theme::ACCENT_SOFT,
        },
        JpgStatus::Failed { .. } => RowPill {
            text: "失败",
            fg: theme::DANGER,
            bg: theme::DANGER_SOFT,
        },
        JpgStatus::Cancelled => RowPill {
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

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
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
    pub(crate) fn pick_jpg_files(&mut self) {
        if self.jpg_receiver.is_some() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title("选择要转为 JPG 的图片 · 格式魔方")
            .add_filter("支持的图片（PNG、WebP、BMP、TIFF、GIF）", JPG_SOURCE_EXTS)
            .pick_files();
        if let Some(paths) = picked {
            self.add_to_jpg(paths);
        }
    }

    pub(crate) fn target_page(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        match entry.id {
            "image-jpg" => self.jpg_page(ui, entry),
            "media-mp4" => self.mp4_page(ui, entry),
            "media-mp3" => self.mp3_page(ui, entry),
            _ => self.planned_page(ui, entry),
        }
    }

    // ── 图片 › 转为 JPG ────────────────────────────────────────────────────

    fn jpg_page(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        widgets::centered(ui, 920.0, |ui| {
            ui.label(
                RichText::new(entry.label)
                    .font(theme::bold(32.0))
                    .color(theme::TEXT),
            );
            ui.add_space(18.0);

            let gap = 18.0;
            let right_width = 300.0;
            let left_width = (ui.available_width() - right_width - gap).max(280.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(Vec2::new(left_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_width);
                    self.jpg_left_column(ui, entry);
                });
                ui.add_space(gap);
                ui.allocate_ui_with_layout(Vec2::new(right_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(right_width);
                    self.jpg_options_panel(ui, entry);
                });
            });
            ui.add_space(24.0);
        });
    }

    fn jpg_left_column(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        let converting = self.jpg_receiver.is_some();
        let has_files = !self.jpg_entries.is_empty();
        let dragging = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let title = if converting {
            "正在转换图片"
        } else if has_files {
            "继续添加图片"
        } else {
            "把图片拖到这里"
        };
        let hint = if converting {
            "完成或取消后可继续添加"
        } else if has_files {
            "拖入或点击选择文件"
        } else {
            "或点击选择文件 · 支持 PNG、WebP、BMP、TIFF、GIF"
        };
        let response = widgets::drop_zone(
            ui,
            DropZone {
                height: if has_files { 108.0 } else { 176.0 },
                title,
                hint,
                glyph: Glyph::Image,
                active: dragging && !converting,
            },
        );
        if response.clicked() {
            if converting {
                self.jpg_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
            } else {
                self.pick_jpg_files();
            }
        }
        ui.add_space(12.0);

        if let Some(notice) = self.jpg_notice.clone() {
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
                        RichText::new(format!(
                            "输出为 {}。透明区域按所选背景色合成，GIF 只取第一帧。",
                            entry.output
                        ))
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
                        &format!("{} 个", self.jpg_entries.len()),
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
                let count = self.jpg_entries.len();
                for (index, entry) in self.jpg_entries.iter().enumerate() {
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
                        JpgStatus::Running => {
                            ui.horizontal(|ui| {
                                ui.add_space(52.0);
                                ui.add(egui::Spinner::new().size(12.0));
                                ui.label(
                                    RichText::new("正在解码并编码…")
                                        .font(theme::regular(12.0))
                                        .color(theme::TEXT_SECONDARY),
                                );
                            });
                            ui.add_space(2.0);
                        }
                        JpgStatus::Done {
                            output,
                            width,
                            height,
                            bytes,
                        } => {
                            detail_line(
                                ui,
                                &format!(
                                    "已输出 {} · {width}×{height} · {}",
                                    file_name_of(output),
                                    format_size(*bytes)
                                ),
                                theme::SUCCESS,
                            );
                        }
                        JpgStatus::Failed { message } => {
                            detail_line(ui, &format!("转换失败：{message}"), theme::DANGER);
                        }
                        JpgStatus::Skipped { output } => {
                            detail_line(
                                ui,
                                &format!("{} 已存在，已跳过", file_name_of(output)),
                                theme::MUTED,
                            );
                        }
                        JpgStatus::Cancelled => {
                            detail_line(ui, "已取消", theme::MUTED);
                        }
                        JpgStatus::Pending => {}
                    }
                    if index + 1 < count {
                        widgets::row_divider(ui);
                    }
                }
            });

        if clear {
            self.jpg_entries.clear();
            self.jpg_notice = None;
        } else if let Some(index) = remove_index {
            if index < self.jpg_entries.len() {
                self.jpg_entries.remove(index);
            }
        }
    }

    fn jpg_options_panel(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        let ctx = ui.ctx().clone();
        let converting = self.jpg_receiver.is_some();
        let cancel_requested = self.is_jpg_cancel_requested();
        let file_count = self.jpg_entries.len();
        let has_files = file_count > 0;

        let done = self
            .jpg_entries
            .iter()
            .filter(|entry| matches!(entry.status, JpgStatus::Done { .. }))
            .count();
        let failed = self
            .jpg_entries
            .iter()
            .filter(|entry| matches!(entry.status, JpgStatus::Failed { .. }))
            .count();
        let skipped = self
            .jpg_entries
            .iter()
            .filter(|entry| matches!(entry.status, JpgStatus::Skipped { .. }))
            .count();
        let cancelled = self
            .jpg_entries
            .iter()
            .filter(|entry| matches!(entry.status, JpgStatus::Cancelled))
            .count();
        let processed = done + failed + skipped + cancelled;

        let summary = if converting {
            if cancel_requested {
                "正在取消，等待当前文件结束…".to_owned()
            } else {
                let running_position = self
                    .jpg_entries
                    .iter()
                    .position(|entry| matches!(entry.status, JpgStatus::Running))
                    .map(|index| index + 1)
                    .unwrap_or((processed + 1).min(file_count));
                format!("正在转换 {running_position}/{file_count}")
            }
        } else if processed > 0 {
            let mut parts = vec![format!("已完成 {done} 个")];
            if failed > 0 {
                parts.push(format!("失败 {failed} 个"));
            }
            if skipped > 0 {
                parts.push(format!("跳过 {skipped} 个"));
            }
            if cancelled > 0 {
                parts.push(format!("已取消 {cancelled} 个"));
            }
            parts.join(" · ")
        } else if has_files {
            format!("{file_count} 个文件 · 输出为 {}", entry.output)
        } else {
            "添加图片后即可开始".to_owned()
        };

        let output_folder: Option<PathBuf> = self.jpg_entries.iter().find_map(|entry| {
            if let JpgStatus::Done { output, .. } = &entry.status {
                output.parent().map(Path::to_path_buf)
            } else {
                None
            }
        });

        let mut start_clicked = false;
        let mut cancel_clicked = false;
        let mut open_clicked = false;
        let mut pick_folder_clicked = false;
        let mut color_panel_open = self.jpg_color_panel_open;
        let mut color_area: Option<Rect> = None;
        let show_background = self.jpg_entries.iter().any(|entry| entry.has_transparency);
        let output_dir_text: Option<String> =
            self.jpg_output_dir.as_ref().map(|dir| dir.display().to_string());
        let options = &mut self.jpg_options;
        let hex_input = &mut self.jpg_hex_input;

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
                    // 质量
                    ui.horizontal(|ui| {
                        field_label(ui, "质量");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{}", options.quality))
                                    .font(theme::bold(13.5))
                                    .color(theme::ACCENT_TEXT),
                            );
                        });
                    });
                    ui.add(Slider::new(&mut options.quality, 1..=100).show_value(false));
                    ui.add_space(4.0);

                    // 尺寸
                    field_label(ui, "尺寸");
                    widgets::segmented(
                        ui,
                        "jpg-sizing",
                        &["保持原始", "按最长边缩放"],
                        &mut options.sizing,
                    );
                    if options.sizing == 1 {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("最长边")
                                    .font(theme::regular(12.5))
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(
                                    DragValue::new(&mut options.max_long_edge)
                                        .range(64..=16384)
                                        .speed(1.0)
                                        .suffix(" px"),
                                );
                            });
                        });
                    }
                    ui.add_space(4.0);

                    // 输出位置：默认与源文件同目录，也可以选自定义文件夹
                    field_label(ui, "输出到");
                    let previous_mode = options.output_mode;
                    widgets::segmented(
                        ui,
                        "jpg-output",
                        &["与源文件同目录", "指定文件夹…"],
                        &mut options.output_mode,
                    );
                    if options.output_mode == 1 {
                        if previous_mode == 0 && output_dir_text.is_none() {
                            pick_folder_clicked = true;
                        }
                        if let Some(dir) = &output_dir_text {
                            ui.horizontal(|ui| {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::text_button(ui, "更换…", theme::ACCENT_TEXT).clicked() {
                                        pick_folder_clicked = true;
                                    }
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(dir)
                                                    .font(theme::regular(12.0))
                                                    .color(theme::TEXT_SECONDARY),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(dir);
                                    });
                                });
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("尚未选择输出文件夹")
                                        .font(theme::regular(12.0))
                                        .color(theme::MUTED),
                                );
                                if widgets::text_button(ui, "选择…", theme::ACCENT_TEXT).clicked() {
                                    pick_folder_clicked = true;
                                }
                            });
                        }
                    }
                    ui.add_space(4.0);

                    // 同名文件
                    field_label(ui, "同名文件");
                    widgets::segmented(
                        ui,
                        "jpg-conflict",
                        &["自动重命名", "跳过", "覆盖"],
                        &mut options.conflict,
                    );
                    if options.conflict == 2 {
                        ui.label(
                            RichText::new("覆盖会替换同名 JPG，原始图片不受影响。")
                                .font(theme::regular(11.5))
                                .color(theme::MUTED),
                        );
                    }

                    // 只有导入的文件中确实含有透明像素时才显示透明背景颜色设置
                    if show_background {
                        ui.add_space(4.0);
                        let row = widgets::color_setting_row(ui, options.background, color_panel_open);
                        if row.clicked() {
                            color_panel_open = !color_panel_open;
                        }
                        color_area = Some(row.rect);
                    }
                    if show_background && color_panel_open {
                        let panel = Frame::new()
                            .fill(theme::BG)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 4.0;

                                // 当前颜色预览：与一级入口使用同一套色块样式
                                ui.horizontal(|ui| {
                                    widgets::color_preview(ui, options.background, 30.0);
                                    ui.add_space(2.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.label(
                                            RichText::new("当前颜色")
                                                .font(theme::regular(11.0))
                                                .color(theme::MUTED),
                                        );
                                        ui.label(
                                            RichText::new(color::to_hex(options.background))
                                                .font(theme::bold(13.0))
                                                .color(theme::TEXT),
                                        );
                                    });
                                });

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for (rgb, name) in color::PRESETS {
                                        if widgets::color_swatch(ui, rgb, options.background == rgb)
                                            .on_hover_text(format!("{name}  {}", color::to_hex(rgb)))
                                            .clicked()
                                        {
                                            options.background = rgb;
                                            *hex_input = color::to_hex(rgb);
                                        }
                                    }
                                });

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(
                                        RichText::new("HEX")
                                            .font(theme::regular(11.5))
                                            .color(theme::MUTED),
                                    );
                                    let response = ui.add(
                                        TextEdit::singleline(hex_input)
                                            .hint_text("#RRGGBB")
                                            .desired_width(104.0)
                                            .char_limit(7)
                                            .font(theme::regular(12.5)),
                                    );
                                    if response.changed() {
                                        if let Some(rgb) = color::parse_hex(hex_input) {
                                            options.background = rgb;
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(
                                        RichText::new("RGB")
                                            .font(theme::regular(11.5))
                                            .color(theme::MUTED),
                                    );
                                    let mut channels = options.background;
                                    let mut changed = false;
                                    for (prefix, index) in [("R ", 0usize), ("G ", 1), ("B ", 2)] {
                                        if ui
                                            .add(
                                                DragValue::new(&mut channels[index])
                                                    .range(0..=255)
                                                    .speed(1.0)
                                                    .prefix(prefix),
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    }
                                    if changed {
                                        options.background = channels;
                                        *hex_input = color::to_hex(channels);
                                    }
                                });

                                if color::parse_hex(hex_input).is_none() {
                                    ui.label(
                                        RichText::new("请输入 #RRGGBB 或 #RGB")
                                            .font(theme::regular(11.5))
                                            .color(theme::DANGER),
                                    );
                                }
                            });
                        if let Some(area) = &mut color_area {
                            *area = area.union(panel.response.rect);
                        }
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
                    let response = widgets::primary_button(ui, "开始转换", has_files, ui.available_width());
                    if has_files {
                        if response.clicked() {
                            start_clicked = true;
                        }
                    } else {
                        let _ = response.on_hover_text("请先添加图片");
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

        if !show_background {
            color_panel_open = false;
        } else if color_panel_open {
            if let Some(area) = color_area {
                let clicked_outside = ctx.input(|input| {
                    input.pointer.primary_clicked()
                        && input
                            .pointer
                            .interact_pos()
                            .is_some_and(|pos| !area.contains(pos))
                });
                if clicked_outside {
                    color_panel_open = false;
                }
            }
        }
        self.jpg_color_panel_open = color_panel_open;
        if start_clicked {
            self.start_jpg_conversion(&ctx);
        }
        if cancel_clicked {
            self.cancel_jpg_conversion();
        }
        if open_clicked {
            if let Some(folder) = output_folder {
                open_folder(&folder);
            }
        }
        if pick_folder_clicked {
            self.choose_jpg_output_dir();
        }
    }

    // ── 其余入口：待开发占位页 ────────────────────────────────────────────

    fn planned_page(&mut self, ui: &mut Ui, entry: &'static TargetEntry) {
        widgets::centered(ui, 780.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(entry.label)
                        .font(theme::bold(32.0))
                        .color(theme::TEXT),
                );
                ui.add_space(4.0);
                widgets::badge(ui, entry.stage.badge(), theme::ACCENT_TEXT, theme::ACCENT_SOFT);
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(entry.summary)
                    .font(theme::regular(15.0))
                    .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(20.0);

            let width = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 236.0), Sense::hover());
            let painter = ui.painter();
            painter.rect(
                rect,
                CornerRadius::same(18),
                theme::CARD,
                Stroke::new(1.0, theme::BORDER),
                StrokeKind::Inside,
            );
            let center_x = rect.center().x;
            let badge_center = egui::pos2(center_x, rect.top() + 66.0);
            painter.circle_filled(badge_center, 34.0, theme::ACCENT_SOFT);
            icons::paint(painter, badge_center, 28.0, Glyph::Clock, theme::ACCENT_TEXT);
            painter.text(
                egui::pos2(center_x, rect.top() + 130.0),
                Align2::CENTER_CENTER,
                "这个入口已经预留，功能尚未开发。",
                theme::bold(17.0),
                theme::TEXT,
            );
            painter.text(
                egui::pos2(center_x, rect.top() + 160.0),
                Align2::CENTER_CENTER,
                "当前可以先体验「图片 › 转为 JPG」，它已经可以真正转换文件。",
                theme::regular(13.5),
                theme::TEXT_SECONDARY,
            );
            ui.add_space(18.0);

            Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new("计划支持")
                            .font(theme::bold(15.0))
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
                        RichText::new(format!("输出格式：{}", entry.output))
                            .font(theme::regular(13.0))
                            .color(theme::TEXT_SECONDARY),
                    );
                });
            ui.add_space(12.0);

            let dependency_note = match entry.category {
                Category::Media => {
                    Some("音视频转换会调用本机 FFmpeg。未安装或想更换版本时，可以在「设置」中查看探测结果。")
                }
                Category::Document => {
                    Some("部分文档转换会调用本机 LibreOffice。未安装时，可以在「设置」中查看探测结果。")
                }
                Category::Image => None,
            };
            if let Some(note) = dependency_note {
                widgets::notice_banner(ui, note, BannerKind::Info);
                ui.add_space(12.0);
            }

            if widgets::soft_button(ui, "返回工作台", 0.0).clicked() {
                self.page = Page::Workbench;
            }
            ui.add_space(24.0);
        });
    }
}
