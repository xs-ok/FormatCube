//! “转为 ICO”页面：文件列表、尺寸选择和输出设置。

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Label, Layout, Margin, RichText, Sense, Stroke, Ui, Vec2,
};
use formatcube_core::format_size;
use formatcube_image::ICO_SIZES;

use crate::app::FormatCubeApp;
use crate::ico::IcoStatus;
use crate::icons::Glyph;
use crate::theme;
use crate::widgets::{self, BannerKind, DropZone, RowPill};

const ICO_SOURCE_EXTS: &[&str] = &["png", "webp", "bmp", "tif", "tiff", "gif", "svg"];

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::regular(12.5))
            .color(theme::TEXT_SECONDARY),
    );
}

fn status_pill(status: &IcoStatus) -> RowPill<'static> {
    match status {
        IcoStatus::Pending => RowPill {
            text: "等待转换",
            fg: theme::TEXT_SECONDARY,
            bg: theme::SIDEBAR_BG,
        },
        IcoStatus::Running => RowPill {
            text: "转换中",
            fg: theme::ON_ACCENT,
            bg: theme::ACCENT,
        },
        IcoStatus::Done { .. } => RowPill {
            text: "已完成",
            fg: theme::SUCCESS,
            bg: theme::SUCCESS_SOFT,
        },
        IcoStatus::Skipped { .. } => RowPill {
            text: "已跳过",
            fg: theme::TEXT_SECONDARY,
            bg: theme::ACCENT_SOFT,
        },
        IcoStatus::Failed { .. } => RowPill {
            text: "失败",
            fg: theme::DANGER,
            bg: theme::DANGER_SOFT,
        },
        IcoStatus::Cancelled => RowPill {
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
    pub(crate) fn pick_ico_files(&mut self) {
        if self.ico_receiver.is_some() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title("选择要转为 ICO 的图片 · 格式魔方")
            .add_filter("支持的图片（PNG、WebP、BMP、TIFF、GIF、SVG）", ICO_SOURCE_EXTS)
            .pick_files();
        if let Some(paths) = picked {
            self.add_to_ico(paths);
        }
    }

    pub(crate) fn ico_page(&mut self, ui: &mut Ui, entry: &'static formatcube_core::TargetEntry) {
        widgets::centered(ui, 960.0, |ui| {
            ui.label(
                RichText::new(entry.label)
                    .font(theme::bold(32.0))
                    .color(theme::TEXT),
            );
            ui.add_space(18.0);

            let gap = 18.0;
            let right_width = 350.0;
            let left_width = (ui.available_width() - right_width - gap).max(260.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(Vec2::new(left_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_width);
                    self.ico_left_column(ui, entry);
                });
                ui.add_space(gap);
                ui.allocate_ui_with_layout(Vec2::new(right_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(right_width);
                    self.ico_options_panel(ui, entry);
                });
            });
            ui.add_space(24.0);
        });
    }

    fn ico_left_column(&mut self, ui: &mut Ui, entry: &'static formatcube_core::TargetEntry) {
        let converting = self.ico_receiver.is_some();
        let has_files = !self.ico_entries.is_empty();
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
            "或点击选择文件 · 支持 PNG、WebP、BMP、TIFF、GIF、SVG"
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
                self.ico_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
            } else {
                self.pick_ico_files();
            }
        }
        ui.add_space(12.0);

        if let Some(notice) = self.ico_notice.clone() {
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
                        RichText::new(
                            "输出为 ICO。保留透明通道，GIF 只取第一帧；非正方形图片会居中放入透明正方形。",
                        )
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
                        &format!("{} 个", self.ico_entries.len()),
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
                let count = self.ico_entries.len();
                for (index, entry) in self.ico_entries.iter().enumerate() {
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
                        IcoStatus::Running => {
                            ui.horizontal(|ui| {
                                ui.add_space(52.0);
                                ui.add(egui::Spinner::new().size(12.0));
                                ui.label(
                                    RichText::new("正在生成 ICO…")
                                        .font(theme::regular(12.0))
                                        .color(theme::TEXT_SECONDARY),
                                );
                            });
                            ui.add_space(2.0);
                        }
                        IcoStatus::Done {
                            outputs,
                            bytes,
                            skipped,
                        } => {
                            let text = if outputs.len() == 1 {
                                format!("已输出 {} · {}", file_name_of(&outputs[0]), format_size(*bytes))
                            } else {
                                format!("已输出 {} 个 ICO 文件 · {}", outputs.len(), format_size(*bytes))
                            };
                            let text = if *skipped > 0 {
                                format!("{text} · 跳过 {skipped} 个同名文件")
                            } else {
                                text
                            };
                            detail_line(ui, &text, theme::SUCCESS);
                        }
                        IcoStatus::Skipped { outputs } => {
                            let text = if outputs.len() == 1 {
                                format!("{} 已存在，已跳过", file_name_of(&outputs[0]))
                            } else {
                                format!("{} 个同名文件已存在，已跳过", outputs.len())
                            };
                            detail_line(ui, &text, theme::MUTED);
                        }
                        IcoStatus::Failed { message } => {
                            detail_line(ui, &format!("转换失败：{message}"), theme::DANGER);
                        }
                        IcoStatus::Cancelled => {
                            detail_line(ui, "已取消", theme::MUTED);
                        }
                        IcoStatus::Pending => {}
                    }
                    if index + 1 < count {
                        widgets::row_divider(ui);
                    }
                }
            });

        if clear {
            self.ico_entries.clear();
            self.ico_notice = None;
        } else if let Some(index) = remove_index {
            if index < self.ico_entries.len() {
                self.ico_entries.remove(index);
            }
        }
    }

    fn ico_options_panel(&mut self, ui: &mut Ui, entry: &'static formatcube_core::TargetEntry) {
        let ctx = ui.ctx().clone();
        let converting = self.ico_receiver.is_some();
        let cancel_requested = self.is_ico_cancel_requested();
        let file_count = self.ico_entries.len();
        let has_files = file_count > 0;
        let has_sizes = self.ico_options.selected_count() > 0;

        let done = self
            .ico_entries
            .iter()
            .filter(|entry| matches!(entry.status, IcoStatus::Done { .. }))
            .count();
        let failed = self
            .ico_entries
            .iter()
            .filter(|entry| matches!(entry.status, IcoStatus::Failed { .. }))
            .count();
        let skipped = self
            .ico_entries
            .iter()
            .filter(|entry| matches!(entry.status, IcoStatus::Skipped { .. }))
            .count();
        let cancelled = self
            .ico_entries
            .iter()
            .filter(|entry| matches!(entry.status, IcoStatus::Cancelled))
            .count();
        let processed = done + failed + skipped + cancelled;

        let summary = if converting {
            if cancel_requested {
                "正在取消，等待正在处理的文件结束…".to_owned()
            } else {
                let running = self
                    .ico_entries
                    .iter()
                    .filter(|entry| matches!(entry.status, IcoStatus::Running))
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

        let output_folder: Option<PathBuf> = self.ico_entries.iter().find_map(|entry| match &entry.status {
            IcoStatus::Done { outputs, .. } | IcoStatus::Skipped { outputs } => outputs
                .first()
                .and_then(|path| path.parent().map(Path::to_path_buf)),
            _ => None,
        });
        let output_dir_text: Option<String> =
            self.ico_output_dir.as_ref().map(|dir| dir.display().to_string());

        let mut start_clicked = false;
        let mut cancel_clicked = false;
        let mut open_clicked = false;
        let mut pick_folder_clicked = false;
        let options = &mut self.ico_options;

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
                    field_label(ui, "输出方式");
                    let radio_font = theme::regular(13.0);
                    ui.radio_value(
                        &mut options.file_mode,
                        0,
                        RichText::new("单个ICO文件（包含所有尺寸）")
                            .font(radio_font.clone())
                            .color(theme::TEXT),
                    );
                    ui.radio_value(
                        &mut options.file_mode,
                        1,
                        RichText::new("每个尺寸单独输出ICO文件")
                            .font(radio_font)
                            .color(theme::TEXT),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        field_label(ui, "尺寸");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::text_button(ui, "全不选", theme::TEXT_SECONDARY).clicked() {
                                options.sizes.fill(false);
                            }
                            if widgets::text_button(ui, "全选", theme::ACCENT_TEXT).clicked() {
                                options.sizes.fill(true);
                            }
                        });
                    });
                    for (row, chunk) in ICO_SIZES.chunks(4).enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (column, size) in chunk.iter().enumerate() {
                                let index = row * 4 + column;
                                let mut checked = options.sizes[index];
                                let response = ui.add(egui::Checkbox::new(
                                    &mut checked,
                                    RichText::new(format!("{size}x{size}"))
                                        .font(theme::regular(12.0))
                                        .color(theme::TEXT_SECONDARY),
                                ));
                                if response.changed() {
                                    options.sizes[index] = checked;
                                }
                            }
                        });
                    }
                    if options.selected_count() == 0 {
                        ui.label(
                            RichText::new("至少选择一个尺寸")
                                .font(theme::regular(11.5))
                                .color(theme::DANGER),
                        );
                    }
                    ui.add_space(4.0);

                    field_label(ui, "输出到");
                    let previous_output_mode = options.output_mode;
                    widgets::segmented(
                        ui,
                        "ico-output",
                        &["与源文件同目录", "指定文件夹…"],
                        &mut options.output_mode,
                    );
                    if options.output_mode == 1 {
                        if previous_output_mode == 0 && output_dir_text.is_none() {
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
                                                    .font(theme::regular(11.5))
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

                    field_label(ui, "同名文件");
                    widgets::segmented(
                        ui,
                        "ico-conflict",
                        &["自动重命名", "跳过", "覆盖"],
                        &mut options.conflict,
                    );
                    if options.conflict == 2 {
                        ui.label(
                            RichText::new("覆盖会替换同名 ICO，原始图片不受影响。")
                                .font(theme::regular(11.5))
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
                    let can_start = has_files && has_sizes;
                    let response = widgets::primary_button(ui, "开始转换", can_start, ui.available_width());
                    if can_start && response.clicked() {
                        start_clicked = true;
                    } else if !has_files {
                        let _ = response.on_hover_text("请先添加图片");
                    } else if !has_sizes {
                        let _ = response.on_hover_text("请至少选择一个输出尺寸");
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
            self.start_ico_conversion(&ctx);
        }
        if cancel_clicked {
            self.cancel_ico_conversion();
        }
        if open_clicked {
            if let Some(folder) = output_folder {
                open_folder(&folder);
            }
        }
        if pick_folder_clicked {
            self.choose_ico_output_dir();
        }
    }
}
