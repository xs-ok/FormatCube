//! 工作台：默认首页。拖入文件自动识别类型，也可以按分类卡片浏览入口。

use eframe::egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Ui};
use formatcube_core::{Category, FileKind, category_targets, find_target};

use crate::app::{FileItem, FormatCubeApp};
use crate::icons::Glyph;
use crate::theme;
use crate::widgets::{self, BannerKind, DropZone, RowPill};

const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "avif", "svg", "ico", "heic",
];
const MEDIA_EXTS: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "mp4", "mkv", "webm", "mov", "avi", "flv", "m4v",
    "wmv", "ts",
];
const DOC_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "txt", "md", "markdown", "html", "htm", "rtf", "odt", "xls", "xlsx", "ppt", "pptx",
    "csv", "epub",
];
const ALL_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "avif", "svg", "ico", "heic", "mp3", "wav",
    "flac", "aac", "m4a", "ogg", "opus", "mp4", "mkv", "webm", "mov", "avi", "flv", "m4v", "wmv", "ts",
    "pdf", "doc", "docx", "txt", "md", "markdown", "html", "htm", "rtf", "odt", "xls", "xlsx", "ppt", "pptx",
    "csv", "epub",
];

fn is_jpg_source(file: &FileItem) -> bool {
    find_target("image-jpg")
        .map(|entry| {
            entry
                .accepts
                .iter()
                .any(|format| format.eq_ignore_ascii_case(&file.format))
        })
        .unwrap_or(false)
}

fn is_mp4_source(file: &FileItem) -> bool {
    find_target("media-mp4")
        .map(|entry| {
            entry
                .accepts
                .iter()
                .any(|format| format.eq_ignore_ascii_case(&file.format))
        })
        .unwrap_or(false)
}

fn is_mp3_source(file: &FileItem) -> bool {
    file.kind == FileKind::Audio
        && find_target("media-mp3")
            .map(|entry| {
                entry
                    .accepts
                    .iter()
                    .any(|format| format.eq_ignore_ascii_case(&file.format))
            })
            .unwrap_or(false)
}

impl FormatCubeApp {
    pub(crate) fn pick_workbench_files(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("选择文件 · 格式魔方")
            .add_filter("所有支持的文件", ALL_EXTS)
            .add_filter("图片", IMAGE_EXTS)
            .add_filter("音视频", MEDIA_EXTS)
            .add_filter("文档", DOC_EXTS)
            .pick_files();
        if let Some(paths) = picked {
            self.add_to_workbench(paths);
        }
    }

    pub(crate) fn workbench_page(&mut self, ui: &mut Ui) {
        widgets::centered(ui, 920.0, |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("本地转换 · 文件不离开这台电脑")
                    .font(theme::bold(12.5))
                    .color(theme::ACCENT_TEXT),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("把文件拖进来，剩下的交给魔方。")
                    .font(theme::bold(34.0))
                    .color(theme::TEXT),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("选择目标格式，或直接拖入文件自动识别类型。")
                    .font(theme::regular(15.0))
                    .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(22.0);

            let has_files = !self.workbench_files.is_empty();
            let dragging = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
            let response = widgets::drop_zone(
                ui,
                DropZone {
                    height: if has_files { 108.0 } else { 232.0 },
                    title: if has_files {
                        "继续添加文件"
                    } else {
                        "把文件拖到这里"
                    },
                    hint: if has_files {
                        "拖入或点击选择文件"
                    } else {
                        "或点击选择文件 · 自动识别图片、音视频与文档"
                    },
                    glyph: Glyph::Upload,
                    active: dragging,
                },
            );
            if response.clicked() {
                self.pick_workbench_files();
            }
            ui.add_space(14.0);

            if let Some(notice) = self.workbench_notice.clone() {
                widgets::notice_banner(ui, &notice, BannerKind::Warning);
                ui.add_space(10.0);
            }

            if !self.workbench_files.is_empty() {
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
                                RichText::new("已识别的文件")
                                    .font(theme::bold(15.0))
                                    .color(theme::TEXT),
                            );
                            ui.add_space(2.0);
                            widgets::badge(
                                ui,
                                &format!("{} 个", self.workbench_files.len()),
                                theme::TEXT_SECONDARY,
                                theme::SIDEBAR_BG,
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::text_button(ui, "清空", theme::TEXT_SECONDARY).clicked() {
                                    clear = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let count = self.workbench_files.len();
                        for (index, file) in self.workbench_files.iter().enumerate() {
                            let (fg, bg) = theme::kind_palette(file.kind);
                            if widgets::file_row(
                                ui,
                                file,
                                index,
                                Some(RowPill {
                                    text: file.kind.label(),
                                    fg,
                                    bg,
                                }),
                                true,
                            ) {
                                remove_index = Some(index);
                            }
                            if index + 1 < count {
                                widgets::row_divider(ui);
                            }
                        }
                    });

                if clear {
                    self.workbench_files.clear();
                    self.workbench_notice = None;
                } else if let Some(index) = remove_index {
                    if index < self.workbench_files.len() {
                        self.workbench_files.remove(index);
                    }
                }

                if !self.workbench_files.is_empty() {
                    ui.add_space(12.0);
                    let jpg_ready = self
                        .workbench_files
                        .iter()
                        .filter(|file| is_jpg_source(file))
                        .count();
                    let mp4_ready = self
                        .workbench_files
                        .iter()
                        .filter(|file| is_mp4_source(file))
                        .count();
                    let mp3_ready = self
                        .workbench_files
                        .iter()
                        .filter(|file| is_mp3_source(file))
                        .count();
                    let others = self.workbench_files.len() - jpg_ready - mp4_ready - mp3_ready;
                    let mut send_to_jpg = false;
                    let mut send_to_mp4 = false;
                    let mut send_to_mp3 = false;
                    if jpg_ready > 0 || mp4_ready > 0 || mp3_ready > 0 {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if jpg_ready > 0 {
                                let label = format!("把 {jpg_ready} 张图片送入「转为 JPG」");
                                if widgets::primary_button(ui, &label, true, 0.0).clicked() {
                                    send_to_jpg = true;
                                }
                            }
                            if mp4_ready > 0 {
                                let label = format!("把 {mp4_ready} 个视频送入「转为 MP4」");
                                if widgets::primary_button(ui, &label, true, 0.0).clicked() {
                                    send_to_mp4 = true;
                                }
                            }
                            if mp3_ready > 0 {
                                let label = format!("把 {mp3_ready} 个音频送入「转为 MP3」");
                                if widgets::primary_button(ui, &label, true, 0.0).clicked() {
                                    send_to_mp3 = true;
                                }
                            }
                            if others > 0 {
                                ui.label(
                                    RichText::new(format!("其余 {others} 个文件暂未找到可用入口"))
                                        .font(theme::regular(12.5))
                                        .color(theme::MUTED),
                                );
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("已识别到的文件暂无可用入口，对应功能仍在开发中。")
                                .font(theme::regular(13.0))
                                .color(theme::TEXT_SECONDARY),
                        );
                    }

                    if send_to_jpg {
                        let moving: Vec<FileItem> = self
                            .workbench_files
                            .iter()
                            .filter(|file| is_jpg_source(file))
                            .cloned()
                            .collect();
                        self.workbench_files.retain(|file| !is_jpg_source(file));
                        let paths = moving.into_iter().map(|file| file.path).collect();
                        self.add_to_jpg(paths);
                        self.open_target("image-jpg");
                    }
                    if send_to_mp4 {
                        let moving: Vec<FileItem> = self
                            .workbench_files
                            .iter()
                            .filter(|file| is_mp4_source(file))
                            .cloned()
                            .collect();
                        self.workbench_files.retain(|file| !is_mp4_source(file));
                        let paths = moving.into_iter().map(|file| file.path).collect();
                        self.add_to_mp4(paths);
                        self.open_target("media-mp4");
                    }
                    if send_to_mp3 {
                        let moving: Vec<FileItem> = self
                            .workbench_files
                            .iter()
                            .filter(|file| is_mp3_source(file))
                            .cloned()
                            .collect();
                        self.workbench_files.retain(|file| !is_mp3_source(file));
                        let paths = moving.into_iter().map(|file| file.path).collect();
                        self.add_to_mp3(paths);
                        self.open_target("media-mp3");
                    }
                }
                ui.add_space(20.0);
            }

            // 按类型浏览
            ui.label(
                RichText::new("按类型浏览")
                    .font(theme::bold(17.0))
                    .color(theme::TEXT),
            );
            ui.add_space(10.0);
            let gap = 14.0;
            let card_width = ((ui.available_width() - gap * 2.0) / 3.0).floor();
            let mut goto: Option<&'static str> = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for category in Category::ALL {
                    if widgets::category_card(ui, category, card_width).clicked() {
                        if let Some(entry) = category_targets(category).next() {
                            goto = Some(entry.id);
                        }
                    }
                }
            });
            if let Some(id) = goto {
                self.open_target(id);
            }
            ui.add_space(20.0);
        });
    }
}
