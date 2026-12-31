//! 应用状态、导航与页面调度。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use formatcube_core::{
    Category, FileKind, ToolProbe, category_targets, detect_kind, find_target, format_label, format_size,
    probe_ffmpeg, probe_soffice,
};
use formatcube_image::{JpegOptions as EngineJpegOptions, SizeSpec};
use formatcube_media::{HardwareProbes, Mp3Options, Mp4Options};

use crate::convert::{ConflictPolicy, ConvertEvent, ConvertOutcome, JpegJob, spawn_jpeg_batch};
use crate::ico::{IcoEntry, IcoEvent, IcoJob, IcoOptions, IcoOutcome, IcoStatus, spawn_ico_batch};
use crate::icons::{self, Glyph};
use crate::mp3::{Mp3Entry, Mp3Event, Mp3Job, Mp3Outcome, Mp3Status, spawn_mp3_batch};
use crate::mp4::{Mp4Entry, Mp4Event, Mp4Job, Mp4Outcome, Mp4Status, spawn_mp4_batch};
use crate::theme;
use crate::tool_settings::ToolOverrides;
use crate::widgets;

/// 侧边栏总宽度（含左右内边距）。
pub const SIDEBAR_WIDTH: f32 = 268.0;

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    load_png_texture(ctx, "formatcube-logo", include_bytes!("../../../assets/logo.png"))
}

fn load_png_texture(ctx: &egui::Context, name: &str, bytes: &'static [u8]) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR))
}

/// 显卡加速卡片使用的四个厂商图标。
pub(crate) struct HardwareLogos {
    pub(crate) nvidia: egui::TextureHandle,
    pub(crate) intel: egui::TextureHandle,
    pub(crate) amd: egui::TextureHandle,
    pub(crate) cpu: egui::TextureHandle,
}

fn load_hardware_logos(ctx: &egui::Context) -> Option<HardwareLogos> {
    Some(HardwareLogos {
        nvidia: load_png_texture(
            ctx,
            "hw-nvidia",
            include_bytes!("../../../assets/nvidia-logo.png"),
        )?,
        intel: load_png_texture(ctx, "hw-intel", include_bytes!("../../../assets/intel-logo.png"))?,
        amd: load_png_texture(ctx, "hw-amd", include_bytes!("../../../assets/amd-logo.png"))?,
        cpu: load_png_texture(ctx, "hw-cpu", include_bytes!("../../../assets/cpu-logo.png"))?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Workbench,
    Target(&'static str),
    Settings,
}

impl Page {
    /// 用作滚动区域的 id，让每个页面记住自己的滚动位置。
    pub fn key(self) -> &'static str {
        match self {
            Self::Workbench => "workbench",
            Self::Target(id) => id,
            Self::Settings => "settings",
        }
    }
}

/// 列表里的一个源文件。
#[derive(Debug, Clone)]
pub struct FileItem {
    pub path: PathBuf,
    pub name: String,
    pub size: Option<u64>,
    pub format: String,
    pub kind: FileKind,
}

impl FileItem {
    pub fn from_path(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let size = std::fs::metadata(&path)
            .ok()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len());
        let format = format_label(&path);
        let kind = detect_kind(&path);
        Self {
            path,
            name,
            size,
            format,
            kind,
        }
    }

    pub fn size_label(&self) -> String {
        self.size.map(format_size).unwrap_or_else(|| "—".to_owned())
    }

    pub fn parent_label(&self) -> String {
        self.path
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default()
    }
}

/// “转为 JPG”页面的选项。
pub struct JpgOptions {
    pub quality: u8,
    pub sizing: usize,
    /// 自定义尺寸，普通位图和矢量图共用。
    pub custom_size: SizeSpec,
    /// 保持原始尺寸时，矢量图片单独使用的输出尺寸；不影响普通位图。
    pub vector_size: SizeSpec,
    pub conflict: usize,
    /// 透明区域合成用的背景色（RGB）。
    pub background: [u8; 3],
    /// 0 = 与源文件同目录（默认），1 = 自定义目录。
    pub output_mode: usize,
}

impl Default for JpgOptions {
    fn default() -> Self {
        Self {
            quality: 80,
            sizing: 0,
            custom_size: SizeSpec {
                width: 1920,
                height: 1080,
                keep_aspect: true,
            },
            vector_size: SizeSpec {
                width: 1024,
                height: 1024,
                keep_aspect: true,
            },
            conflict: 0,
            background: [255, 255, 255],
            output_mode: 0,
        }
    }
}

impl JpgOptions {
    pub fn to_engine(&self) -> EngineJpegOptions {
        let (raster_size, vector_size) = if self.sizing == 1 {
            (Some(self.custom_size), self.custom_size)
        } else {
            (None, self.vector_size)
        };
        EngineJpegOptions {
            quality: self.quality,
            raster_size,
            vector_size,
            background: self.background,
        }
    }

    pub fn conflict_policy(&self) -> ConflictPolicy {
        ConflictPolicy::from_index(self.conflict)
    }
}

/// “转为 JPG”页面里一个文件的状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JpgStatus {
    Pending,
    Running,
    Done {
        output: PathBuf,
        width: u32,
        height: u32,
        bytes: u64,
    },
    Skipped {
        output: PathBuf,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

/// “转为 JPG”页面里的一行：源文件 + 当前状态。
#[derive(Debug, Clone)]
pub struct JpgEntry {
    pub file: FileItem,
    pub status: JpgStatus,
    /// 该图片是否真的含有透明像素；决定是否显示透明背景颜色设置。
    pub has_transparency: bool,
}

impl JpgEntry {
    pub fn pending(file: FileItem) -> Self {
        let has_transparency = formatcube_image::has_transparency(&file.path);
        Self {
            file,
            status: JpgStatus::Pending,
            has_transparency,
        }
    }
}

/// 本机外部程序的探测结果。
pub struct ToolState {
    pub ffmpeg: ToolProbe,
    pub soffice: ToolProbe,
}

impl ToolState {
    pub(crate) fn detect_with(overrides: &ToolOverrides) -> Self {
        Self {
            ffmpeg: overrides
                .ffmpeg
                .as_ref()
                .filter(|path| path.is_file())
                .map(|path| ToolProbe {
                    found: Some(path.clone()),
                })
                .unwrap_or_else(probe_ffmpeg),
            soffice: overrides
                .soffice
                .as_ref()
                .filter(|path| path.is_file())
                .map(|path| ToolProbe {
                    found: Some(path.clone()),
                })
                .unwrap_or_else(probe_soffice),
        }
    }
}

pub struct FormatCubeApp {
    pub(crate) page: Page,
    /// 三个分类是否被折叠。
    pub(crate) collapsed: [bool; 3],
    pub(crate) workbench_files: Vec<FileItem>,
    pub(crate) workbench_notice: Option<String>,
    pub(crate) jpg_entries: Vec<JpgEntry>,
    pub(crate) jpg_notice: Option<String>,
    pub(crate) jpg_options: JpgOptions,
    pub(crate) jpg_receiver: Option<Receiver<ConvertEvent>>,
    pub(crate) jpg_cancel: Option<Arc<AtomicBool>>,
    pub(crate) jpg_output_dir: Option<PathBuf>,
    pub(crate) jpg_hex_input: String,
    pub(crate) jpg_color_panel_open: bool,
    pub(crate) ico_entries: Vec<IcoEntry>,
    pub(crate) ico_notice: Option<String>,
    pub(crate) ico_options: IcoOptions,
    pub(crate) ico_receiver: Option<Receiver<IcoEvent>>,
    pub(crate) ico_cancel: Option<Arc<AtomicBool>>,
    pub(crate) ico_output_dir: Option<PathBuf>,
    pub(crate) mp4_entries: Vec<Mp4Entry>,
    pub(crate) mp4_notice: Option<String>,
    pub(crate) mp4_options: Mp4Options,
    pub(crate) mp4_receiver: Option<Receiver<Mp4Event>>,
    pub(crate) mp4_cancel: Option<Arc<AtomicBool>>,
    pub(crate) hardware_probes: Option<HardwareProbes>,
    pub(crate) hardware_receiver: Option<Receiver<HardwareProbes>>,
    pub(crate) mp3_entries: Vec<Mp3Entry>,
    pub(crate) mp3_notice: Option<String>,
    pub(crate) mp3_options: Mp3Options,
    pub(crate) mp3_receiver: Option<Receiver<Mp3Event>>,
    pub(crate) mp3_cancel: Option<Arc<AtomicBool>>,
    pub(crate) logo_texture: Option<egui::TextureHandle>,
    pub(crate) hw_logos: Option<HardwareLogos>,
    pub(crate) cnb_logo: Option<egui::TextureHandle>,
    pub(crate) github_logo: Option<egui::TextureHandle>,
    pub(crate) tool_overrides: ToolOverrides,
    pub(crate) settings_notice: Option<String>,
    pub(crate) settings_notice_warning: bool,
    pub(crate) tools: ToolState,
}

impl FormatCubeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let logo_texture = load_logo_texture(&cc.egui_ctx);
        let hw_logos = load_hardware_logos(&cc.egui_ctx);
        let cnb_logo = load_png_texture(
            &cc.egui_ctx,
            "repo-cnb",
            include_bytes!("../../../assets/cnb.png"),
        );
        let github_logo = load_png_texture(
            &cc.egui_ctx,
            "repo-github",
            include_bytes!("../../../assets/github.png"),
        );
        // 启用 screenshot 特性时会在下方修改初始页面，其余构建不需要 mut。
        #[allow(unused_mut)]
        let mut app = Self::default_state();
        app.logo_texture = logo_texture;
        app.hw_logos = hw_logos;
        app.cnb_logo = cnb_logo;
        app.github_logo = github_logo;

        // 仅用于开发时渲染不同页面的截图；正常构建不会包含这段逻辑。
        #[cfg(feature = "screenshot")]
        {
            let state = std::env::var("FORMATCUBE_PREVIEW_STATE").unwrap_or_else(|_| "workbench".to_owned());
            let files: Vec<PathBuf> = std::env::var("FORMATCUBE_PREVIEW_FILES")
                .map(|value| {
                    value
                        .split(';')
                        .filter(|part| !part.is_empty())
                        .map(PathBuf::from)
                        .collect()
                })
                .unwrap_or_default();
            if let Ok(mode) = std::env::var("FORMATCUBE_PREVIEW_OPTIONS") {
                match mode.as_str() {
                    "resize" => {
                        app.jpg_options.sizing = 1;
                        app.jpg_options.custom_size = SizeSpec {
                            width: 1280,
                            height: 720,
                            keep_aspect: true,
                        };
                    }
                    "overwrite" => {
                        app.jpg_options.conflict = 2;
                    }
                    "color" => {
                        app.jpg_options.background = [47, 111, 237];
                        app.jpg_hex_input = crate::color::to_hex(app.jpg_options.background);
                    }
                    "ico-split" => {
                        app.ico_options.file_mode = 1;
                    }
                    _ => {}
                }
            }
            if let Ok(dir) = std::env::var("FORMATCUBE_PREVIEW_OUTPUT_DIR") {
                if !dir.is_empty() {
                    app.jpg_output_dir = Some(PathBuf::from(dir));
                    app.jpg_options.output_mode = 1;
                }
            }
            if std::env::var("FORMATCUBE_PREVIEW_COLOR_PANEL")
                .map(|value| !value.is_empty())
                .unwrap_or(false)
            {
                app.jpg_color_panel_open = true;
            }
            match state.as_str() {
                "jpg" => {
                    app.open_target("image-jpg");
                    if !files.is_empty() {
                        app.add_to_jpg(files);
                    }
                }
                "jpg-done" => {
                    app.open_target("image-jpg");
                    if !files.is_empty() {
                        app.add_to_jpg(files);
                        app.start_jpg_conversion(&cc.egui_ctx);
                        while app.jpg_receiver.is_some() {
                            app.poll_conversion();
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                }
                "ico" => {
                    app.open_target("image-ico");
                    if !files.is_empty() {
                        app.add_to_ico(files);
                    }
                }
                "mp4" | "mp4-done" => {
                    app.open_target("media-mp4");
                    if !files.is_empty() {
                        app.add_to_mp4(files);
                    }
                    app.ensure_hardware_probe(&cc.egui_ctx);
                    while app.hardware_probes.is_none() {
                        app.poll_hardware_probe();
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    if state == "mp4-done" {
                        app.start_mp4_conversion(&cc.egui_ctx);
                        while app.mp4_receiver.is_some() {
                            app.poll_mp4_conversion();
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                }
                "mp3" | "mp3-done" => {
                    app.open_target("media-mp3");
                    if !files.is_empty() {
                        app.add_to_mp3(files);
                    }
                    if state == "mp3-done" {
                        app.start_mp3_conversion(&cc.egui_ctx);
                        while app.mp3_receiver.is_some() {
                            app.poll_mp3_conversion();
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                }
                "workbench-files" => {
                    app.add_to_workbench(files);
                }
                "planned" => {
                    let id = std::env::var("FORMATCUBE_PREVIEW_TARGET")
                        .ok()
                        .and_then(|id| find_target(&id))
                        .map(|entry| entry.id)
                        .unwrap_or("media-webm");
                    app.open_target(id);
                }
                "settings" => {
                    app.page = Page::Settings;
                }
                _ => {}
            }
        }

        app
    }

    fn default_state() -> Self {
        let tool_overrides = ToolOverrides::load();
        let tools = ToolState::detect_with(&tool_overrides);
        Self {
            page: Page::Workbench,
            collapsed: [true; 3],
            workbench_files: Vec::new(),
            workbench_notice: None,
            jpg_entries: Vec::new(),
            jpg_notice: None,
            jpg_options: JpgOptions::default(),
            jpg_receiver: None,
            jpg_cancel: None,
            jpg_output_dir: None,
            jpg_hex_input: "#FFFFFF".to_owned(),
            jpg_color_panel_open: false,
            ico_entries: Vec::new(),
            ico_notice: None,
            ico_options: IcoOptions::default(),
            ico_receiver: None,
            ico_cancel: None,
            ico_output_dir: None,
            mp4_entries: Vec::new(),
            mp4_notice: None,
            mp4_options: Mp4Options::default(),
            mp4_receiver: None,
            mp4_cancel: None,
            hardware_probes: None,
            hardware_receiver: None,
            mp3_entries: Vec::new(),
            mp3_notice: None,
            mp3_options: Mp3Options::default(),
            mp3_receiver: None,
            mp3_cancel: None,
            logo_texture: None,
            hw_logos: None,
            cnb_logo: None,
            github_logo: None,
            tool_overrides,
            settings_notice: None,
            settings_notice_warning: false,
            tools,
        }
    }

    /// 从工作台按钮或分类卡片进入目标页时，自动展开它所属的分类。
    pub(crate) fn open_target(&mut self, id: &'static str) {
        let Some(entry) = find_target(id) else {
            return;
        };
        if let Some(index) = Category::ALL
            .iter()
            .position(|category| *category == entry.category)
        {
            self.collapsed = [true; 3];
            self.collapsed[index] = false;
        }
        self.page = Page::Target(entry.id);
    }

    // ── 文件加入 ──────────────────────────────────────────────────────────

    /// 把文件放进工作台，返回被忽略的数量。
    pub(crate) fn add_to_workbench(&mut self, paths: Vec<PathBuf>) -> usize {
        let mut ignored = 0;
        for path in paths {
            if !path.is_file() {
                ignored += 1;
                continue;
            }
            let item = FileItem::from_path(path);
            if item.kind == FileKind::Unknown {
                ignored += 1;
                continue;
            }
            if self.workbench_files.iter().any(|file| file.path == item.path) {
                continue;
            }
            self.workbench_files.push(item);
        }
        self.workbench_notice = (ignored > 0).then(|| format!("已忽略 {ignored} 个无法识别类型的文件。"));
        ignored
    }

    /// 把文件加入“转为 JPG”页面。只接受该入口声明的源格式。
    pub(crate) fn add_to_jpg(&mut self, paths: Vec<PathBuf>) -> usize {
        if self.jpg_receiver.is_some() {
            return 0;
        }
        let mut ignored = 0;
        let accepts = find_target("image-jpg").map(|entry| entry.accepts).unwrap_or(&[]);
        for path in paths {
            if !path.is_file() {
                ignored += 1;
                continue;
            }
            let item = FileItem::from_path(path);
            let supported = accepts
                .iter()
                .any(|format| format.eq_ignore_ascii_case(&item.format));
            if !supported {
                ignored += 1;
                continue;
            }
            if self.jpg_entries.iter().any(|entry| entry.file.path == item.path) {
                continue;
            }
            self.jpg_entries.push(JpgEntry::pending(item));
        }
        self.jpg_notice = (ignored > 0).then(|| {
            format!("已忽略 {ignored} 个不支持的文件：需要 PNG、WebP、BMP、TIFF、GIF 或 SVG 图片。")
        });
        ignored
    }

    pub(crate) fn handle_drop(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        match self.page {
            Page::Workbench => {
                self.add_to_workbench(paths);
            }
            Page::Target("image-jpg") => {
                if self.jpg_receiver.is_some() {
                    self.jpg_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
                } else {
                    self.add_to_jpg(paths);
                }
            }
            Page::Target("image-ico") => {
                if self.ico_receiver.is_some() {
                    self.ico_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
                } else {
                    self.add_to_ico(paths);
                }
            }
            Page::Target("media-mp4") => {
                if self.mp4_receiver.is_some() {
                    self.mp4_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
                } else {
                    self.add_to_mp4(paths);
                }
            }
            Page::Target("media-mp3") => {
                if self.mp3_receiver.is_some() {
                    self.mp3_notice = Some("转换进行中，完成或取消后再添加文件。".to_owned());
                } else {
                    self.add_to_mp3(paths);
                }
            }
            Page::Target(id) => {
                let label = find_target(id).map(|entry| entry.label).unwrap_or("该入口");
                self.add_to_workbench(paths);
                self.page = Page::Workbench;
                self.workbench_notice = Some(format!("「{label}」还在开发中，文件已先放在工作台。"));
            }
            Page::Settings => {
                self.add_to_workbench(paths);
                self.page = Page::Workbench;
            }
        }
    }

    // ── JPG 批量转换 ──────────────────────────────────────────────────────

    pub(crate) fn is_jpg_cancel_requested(&self) -> bool {
        self.jpg_cancel
            .as_ref()
            .map(|token| token.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    /// 开始（或重新开始）一批 JPG 转换。
    pub(crate) fn start_jpg_conversion(&mut self, ctx: &egui::Context) {
        if self.jpg_receiver.is_some() || self.jpg_entries.is_empty() {
            return;
        }
        if self.jpg_options.output_mode == 1 && self.jpg_output_dir.is_none() {
            self.jpg_notice = Some("请先选择输出文件夹。".to_owned());
            return;
        }
        let output_dir = if self.jpg_options.output_mode == 1 {
            self.jpg_output_dir.clone()
        } else {
            None
        };
        let options = self.jpg_options.to_engine();
        let conflict = self.jpg_options.conflict_policy();
        let jobs: Vec<JpegJob> = self
            .jpg_entries
            .iter()
            .enumerate()
            .map(|(index, entry)| JpegJob {
                index,
                input: entry.file.path.clone(),
            })
            .collect();
        for entry in &mut self.jpg_entries {
            entry.status = JpgStatus::Pending;
        }
        let (receiver, cancel) = spawn_jpeg_batch(ctx.clone(), jobs, options, conflict, output_dir);
        self.jpg_receiver = Some(receiver);
        self.jpg_cancel = Some(cancel);
        self.jpg_notice = None;
    }

    pub(crate) fn cancel_jpg_conversion(&mut self) {
        if let Some(token) = &self.jpg_cancel {
            token.store(true, Ordering::Relaxed);
        }
    }

    /// 选择 JPG 的自定义输出文件夹；取消且此前没有选择过时，回到“与源文件同目录”。
    pub(crate) fn choose_jpg_output_dir(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("选择 JPG 输出文件夹 · 格式魔方");
        if let Some(dir) = &self.jpg_output_dir {
            dialog = dialog.set_directory(dir);
        }
        match dialog.pick_folder() {
            Some(dir) => {
                self.jpg_output_dir = Some(dir);
                self.jpg_options.output_mode = 1;
            }
            None => {
                if self.jpg_output_dir.is_none() {
                    self.jpg_options.output_mode = 0;
                }
            }
        }
    }

    /// 每帧开头调用，把后台线程的事件应用到文件列表。
    pub(crate) fn poll_conversion(&mut self) {
        let events: Vec<ConvertEvent> = match &self.jpg_receiver {
            Some(receiver) => receiver.try_iter().collect(),
            None => return,
        };
        for event in events {
            self.apply_convert_event(event);
        }
    }

    fn apply_convert_event(&mut self, event: ConvertEvent) {
        match event {
            ConvertEvent::Started { index } => {
                if let Some(entry) = self.jpg_entries.get_mut(index) {
                    entry.status = JpgStatus::Running;
                }
            }
            ConvertEvent::Finished { index, outcome } => {
                let Some(entry) = self.jpg_entries.get_mut(index) else {
                    return;
                };
                entry.status = match outcome {
                    ConvertOutcome::Done {
                        output,
                        width,
                        height,
                        bytes,
                    } => JpgStatus::Done {
                        output,
                        width,
                        height,
                        bytes,
                    },
                    ConvertOutcome::Skipped { output } => JpgStatus::Skipped { output },
                    ConvertOutcome::Failed { message } => JpgStatus::Failed { message },
                    ConvertOutcome::Cancelled => JpgStatus::Cancelled,
                };
            }
            ConvertEvent::AllDone => {
                self.jpg_receiver = None;
                self.jpg_cancel = None;
            }
        }
    }

    // ── ICO 批量转换 ──────────────────────────────────────────────────────

    pub(crate) fn add_to_ico(&mut self, paths: Vec<PathBuf>) -> usize {
        if self.ico_receiver.is_some() {
            return 0;
        }
        let mut ignored = 0;
        let accepts = find_target("image-ico").map(|entry| entry.accepts).unwrap_or(&[]);
        for path in paths {
            if !path.is_file() {
                ignored += 1;
                continue;
            }
            let item = FileItem::from_path(path);
            let supported = accepts
                .iter()
                .any(|format| format.eq_ignore_ascii_case(&item.format));
            if !supported {
                ignored += 1;
                continue;
            }
            if self.ico_entries.iter().any(|entry| entry.file.path == item.path) {
                continue;
            }
            self.ico_entries.push(IcoEntry::pending(item));
        }
        self.ico_notice = (ignored > 0).then(|| {
            format!("已忽略 {ignored} 个不支持的文件：需要 PNG、WebP、BMP、TIFF、GIF 或 SVG 图片。")
        });
        ignored
    }

    pub(crate) fn is_ico_cancel_requested(&self) -> bool {
        self.ico_cancel
            .as_ref()
            .map(|token| token.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    pub(crate) fn start_ico_conversion(&mut self, ctx: &egui::Context) {
        if self.ico_receiver.is_some() || self.ico_entries.is_empty() {
            return;
        }
        if self.ico_options.output_mode == 1 && self.ico_output_dir.is_none() {
            self.ico_notice = Some("请先选择输出文件夹。".to_owned());
            return;
        }
        if self.ico_options.selected_count() == 0 {
            self.ico_notice = Some("请至少选择一个输出尺寸。".to_owned());
            return;
        }
        let output_dir = if self.ico_options.output_mode == 1 {
            self.ico_output_dir.clone()
        } else {
            None
        };
        let jobs: Vec<IcoJob> = self
            .ico_entries
            .iter()
            .enumerate()
            .map(|(index, entry)| IcoJob {
                index,
                input: entry.file.path.clone(),
            })
            .collect();
        for entry in &mut self.ico_entries {
            entry.status = IcoStatus::Pending;
        }
        let (receiver, cancel) = spawn_ico_batch(ctx.clone(), jobs, self.ico_options.clone(), output_dir);
        self.ico_receiver = Some(receiver);
        self.ico_cancel = Some(cancel);
        self.ico_notice = None;
    }

    pub(crate) fn cancel_ico_conversion(&mut self) {
        if let Some(token) = &self.ico_cancel {
            token.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn choose_ico_output_dir(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("选择 ICO 输出文件夹 · 格式魔方");
        if let Some(dir) = &self.ico_output_dir {
            dialog = dialog.set_directory(dir);
        }
        match dialog.pick_folder() {
            Some(dir) => {
                self.ico_output_dir = Some(dir);
                self.ico_options.output_mode = 1;
            }
            None => {
                if self.ico_output_dir.is_none() {
                    self.ico_options.output_mode = 0;
                }
            }
        }
    }

    pub(crate) fn poll_ico_conversion(&mut self) {
        let events: Vec<IcoEvent> = match &self.ico_receiver {
            Some(receiver) => receiver.try_iter().collect(),
            None => return,
        };
        for event in events {
            self.apply_ico_event(event);
        }
    }

    fn apply_ico_event(&mut self, event: IcoEvent) {
        match event {
            IcoEvent::Started { index } => {
                if let Some(entry) = self.ico_entries.get_mut(index) {
                    entry.status = IcoStatus::Running;
                }
            }
            IcoEvent::Finished { index, outcome } => {
                let Some(entry) = self.ico_entries.get_mut(index) else {
                    return;
                };
                entry.status = match outcome {
                    IcoOutcome::Done {
                        outputs,
                        bytes,
                        skipped,
                    } => IcoStatus::Done {
                        outputs,
                        bytes,
                        skipped,
                    },
                    IcoOutcome::Skipped { outputs } => IcoStatus::Skipped { outputs },
                    IcoOutcome::Failed { message } => IcoStatus::Failed { message },
                    IcoOutcome::Cancelled => IcoStatus::Cancelled,
                };
            }
            IcoEvent::AllDone => {
                self.ico_receiver = None;
                self.ico_cancel = None;
            }
        }
    }

    // ── MP4 批量转换 ──────────────────────────────────────────────────────

    pub(crate) fn add_to_mp4(&mut self, paths: Vec<PathBuf>) -> usize {
        if self.mp4_receiver.is_some() {
            return 0;
        }
        let Some(ffmpeg) = self.tools.ffmpeg.found.clone() else {
            self.mp4_notice = Some("未检测到 FFmpeg，暂时无法读取视频信息。".to_owned());
            return 0;
        };
        let Some(ffprobe) = formatcube_media::ffprobe_path(&ffmpeg) else {
            self.mp4_notice = Some("未找到 ffprobe.exe（通常与 FFmpeg 在同一目录）。".to_owned());
            return 0;
        };
        let accepts = find_target("media-mp4").map(|entry| entry.accepts).unwrap_or(&[]);
        let mut ignored = 0;
        for path in paths {
            if !path.is_file() {
                ignored += 1;
                continue;
            }
            let item = FileItem::from_path(path);
            if !accepts
                .iter()
                .any(|format| format.eq_ignore_ascii_case(&item.format))
            {
                ignored += 1;
                continue;
            }
            if self.mp4_entries.iter().any(|entry| entry.file.path == item.path) {
                continue;
            }
            match formatcube_media::probe_media(&ffprobe, &item.path) {
                Ok(info) => self.mp4_entries.push(Mp4Entry {
                    file: item,
                    info,
                    status: Mp4Status::Pending,
                }),
                Err(_) => ignored += 1,
            }
        }
        self.mp4_notice = (ignored > 0).then(|| format!("已忽略 {ignored} 个不支持或无法读取的视频文件。"));
        ignored
    }

    pub(crate) fn ensure_hardware_probe(&mut self, ctx: &egui::Context) {
        if self.hardware_probes.is_some() || self.hardware_receiver.is_some() {
            return;
        }
        let Some(ffmpeg) = self.tools.ffmpeg.found.clone() else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let probe_ctx = ctx.clone();
        std::thread::spawn(move || {
            let probes = formatcube_media::probe_hardware(&ffmpeg);
            let _ = sender.send(probes);
            probe_ctx.request_repaint();
        });
        self.hardware_receiver = Some(receiver);
    }

    pub(crate) fn poll_hardware_probe(&mut self) {
        let Some(receiver) = &self.hardware_receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(probes) => {
                self.hardware_probes = Some(probes);
                self.hardware_receiver = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.hardware_probes = Some(HardwareProbes::default());
                self.hardware_receiver = None;
            }
        }
    }

    pub(crate) fn start_mp4_conversion(&mut self, ctx: &egui::Context) {
        if self.mp4_receiver.is_some() || self.mp4_entries.is_empty() {
            return;
        }
        let Some(ffmpeg) = self.tools.ffmpeg.found.clone() else {
            self.mp4_notice = Some("未检测到 FFmpeg。".to_owned());
            return;
        };
        let probes = self.hardware_probes.unwrap_or_default();
        let jobs: Vec<Mp4Job> = self
            .mp4_entries
            .iter()
            .enumerate()
            .map(|(index, entry)| Mp4Job {
                index,
                input: entry.file.path.clone(),
                info: entry.info.clone(),
            })
            .collect();
        for entry in &mut self.mp4_entries {
            entry.status = Mp4Status::Pending;
        }
        let (receiver, cancel) = spawn_mp4_batch(ctx.clone(), ffmpeg, jobs, self.mp4_options.clone(), probes);
        self.mp4_receiver = Some(receiver);
        self.mp4_cancel = Some(cancel);
        self.mp4_notice = None;
    }

    pub(crate) fn cancel_mp4_conversion(&mut self) {
        if let Some(token) = &self.mp4_cancel {
            token.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn poll_mp4_conversion(&mut self) {
        let events: Vec<Mp4Event> = match &self.mp4_receiver {
            Some(receiver) => receiver.try_iter().collect(),
            None => return,
        };
        for event in events {
            self.apply_mp4_event(event);
        }
    }

    fn apply_mp4_event(&mut self, event: Mp4Event) {
        match event {
            Mp4Event::Started { index } => {
                if let Some(entry) = self.mp4_entries.get_mut(index) {
                    entry.status = Mp4Status::Running { fraction: None };
                }
            }
            Mp4Event::Progress { index, fraction } => {
                if let Some(entry) = self.mp4_entries.get_mut(index) {
                    if matches!(entry.status, Mp4Status::Running { .. }) {
                        entry.status = Mp4Status::Running {
                            fraction: Some(fraction),
                        };
                    }
                }
            }
            Mp4Event::Finished { index, outcome } => {
                if let Some(entry) = self.mp4_entries.get_mut(index) {
                    entry.status = match outcome {
                        Mp4Outcome::Done { output, bytes } => Mp4Status::Done { output, bytes },
                        Mp4Outcome::Failed { message } => Mp4Status::Failed { message },
                        Mp4Outcome::Cancelled => Mp4Status::Cancelled,
                    };
                }
            }
            Mp4Event::AllDone => {
                self.mp4_receiver = None;
                self.mp4_cancel = None;
            }
        }
    }

    pub(crate) fn is_mp4_cancel_requested(&self) -> bool {
        self.mp4_cancel
            .as_ref()
            .map(|token| token.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    // ── MP3 批量转换 ──────────────────────────────────────────────────────

    pub(crate) fn add_to_mp3(&mut self, paths: Vec<PathBuf>) -> usize {
        if self.mp3_receiver.is_some() {
            return 0;
        }
        let Some(ffmpeg) = self.tools.ffmpeg.found.clone() else {
            self.mp3_notice = Some("未检测到 FFmpeg，暂时无法读取音频信息。".to_owned());
            return 0;
        };
        let Some(ffprobe) = formatcube_media::ffprobe_path(&ffmpeg) else {
            self.mp3_notice = Some("未找到 ffprobe.exe（通常与 FFmpeg 在同一目录）。".to_owned());
            return 0;
        };
        let accepts = find_target("media-mp3").map(|entry| entry.accepts).unwrap_or(&[]);
        let mut ignored = 0;
        for path in paths {
            if !path.is_file() {
                ignored += 1;
                continue;
            }
            let item = FileItem::from_path(path);
            if !accepts
                .iter()
                .any(|format| format.eq_ignore_ascii_case(&item.format))
            {
                ignored += 1;
                continue;
            }
            if self.mp3_entries.iter().any(|entry| entry.file.path == item.path) {
                continue;
            }
            match formatcube_media::probe_audio(&ffprobe, &item.path) {
                Ok(info) => self.mp3_entries.push(Mp3Entry {
                    file: item,
                    info,
                    status: Mp3Status::Pending,
                }),
                Err(_) => ignored += 1,
            }
        }
        self.mp3_notice = (ignored > 0).then(|| format!("已忽略 {ignored} 个不支持或没有音轨的文件。"));
        ignored
    }

    pub(crate) fn start_mp3_conversion(&mut self, ctx: &egui::Context) {
        if self.mp3_receiver.is_some() || self.mp3_entries.is_empty() {
            return;
        }
        let Some(ffmpeg) = self.tools.ffmpeg.found.clone() else {
            self.mp3_notice = Some("未检测到 FFmpeg。".to_owned());
            return;
        };
        let jobs: Vec<Mp3Job> = self
            .mp3_entries
            .iter()
            .enumerate()
            .map(|(index, entry)| Mp3Job {
                index,
                input: entry.file.path.clone(),
                info: entry.info.clone(),
            })
            .collect();
        for entry in &mut self.mp3_entries {
            entry.status = Mp3Status::Pending;
        }
        let (receiver, cancel) = spawn_mp3_batch(ctx.clone(), ffmpeg, jobs, self.mp3_options.clone());
        self.mp3_receiver = Some(receiver);
        self.mp3_cancel = Some(cancel);
        self.mp3_notice = None;
    }

    pub(crate) fn cancel_mp3_conversion(&mut self) {
        if let Some(token) = &self.mp3_cancel {
            token.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn poll_mp3_conversion(&mut self) {
        let events: Vec<Mp3Event> = match &self.mp3_receiver {
            Some(receiver) => receiver.try_iter().collect(),
            None => return,
        };
        for event in events {
            self.apply_mp3_event(event);
        }
    }

    fn apply_mp3_event(&mut self, event: Mp3Event) {
        match event {
            Mp3Event::Started { index } => {
                if let Some(entry) = self.mp3_entries.get_mut(index) {
                    entry.status = Mp3Status::Running { fraction: None };
                }
            }
            Mp3Event::Progress { index, fraction } => {
                if let Some(entry) = self.mp3_entries.get_mut(index) {
                    if matches!(entry.status, Mp3Status::Running { .. }) {
                        entry.status = Mp3Status::Running {
                            fraction: Some(fraction),
                        };
                    }
                }
            }
            Mp3Event::Finished { index, outcome } => {
                if let Some(entry) = self.mp3_entries.get_mut(index) {
                    entry.status = match outcome {
                        Mp3Outcome::Done { output, bytes } => Mp3Status::Done { output, bytes },
                        Mp3Outcome::Failed { message } => Mp3Status::Failed { message },
                        Mp3Outcome::Cancelled => Mp3Status::Cancelled,
                    };
                }
            }
            Mp3Event::AllDone => {
                self.mp3_receiver = None;
                self.mp3_cancel = None;
            }
        }
    }

    pub(crate) fn is_mp3_cancel_requested(&self) -> bool {
        self.mp3_cancel
            .as_ref()
            .map(|token| token.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    // ── 侧边栏 ────────────────────────────────────────────────────────────

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;

        // 品牌
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(48.0, 44.0), Sense::hover());
            if let Some(texture) = &self.logo_texture {
                let logo_height = 40.0_f32;
                let logo_width = logo_height * 393.0 / 330.0;
                let logo_rect = Rect::from_center_size(rect.center(), Vec2::new(logo_width, logo_height));
                ui.painter().image(
                    texture.id(),
                    logo_rect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                icons::paint_logo(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), Vec2::splat(38.0)),
                );
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(2.0);
                ui.label(
                    RichText::new("格式魔方")
                        .font(theme::bold(24.0))
                        .color(theme::TEXT),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new("FormatCube")
                        .font(theme::regular(11.5))
                        .color(theme::MUTED),
                );
            });
        });
        ui.add_space(26.0);

        let workbench_selected = self.page == Page::Workbench;
        if widgets::nav_row(
            ui,
            "工作台",
            None,
            workbench_selected,
            44.0,
            12.0,
            Some(Glyph::Grid),
        )
        .clicked()
        {
            self.page = Page::Workbench;
        }
        ui.add_space(18.0);

        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new("转换分类")
                    .font(theme::bold(11.5))
                    .color(theme::MUTED),
            );
        });
        ui.add_space(8.0);

        let footer_reserve = 60.0;
        let nav_height = (ui.available_height() - footer_reserve).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("sidebar-nav")
            .max_height(nav_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, category) in Category::ALL.into_iter().enumerate() {
                    let expanded = !self.collapsed[index];
                    let mut toggle = false;
                    let mut goto: Option<&'static str> = None;
                    Frame::new()
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::symmetric(6, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if widgets::category_header(ui, category, expanded).clicked() {
                                toggle = true;
                            }
                            if expanded {
                                ui.add_space(2.0);
                                let (line_rect, _) = ui.allocate_exact_size(
                                    Vec2::new((ui.available_width() - 16.0).max(20.0), 1.0),
                                    Sense::hover(),
                                );
                                ui.painter().line_segment(
                                    [line_rect.left_center(), line_rect.right_center()],
                                    Stroke::new(1.0, theme::BORDER),
                                );
                                ui.add_space(4.0);
                                for entry in category_targets(category) {
                                    let selected = self.page == Page::Target(entry.id);
                                    if widgets::target_row(ui, entry, selected).clicked() {
                                        goto = Some(entry.id);
                                    }
                                }
                                ui.add_space(4.0);
                            }
                        });
                    if toggle {
                        if self.collapsed[index] {
                            // 手风琴：展开一个分组时，折叠另外两个分组。
                            self.collapsed = [true; 3];
                            self.collapsed[index] = false;
                        } else {
                            self.collapsed[index] = true;
                        }
                    }
                    if let Some(id) = goto {
                        self.page = Page::Target(id);
                    }
                    ui.add_space(10.0);
                }
            });

        // 底部设置入口
        let remaining = ui.available_height();
        if remaining > 53.0 {
            ui.add_space(remaining - 53.0);
        }
        let (line_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().line_segment(
            [line_rect.left_center(), line_rect.right_center()],
            Stroke::new(1.0, theme::BORDER),
        );
        ui.add_space(8.0);
        if widgets::nav_row(
            ui,
            "设置",
            None,
            self.page == Page::Settings,
            44.0,
            12.0,
            Some(Glyph::Sliders),
        )
        .clicked()
        {
            self.page = Page::Settings;
        }
    }

    // ── 中央内容 ──────────────────────────────────────────────────────────

    fn page_body(&mut self, ui: &mut Ui) {
        let page = self.page;
        egui::ScrollArea::vertical()
            .id_salt(("page-scroll", page.key()))
            .auto_shrink([false, false])
            .show(ui, |ui| match page {
                Page::Workbench => self.workbench_page(ui),
                Page::Target(id) => {
                    if let Some(entry) = find_target(id) {
                        self.target_page(ui, entry);
                    } else {
                        self.workbench_page(ui);
                    }
                }
                Page::Settings => self.settings_page(ui),
            });
    }

    /// 拖拽文件悬停在窗口上方时的全屏提示。
    fn drop_overlay(&self, ui: &Ui) {
        let hovering = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let rect = ui.max_rect();
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(0xF5, 0xF6, 0xF8, 240),
        );
        let card = Rect::from_center_size(rect.center(), Vec2::new(430.0, 170.0));
        painter.rect(
            card,
            CornerRadius::same(20),
            theme::CARD,
            Stroke::new(2.0, theme::ACCENT),
            StrokeKind::Inside,
        );
        let center_x = card.center().x;
        icons::paint(
            painter,
            egui::pos2(center_x, card.center().y - 34.0),
            32.0,
            Glyph::Upload,
            theme::ACCENT,
        );
        painter.text(
            egui::pos2(center_x, card.center().y + 12.0),
            Align2::CENTER_CENTER,
            "松开鼠标，把文件放进魔方",
            theme::bold(18.0),
            theme::TEXT,
        );
        painter.text(
            egui::pos2(center_x, card.center().y + 42.0),
            Align2::CENTER_CENTER,
            "文件只会在本机处理，不会上传",
            theme::regular(13.0),
            theme::TEXT_SECONDARY,
        );
    }
}

impl eframe::App for FormatCubeApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll_conversion();
        self.poll_ico_conversion();
        self.poll_hardware_probe();
        self.poll_mp4_conversion();
        self.poll_mp3_conversion();
        let dropped: Vec<PathBuf> = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.handle_drop(dropped);
        }

        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(SIDEBAR_WIDTH)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(Margin::symmetric(18, 22)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin {
                left: 34,
                right: 34,
                top: 16,
                bottom: 24,
            }))
            .show(ui, |ui| {
                self.page_body(ui);
                self.drop_overlay(ui);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    /// 每个测试独享一个临时目录，结束后自动清理。
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("formatcube-test-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.path.join(name);
            fs::write(&path, b"formatcube test fixture").unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn workbench_accepts_known_files_and_deduplicates() {
        let dir = TempDir::new();
        let png = dir.file("a.png");
        let mp4 = dir.file("b.mp4");
        let unknown = dir.file("c.xyz");
        let mut app = FormatCubeApp::default_state();

        let ignored = app.add_to_workbench(vec![png.clone(), mp4, unknown, png.clone()]);
        assert_eq!(ignored, 1);
        assert_eq!(app.workbench_files.len(), 2);
        assert_eq!(app.workbench_files[0].format, "PNG");
        assert_eq!(app.workbench_files[1].kind, FileKind::Video);
        assert!(app.workbench_notice.as_deref().unwrap().contains("1 个"));

        // 重复添加同一文件会被静默去重，不算作“忽略”。
        assert_eq!(app.add_to_workbench(vec![png]), 0);
        assert_eq!(app.workbench_files.len(), 2);
        assert!(app.workbench_notice.is_none());
    }

    #[test]
    fn jpg_page_only_accepts_declared_sources() {
        let dir = TempDir::new();
        let png = dir.file("a.png");
        let webp = dir.file("b.webp");
        let jpg = dir.file("c.jpg");
        let mp4 = dir.file("d.mp4");
        let svg = dir.file("e.svg");
        let mut app = FormatCubeApp::default_state();
        app.page = Page::Target("image-jpg");

        let ignored = app.add_to_jpg(vec![png, webp, jpg, mp4, svg]);
        assert_eq!(ignored, 2);
        let formats: Vec<_> = app
            .jpg_entries
            .iter()
            .map(|entry| entry.file.format.as_str())
            .collect();
        assert_eq!(formats, ["PNG", "WEBP", "SVG"]);
        assert!(app.jpg_notice.as_deref().unwrap().contains("2 个"));
    }

    #[test]
    fn jpg_entries_record_whether_images_actually_have_transparency() {
        let dir = TempDir::new();
        let opaque = dir.path.join("opaque.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([10, 20, 30]))
            .save(&opaque)
            .unwrap();
        let transparent = dir.path.join("transparent.png");
        let mut rgba = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        rgba.put_pixel(1, 1, image::Rgba([10, 20, 30, 0]));
        rgba.save(&transparent).unwrap();

        let mut app = FormatCubeApp::default_state();
        let svg = dir.path.join("transparent.svg");
        fs::write(
            &svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect x="2" y="2" width="4" height="4" fill="#ff0000"/></svg>"##,
        )
        .unwrap();
        app.add_to_jpg(vec![opaque, transparent, svg]);
        assert_eq!(app.jpg_entries.len(), 3);
        assert!(!app.jpg_entries[0].has_transparency);
        assert!(app.jpg_entries[1].has_transparency);
        assert!(app.jpg_entries[2].has_transparency);
    }

    #[test]
    fn ico_page_only_accepts_declared_sources() {
        let dir = TempDir::new();
        let png = dir.file("a.png");
        let svg = dir.file("b.svg");
        let jpg = dir.file("c.jpg");
        let psd = dir.file("d.psd");
        let mut app = FormatCubeApp::default_state();
        app.page = Page::Target("image-ico");

        let ignored = app.add_to_ico(vec![png, svg, jpg, psd]);
        assert_eq!(ignored, 2);
        let formats: Vec<_> = app
            .ico_entries
            .iter()
            .map(|entry| entry.file.format.as_str())
            .collect();
        assert_eq!(formats, ["PNG", "SVG"]);
        assert!(app.ico_notice.as_deref().unwrap().contains("2 个"));
    }

    #[test]
    fn dropping_on_planned_page_goes_to_workbench() {
        let dir = TempDir::new();
        let mp4 = dir.file("movie.mp4");
        let mut app = FormatCubeApp::default_state();
        app.page = Page::Target("media-webm");

        app.handle_drop(vec![mp4]);
        assert_eq!(app.page, Page::Workbench);
        assert_eq!(app.workbench_files.len(), 1);
        assert!(app.workbench_notice.as_deref().unwrap().contains("转为 WebM"));
    }

    #[test]
    fn dropping_on_jpg_page_keeps_only_images() {
        let dir = TempDir::new();
        let png = dir.file("photo.png");
        let pdf = dir.file("doc.pdf");
        let mut app = FormatCubeApp::default_state();
        app.page = Page::Target("image-jpg");

        app.handle_drop(vec![png, pdf]);
        assert_eq!(app.page, Page::Target("image-jpg"));
        assert_eq!(app.jpg_entries.len(), 1);
        assert_eq!(app.jpg_entries[0].file.name, "photo.png");
        assert!(app.jpg_notice.is_some());
    }

    #[test]
    fn sidebar_groups_are_collapsed_by_default() {
        let app = FormatCubeApp::default_state();
        assert_eq!(app.collapsed, [true; 3]);
        assert_eq!(app.page, Page::Workbench);
    }

    #[test]
    fn opening_a_target_expands_only_its_category() {
        let mut app = FormatCubeApp::default_state();
        app.open_target("media-mp4");
        assert_eq!(app.page, Page::Target("media-mp4"));
        assert!(!app.collapsed[1]);
        assert!(app.collapsed[0] && app.collapsed[2]);
    }

    #[test]
    fn jpg_options_map_to_engine_settings() {
        let mut options = JpgOptions::default();
        assert_eq!(
            options.to_engine(),
            EngineJpegOptions {
                quality: 80,
                raster_size: None,
                vector_size: SizeSpec {
                    width: 1024,
                    height: 1024,
                    keep_aspect: true,
                },
                background: [255, 255, 255],
            }
        );
        assert_eq!(options.output_mode, 0);
        options.background = [20, 60, 200];
        assert_eq!(options.to_engine().background, [20, 60, 200]);
        options.sizing = 1;
        options.custom_size = SizeSpec {
            width: 1280,
            height: 720,
            keep_aspect: false,
        };
        let engine = options.to_engine();
        assert_eq!(engine.raster_size, Some(options.custom_size));
        assert_eq!(engine.vector_size, options.custom_size);
        options.conflict = 2;
        assert_eq!(options.conflict_policy(), ConflictPolicy::Overwrite);
        options.conflict = 1;
        assert_eq!(options.conflict_policy(), ConflictPolicy::Skip);
        options.conflict = 0;
        assert_eq!(options.conflict_policy(), ConflictPolicy::AutoRename);
    }

    #[test]
    fn file_item_reports_size_and_parent() {
        let dir = TempDir::new();
        let png = dir.file("holiday.png");
        let item = FileItem::from_path(png);
        assert_eq!(item.name, "holiday.png");
        assert_eq!(item.kind, FileKind::Image);
        assert_eq!(item.size, Some(23));
        assert_eq!(item.size_label(), "23 B");
        assert_eq!(item.parent_label(), dir.path.display().to_string());
    }
}
