//! 轻量的文件识别：目前按扩展名分类，后续可升级为内容嗅探。

use std::path::Path;

use crate::Category;

/// 源文件的细分类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Audio,
    Video,
    Document,
    Unknown,
}

impl FileKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Audio => "音频",
            Self::Video => "视频",
            Self::Document => "文档",
            Self::Unknown => "未知类型",
        }
    }

    /// 属于哪个顶层分类；未知类型没有分类。
    pub const fn category(self) -> Option<Category> {
        match self {
            Self::Image => Some(Category::Image),
            Self::Audio | Self::Video => Some(Category::Media),
            Self::Document => Some(Category::Document),
            Self::Unknown => None,
        }
    }
}

/// 根据扩展名判断文件类别。无法识别时返回 [`FileKind::Unknown`]。
pub fn detect_kind(path: &Path) -> FileKind {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "avif" | "svg" | "ico"
        | "heic" => FileKind::Image,
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" => FileKind::Audio,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "m4v" | "wmv" | "ts" => FileKind::Video,
        "pdf" | "doc" | "docx" | "txt" | "md" | "markdown" | "html" | "htm" | "rtf" | "odt" | "xls"
        | "xlsx" | "ppt" | "pptx" | "csv" | "epub" => FileKind::Document,
        _ => FileKind::Unknown,
    }
}

/// 显示用的格式名，如 `PNG`、`JPG`。没有扩展名时返回“未知”。
pub fn format_label(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| !ext.is_empty())
        .map(|ext| ext.to_ascii_uppercase())
        .unwrap_or_else(|| "未知".to_owned())
}

/// 把字节数格式化为适合界面展示的大小。
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / KB;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    let mb = kb / KB;
    if mb < 1024.0 {
        return format!("{mb:.1} MB");
    }
    format!("{:.2} GB", mb / 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_kinds() {
        assert_eq!(detect_kind(Path::new("a.PNG")), FileKind::Image);
        assert_eq!(detect_kind(Path::new("a.mp4")), FileKind::Video);
        assert_eq!(detect_kind(Path::new("a.mp3")), FileKind::Audio);
        assert_eq!(detect_kind(Path::new("a.docx")), FileKind::Document);
        assert_eq!(detect_kind(Path::new("a.xyz")), FileKind::Unknown);
        assert_eq!(detect_kind(Path::new("no_extension")), FileKind::Unknown);
    }

    #[test]
    fn kinds_map_to_top_level_categories() {
        assert_eq!(FileKind::Image.category(), Some(Category::Image));
        assert_eq!(FileKind::Audio.category(), Some(Category::Media));
        assert_eq!(FileKind::Video.category(), Some(Category::Media));
        assert_eq!(FileKind::Document.category(), Some(Category::Document));
        assert_eq!(FileKind::Unknown.category(), None);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(2_202_009), "2.1 MB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.00 GB");
    }

    #[test]
    fn format_label_is_uppercase_extension() {
        assert_eq!(format_label(Path::new("photo.jpeg")), "JPEG");
        assert_eq!(format_label(Path::new("no_extension")), "未知");
    }
}
