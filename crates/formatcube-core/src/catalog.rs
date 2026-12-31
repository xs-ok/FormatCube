//! 界面导航的数据源：三大分类，以及每个分类下的目标格式入口。

/// 顶层分类，按“源文件类别”划分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Image,
    Media,
    Document,
}

impl Category {
    pub const ALL: [Self; 3] = [Self::Image, Self::Media, Self::Document];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Media => "media",
            Self::Document => "document",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Media => "音视频",
            Self::Document => "文档",
        }
    }

    /// 工作台分类卡片上的一句话说明。
    pub const fn blurb(self) -> &'static str {
        match self {
            Self::Image => "照片、截图与图标，常见格式互相转换。",
            Self::Media => "视频转封装、转码，音频互转与提取。",
            Self::Document => "文档格式互转，以及 PDF 的常见处理。",
        }
    }

    /// 侧边栏分组标题下方的简短范围说明。
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Image => "照片、截图与图标",
            Self::Media => "视频与音频",
            Self::Document => "文档与 PDF",
        }
    }
}

/// 一个入口当前的开发阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 已经可用。
    Ready,
    /// 入口已保留，功能尚未开发。
    Planned,
}

impl Stage {
    /// 侧边栏里跟在名称后面的标记。
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Ready => "",
            Self::Planned => "（待开发）",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Ready => "可用",
            Self::Planned => "待开发",
        }
    }
}

/// 一个“转为某格式”的目标入口。
///
/// 后续接入转换引擎时，转换器按“源格式 → 目标格式”注册，
/// 界面再按本目录里的目标聚合展示，新增转换器不需要写新页面。
#[derive(Debug, Clone, Copy)]
pub struct TargetEntry {
    /// 稳定标识，用于界面状态与后续路由。
    pub id: &'static str,
    pub category: Category,
    /// 侧边栏与页面标题里的名称，如“转为 JPG”“PDF 转图片”。
    pub label: &'static str,
    /// 输出格式的简短名称，用于摘要与结果说明。
    pub output: &'static str,
    /// 这个入口适合什么场景，显示在页面标题下方。
    pub summary: &'static str,
    /// 计划支持的源格式（仅用于展示）。
    pub accepts: &'static [&'static str],
    pub stage: Stage,
}

/// 全部入口。顺序即侧边栏与工作台里的展示顺序。
pub static TARGETS: &[TargetEntry] = &[
    // ── 图片 ────────────────────────────────────────────────────────────
    TargetEntry {
        id: "image-jpg",
        category: Category::Image,
        label: "转为 JPG",
        output: "JPG",
        summary: "适合照片和追求小体积的场景；透明区域会填充背景色。",
        accepts: &["PNG", "WebP", "BMP", "TIFF", "GIF", "SVG"],
        stage: Stage::Ready,
    },
    TargetEntry {
        id: "image-ico",
        category: Category::Image,
        label: "转为 ICO",
        output: "ICO",
        summary: "把图片转换为 Windows 图标，保留透明通道，可同时包含多个尺寸。",
        accepts: &["SVG", "PNG", "WebP", "BMP", "TIFF", "GIF"],
        stage: Stage::Ready,
    },
    TargetEntry {
        id: "image-png",
        category: Category::Image,
        label: "转为 PNG",
        output: "PNG",
        summary: "无损压缩并保留透明通道，适合截图与需要反复编辑的图片。",
        accepts: &["JPG", "WebP", "BMP", "TIFF", "GIF", "SVG"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "image-webp",
        category: Category::Image,
        label: "转为 WebP",
        output: "WebP",
        summary: "面向网页与聊天分享，兼顾小体积和不错的画质。",
        accepts: &["PNG", "JPG", "BMP", "TIFF", "GIF"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "image-bmp",
        category: Category::Image,
        label: "转为 BMP",
        output: "BMP",
        summary: "不压缩的通用位图，适合旧软件与特定设备。",
        accepts: &["PNG", "JPG", "WebP", "TIFF", "GIF"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "image-tiff",
        category: Category::Image,
        label: "转为 TIFF",
        output: "TIFF",
        summary: "适合印刷与归档的无损位图格式。",
        accepts: &["PNG", "JPG", "WebP", "BMP", "GIF"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "image-pdf",
        category: Category::Image,
        label: "转为 PDF",
        output: "PDF",
        summary: "把多张图片合并成一个便于分享和打印的 PDF 文档。",
        accepts: &["PNG", "JPG", "WebP", "BMP", "TIFF"],
        stage: Stage::Planned,
    },
    // ── 音视频 ──────────────────────────────────────────────────────────
    TargetEntry {
        id: "media-mp4",
        category: Category::Media,
        label: "转为 MP4",
        output: "MP4",
        summary: "兼容性最好的视频格式，默认使用 H.264 + AAC。",
        accepts: &["MKV", "WebM", "MOV", "AVI", "FLV", "WMV"],
        stage: Stage::Ready,
    },
    TargetEntry {
        id: "media-webm",
        category: Category::Media,
        label: "转为 WebM",
        output: "WebM",
        summary: "适合网页播放的开放格式，默认使用 VP9 + Opus。",
        accepts: &["MP4", "MKV", "MOV", "AVI"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "media-mkv",
        category: Category::Media,
        label: "转为 MKV",
        output: "MKV",
        summary: "可容纳多条音轨与字幕的封装格式，转封装速度快。",
        accepts: &["MP4", "WebM", "MOV", "AVI", "TS"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "media-mp3",
        category: Category::Media,
        label: "转为 MP3",
        output: "MP3",
        summary: "从音频或视频中提取声音，输出兼容性最广的 MP3。",
        accepts: &["MP4", "MKV", "MOV", "WAV", "FLAC", "AAC", "M4A"],
        stage: Stage::Ready,
    },
    TargetEntry {
        id: "media-wav",
        category: Category::Media,
        label: "转为 WAV",
        output: "WAV",
        summary: "无损、未压缩的音频，适合后期处理。",
        accepts: &["MP3", "FLAC", "AAC", "M4A", "OGG", "MP4"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "media-gif",
        category: Category::Media,
        label: "转为 GIF",
        output: "GIF",
        summary: "把短视频或动画转成循环播放的动图，可设置尺寸与帧率。",
        accepts: &["MP4", "MKV", "WebM", "MOV"],
        stage: Stage::Planned,
    },
    // ── 文档 ────────────────────────────────────────────────────────────
    TargetEntry {
        id: "doc-pdf",
        category: Category::Document,
        label: "转为 PDF",
        output: "PDF",
        summary: "把文档固定为便于分享与打印的版式。",
        accepts: &["Word", "Markdown", "TXT", "HTML"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "doc-word",
        category: Category::Document,
        label: "转为 Word",
        output: "Word",
        summary: "输出可继续编辑的 DOCX 文档；PDF 转 Word 为实验性能力。",
        accepts: &["Markdown", "TXT", "HTML", "PDF"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "doc-markdown",
        category: Category::Document,
        label: "转为 Markdown",
        output: "Markdown",
        summary: "提取为结构清晰的纯文本标记，适合知识库与笔记。",
        accepts: &["Word", "HTML", "TXT"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "doc-txt",
        category: Category::Document,
        label: "转为 TXT",
        output: "TXT",
        summary: "只保留文字内容，得到最通用的纯文本。",
        accepts: &["Word", "PDF", "Markdown", "HTML"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "doc-html",
        category: Category::Document,
        label: "转为 HTML",
        output: "HTML",
        summary: "转换为可在浏览器中打开的网页文档。",
        accepts: &["Markdown", "Word", "TXT"],
        stage: Stage::Planned,
    },
    TargetEntry {
        id: "doc-pdf-image",
        category: Category::Document,
        label: "PDF 转图片",
        output: "PNG / JPG",
        summary: "把 PDF 的每一页渲染为图片，可设置清晰度。",
        accepts: &["PDF"],
        stage: Stage::Planned,
    },
];

/// 全部入口。
pub fn targets() -> &'static [TargetEntry] {
    TARGETS
}

/// 某个分类下的全部入口，按目录顺序返回。
pub fn category_targets(category: Category) -> impl Iterator<Item = &'static TargetEntry> {
    TARGETS.iter().filter(move |entry| entry.category == category)
}

/// 按稳定标识查找入口。
pub fn find_target(id: &str) -> Option<&'static TargetEntry> {
    TARGETS.iter().find(|entry| entry.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique() {
        let unique: HashSet<_> = TARGETS.iter().map(|entry| entry.id).collect();
        assert_eq!(unique.len(), TARGETS.len());
    }

    #[test]
    fn every_category_has_expected_entries() {
        assert_eq!(category_targets(Category::Image).count(), 7);
        assert_eq!(category_targets(Category::Media).count(), 6);
        assert_eq!(category_targets(Category::Document).count(), 6);
        assert_eq!(TARGETS.len(), 19);
    }

    #[test]
    fn jpg_and_mp4_are_ready_for_now() {
        let ready: Vec<_> = TARGETS
            .iter()
            .filter(|entry| entry.stage == Stage::Ready)
            .map(|entry| entry.id)
            .collect();
        assert_eq!(ready, ["image-jpg", "image-ico", "media-mp4", "media-mp3"]);
        assert!(find_target("image-jpg").is_some());
        assert!(find_target("nope").is_none());
    }

    #[test]
    fn planned_entries_are_labelled() {
        for entry in TARGETS {
            match entry.stage {
                Stage::Ready => assert_eq!(entry.stage.suffix(), ""),
                Stage::Planned => assert_eq!(entry.stage.suffix(), "（待开发）"),
            }
        }
    }
}
