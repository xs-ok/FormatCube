//! 图片转换引擎。
//!
//! 目前只有一个真实能力：把 PNG、WebP、BMP、TIFF、GIF 编码为 JPG。
//! 这里不依赖 egui；后台线程、进度与取消由界面层负责编排。

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, RgbImage};

/// 输出 JPG 的参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegOptions {
    /// JPEG 质量，1\~100，默认 80。
    pub quality: u8,
    /// 限制最长边；`None` 表示保持原始尺寸，不放大。
    pub max_long_edge: Option<u32>,
    /// 透明像素合成用的背景色（RGB）。不含透明通道的图片会自动忽略它。
    pub background: [u8; 3],
}

impl Default for JpegOptions {
    fn default() -> Self {
        Self {
            quality: 80,
            max_long_edge: None,
            background: [255, 255, 255],
        }
    }
}

/// 一次成功编码的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegInfo {
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

/// 转换失败的原因。`Cancelled` 单独区分，方便界面显示“已取消”。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    Cancelled,
    Message(String),
}

impl ConvertError {
    fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("已取消"),
            Self::Message(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ConvertError {}

const MIN_LONG_EDGE: u32 = 16;
const MAX_LONG_EDGE: u32 = 32_768;

/// 把一张图片解码并写成 JPG。
///
/// `output` 应当是调用方准备好的临时文件路径；成功返回后由调用方负责改名落盘。
/// 透明像素会先与白色背景合成，因为 JPEG 不支持透明通道。
pub fn encode_jpeg(
    input: &Path,
    output: &Path,
    options: &JpegOptions,
    cancel: &AtomicBool,
) -> Result<JpegInfo, ConvertError> {
    check_cancel(cancel)?;

    let reader = ImageReader::open(input)
        .map_err(|err| ConvertError::message(format!("无法打开图片：{err}")))?
        .with_guessed_format()
        .map_err(|err| ConvertError::message(format!("无法读取图片：{err}")))?;
    let format = reader
        .format()
        .ok_or_else(|| ConvertError::message("无法识别图片格式"))?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::WebP | ImageFormat::Bmp | ImageFormat::Tiff | ImageFormat::Gif
    ) {
        return Err(ConvertError::message(format!("不支持的源格式：{format:?}")));
    }

    let image = reader
        .decode()
        .map_err(|err| ConvertError::message(format!("无法解码图片：{err}")))?;
    check_cancel(cancel)?;

    let rgb = flatten_to_rgb(&image, options.background, cancel)?;
    let rgb = resize_long_edge(rgb, options.max_long_edge, cancel)?;
    check_cancel(cancel)?;

    let quality = options.quality.clamp(1, 100);
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
    encoder
        .encode_image(&rgb)
        .map_err(|err| ConvertError::message(format!("JPEG 编码失败：{err}")))?;
    check_cancel(cancel)?;

    fs::write(output, &bytes).map_err(|err| ConvertError::message(format!("无法写入输出文件：{err}")))?;

    Ok(JpegInfo {
        width: rgb.width(),
        height: rgb.height(),
        bytes: bytes.len() as u64,
    })
}

/// 判断图片是否真的含有透明像素（alpha < 255）。
///
/// 没有 alpha 通道、所有像素都不透明、格式不支持或解码失败时返回 `false`。
/// 这个判断只用于界面决定是否显示背景色设置，不会影响实际转换。
pub fn has_transparency(path: &Path) -> bool {
    let Ok(reader) = ImageReader::open(path) else {
        return false;
    };
    let Ok(reader) = reader.with_guessed_format() else {
        return false;
    };
    let Some(format) = reader.format() else {
        return false;
    };
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::WebP | ImageFormat::Bmp | ImageFormat::Tiff | ImageFormat::Gif
    ) {
        return false;
    }
    let Ok(image) = reader.decode() else {
        return false;
    };
    if !image.color().has_alpha() {
        return false;
    }
    image.to_rgba8().pixels().any(|pixel| pixel[3] < 255)
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), ConvertError> {
    if cancel.load(Ordering::Relaxed) {
        Err(ConvertError::Cancelled)
    } else {
        Ok(())
    }
}

/// 带透明通道的图片与指定背景色合成；不带透明通道的图片直接转 RGB，背景色自动跳过。
fn flatten_to_rgb(
    image: &DynamicImage,
    background: [u8; 3],
    cancel: &AtomicBool,
) -> Result<RgbImage, ConvertError> {
    if !image.color().has_alpha() {
        return Ok(image.to_rgb8());
    }

    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut out = RgbImage::new(width, height);
    for (index, (src, dst)) in rgba.pixels().zip(out.pixels_mut()).enumerate() {
        if index % 65_536 == 0 {
            check_cancel(cancel)?;
        }
        let alpha = src[3] as u32;
        let inverse = 255 - alpha;
        for channel in 0..3 {
            dst[channel] =
                ((src[channel] as u32 * alpha + background[channel] as u32 * inverse + 127) / 255) as u8;
        }
    }
    Ok(out)
}

/// 仅当最长边超过上限时等比缩小，不放大原本较小的图片。
fn resize_long_edge(
    rgb: RgbImage,
    max_long_edge: Option<u32>,
    cancel: &AtomicBool,
) -> Result<RgbImage, ConvertError> {
    let Some(limit) = max_long_edge else {
        return Ok(rgb);
    };
    let limit = limit.clamp(MIN_LONG_EDGE, MAX_LONG_EDGE);
    let (width, height) = rgb.dimensions();
    let longest = width.max(height);
    if longest <= limit {
        return Ok(rgb);
    }
    check_cancel(cancel)?;

    let scale = limit as f64 / longest as f64;
    let new_width = ((width as f64 * scale).round() as u32).max(1);
    let new_height = ((height as f64 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(&rgb, new_width, new_height, FilterType::Lanczos3);
    check_cancel(cancel)?;
    Ok(resized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    use image::{ImageBuffer, Rgb, Rgba, RgbaImage};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("formatcube-image-test-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn join(&self, name: impl AsRef<Path>) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn not_cancelled() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn transparent_png_is_flattened_onto_white() {
        let dir = TempDir::new();
        let input = dir.join("alpha.png");
        let output = dir.join("alpha.jpg");

        let mut image: RgbaImage = ImageBuffer::new(4, 2);
        for pixel in image.pixels_mut() {
            *pixel = Rgba([220, 30, 30, 0]);
        }
        image.put_pixel(0, 0, Rgba([220, 30, 30, 255]));
        image.put_pixel(1, 0, Rgba([0, 0, 0, 128]));
        image.save(&input).unwrap();

        let info = encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                quality: 95,
                max_long_edge: None,
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (4, 2));
        assert!(info.bytes > 0);

        let format = ImageReader::open(&output)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .format();
        assert_eq!(format, Some(ImageFormat::Jpeg));

        let decoded = image::open(&output).unwrap().to_rgb8();
        let opaque_red = decoded.get_pixel(0, 0);
        assert!(opaque_red[0] > 190 && opaque_red[1] < 70 && opaque_red[2] < 70);
        let transparent = decoded.get_pixel(3, 1);
        assert!(
            transparent.0.iter().all(|&channel| channel > 248),
            "{transparent:?}"
        );
        let half_alpha = decoded.get_pixel(1, 0);
        assert!(half_alpha[0] > 100 && half_alpha[1] > 90 && half_alpha[2] > 90);
    }

    #[test]
    fn resizes_longest_edge_without_changing_aspect_ratio() {
        let dir = TempDir::new();
        let input = dir.join("wide.png");
        let output = dir.join("wide.jpg");
        RgbImage::from_pixel(40, 20, Rgb([20, 120, 220]))
            .save(&input)
            .unwrap();

        let info = encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                quality: 82,
                max_long_edge: Some(20),
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (20, 10));
        let decoded = image::open(&output).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (20, 10));
    }

    #[test]
    fn small_images_are_not_upscaled() {
        let dir = TempDir::new();
        let input = dir.join("small.png");
        let output = dir.join("small.jpg");
        RgbImage::from_pixel(10, 5, Rgb([10, 20, 30]))
            .save(&input)
            .unwrap();

        let info = encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                quality: 80,
                max_long_edge: Some(1000),
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (10, 5));
    }

    #[test]
    fn cancellation_before_start_leaves_no_output() {
        let dir = TempDir::new();
        let input = dir.join("cancel.png");
        let output = dir.join("cancel.jpg");
        RgbImage::from_pixel(4, 4, Rgb([1, 2, 3])).save(&input).unwrap();

        let cancel = AtomicBool::new(true);
        let error = encode_jpeg(&input, &output, &JpegOptions::default(), &cancel).unwrap_err();
        assert_eq!(error, ConvertError::Cancelled);
        assert!(!output.exists());
    }

    #[test]
    fn invalid_input_returns_a_readable_error() {
        let dir = TempDir::new();
        let input = dir.join("broken.png");
        let output = dir.join("broken.jpg");
        fs::write(&input, b"this is not a png").unwrap();

        let error = encode_jpeg(&input, &output, &JpegOptions::default(), &not_cancelled()).unwrap_err();
        match error {
            ConvertError::Message(message) => assert!(message.contains("解码")),
            ConvertError::Cancelled => panic!("不应该返回取消"),
        }
        assert!(!output.exists());
    }

    #[test]
    fn custom_background_is_used_only_for_transparent_pixels() {
        let dir = TempDir::new();
        let input = dir.join("alpha.png");
        let output = dir.join("alpha.jpg");
        let mut image: RgbaImage = ImageBuffer::new(3, 1);
        image.put_pixel(0, 0, Rgba([230, 20, 20, 0]));
        image.put_pixel(1, 0, Rgba([230, 20, 20, 255]));
        image.put_pixel(2, 0, Rgba([0, 0, 0, 128]));
        image.save(&input).unwrap();

        let info = encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                quality: 95,
                max_long_edge: None,
                background: [20, 60, 200],
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (3, 1));
        let decoded = image::open(&output).unwrap().to_rgb8();
        let transparent = decoded.get_pixel(0, 0);
        assert!(transparent[2] > 170 && transparent[0] < 60, "{transparent:?}");
        let opaque = decoded.get_pixel(1, 0);
        assert!(opaque[0] > 190 && opaque[2] < 80, "{opaque:?}");
        let half = decoded.get_pixel(2, 0);
        assert!(half[2] > 80 && half[0] < 70, "{half:?}");
    }

    #[test]
    fn opaque_images_ignore_the_background_setting() {
        let dir = TempDir::new();
        let input = dir.join("opaque.png");
        let output = dir.join("opaque.jpg");
        RgbImage::from_pixel(4, 4, Rgb([40, 200, 80]))
            .save(&input)
            .unwrap();
        encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                quality: 95,
                max_long_edge: None,
                background: [255, 0, 0],
            },
            &not_cancelled(),
        )
        .unwrap();
        let decoded = image::open(&output).unwrap().to_rgb8();
        let pixel = decoded.get_pixel(1, 1);
        assert!(pixel[1] > 160 && pixel[0] < 100, "{pixel:?}");
    }

    #[test]
    fn transparency_detection_checks_actual_alpha_pixels() {
        let dir = TempDir::new();

        let rgb = dir.join("opaque_rgb.png");
        RgbImage::from_pixel(4, 4, Rgb([10, 20, 30])).save(&rgb).unwrap();
        assert!(!has_transparency(&rgb));

        let rgba_opaque = dir.join("opaque_rgba.png");
        RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 255]))
            .save(&rgba_opaque)
            .unwrap();
        assert!(!has_transparency(&rgba_opaque));

        let mut with_alpha: RgbaImage = ImageBuffer::new(4, 4);
        for pixel in with_alpha.pixels_mut() {
            *pixel = Rgba([10, 20, 30, 255]);
        }
        with_alpha.put_pixel(1, 2, Rgba([10, 20, 30, 0]));
        let rgba_transparent = dir.join("transparent.png");
        with_alpha.save(&rgba_transparent).unwrap();
        assert!(has_transparency(&rgba_transparent));

        let broken = dir.join("broken.png");
        fs::write(&broken, b"not an image").unwrap();
        assert!(!has_transparency(&broken));
    }

    #[test]
    fn converts_the_supported_source_formats() {
        let dir = TempDir::new();
        let base = RgbImage::from_fn(8, 8, |x, y| Rgb([(x * 30) as u8, (y * 30) as u8, 128]));
        let cases = [
            ("a.png", ImageFormat::Png),
            ("a.bmp", ImageFormat::Bmp),
            ("a.tif", ImageFormat::Tiff),
            ("a.gif", ImageFormat::Gif),
            ("a.webp", ImageFormat::WebP),
        ];
        for (name, format) in cases {
            let input = dir.join(name);
            let output = dir.join(format!("{name}.jpg"));
            base.save_with_format(&input, format)
                .unwrap_or_else(|err| panic!("无法生成 {format:?} 测试文件：{err}"));
            let info = encode_jpeg(&input, &output, &JpegOptions::default(), &not_cancelled())
                .unwrap_or_else(|err| panic!("转换 {format:?} 失败：{err}"));
            assert_eq!((info.width, info.height), (8, 8), "{format:?}");
            assert!(output.is_file());
        }
    }
}
