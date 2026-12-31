//! 图片转换引擎。
//!
//! 目前可以把 PNG、WebP、BMP、TIFF、GIF、SVG 编码为 JPG。
//! 这里不依赖 egui；后台线程、进度与取消由界面层负责编排。

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, RgbImage};
use resvg::{tiny_skia, usvg};

mod ico;
pub use ico::{ICO_SIZES, IcoInfo, IcoTarget, encode_ico, encode_ico_targets};

/// 宽高尺寸设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeSpec {
    pub width: u32,
    pub height: u32,
    /// `true`：保持比例，宽×高作为边界；`false`：精确输出宽×高。
    pub keep_aspect: bool,
}

/// 输出 JPG 的参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegOptions {
    /// JPEG 质量，1\~100，默认 80。
    pub quality: u8,
    /// 普通位图的自定义输出尺寸；`None` 保持原始尺寸。
    pub raster_size: Option<SizeSpec>,
    /// SVG 的输出尺寸。只对 SVG 生效，非 SVG 会忽略。
    pub vector_size: SizeSpec,
    /// 透明像素合成用的背景色（RGB）。不含透明通道的图片会自动忽略它。
    pub background: [u8; 3],
}

impl Default for JpegOptions {
    fn default() -> Self {
        Self {
            quality: 80,
            raster_size: None,
            vector_size: SizeSpec {
                width: 1024,
                height: 1024,
                keep_aspect: true,
            },
            background: [255, 255, 255],
        }
    }
}

/// 通用图片解码参数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DecodeOptions {
    /// 仅对 SVG 生效：按宽×高渲染；`None` 使用 SVG 自身尺寸。
    pub svg_size: Option<SizeSpec>,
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

const MAX_IMAGE_LONG_EDGE: u32 = 8192;

/// 统一图片解码入口。
///
/// 常规位图交给 `image` crate；SVG 交给 `resvg` 静态渲染为位图。
/// 无论源格式是什么，返回值都可用于后续的缩放、透明处理和任意输出编码器。
pub fn decode_image(
    input: &Path,
    options: &DecodeOptions,
    cancel: &AtomicBool,
) -> Result<DynamicImage, ConvertError> {
    check_cancel(cancel)?;
    if is_svg(input) {
        return render_svg(input, options.svg_size, cancel);
    }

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
    Ok(image)
}

pub(crate) fn is_svg(input: &Path) -> bool {
    input
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

fn render_svg(
    input: &Path,
    target_size: Option<SizeSpec>,
    cancel: &AtomicBool,
) -> Result<DynamicImage, ConvertError> {
    let document = load_svg(input, cancel)?;
    document.render(target_size, cancel)
}

pub(crate) struct SvgDocument {
    tree: usvg::Tree,
    source_width: u32,
    source_height: u32,
}

pub(crate) fn load_svg(input: &Path, cancel: &AtomicBool) -> Result<SvgDocument, ConvertError> {
    let data = fs::read(input).map_err(|err| ConvertError::message(format!("无法打开图片：{err}")))?;
    let fonts = usvg::FontdbResolver::system();
    let resolvers = usvg::Resolvers {
        font: &fonts,
        ..usvg::Resolvers::default()
    };
    let mut svg_options = usvg::Options::default();
    svg_options.resources_dir = input.parent().map(Path::to_path_buf);
    let tree = usvg::Tree::from_data(&data, &svg_options, &resolvers)
        .map_err(|err| ConvertError::message(format!("SVG 解析失败：{err}")))?;
    check_cancel(cancel)?;

    let source_size = tree.size().to_int_size();
    let source_width = source_size.width();
    let source_height = source_size.height();
    if source_width == 0 || source_height == 0 {
        return Err(ConvertError::message("SVG 尺寸无效"));
    }
    Ok(SvgDocument {
        tree,
        source_width,
        source_height,
    })
}

impl SvgDocument {
    pub(crate) fn render(
        &self,
        target_size: Option<SizeSpec>,
        cancel: &AtomicBool,
    ) -> Result<DynamicImage, ConvertError> {
        let (width, height, scale_x, scale_y) = match target_size {
            Some(spec) => {
                let target_width = spec.width.clamp(1, MAX_IMAGE_LONG_EDGE);
                let target_height = spec.height.clamp(1, MAX_IMAGE_LONG_EDGE);
                if spec.keep_aspect {
                    let scale = (target_width as f32 / self.source_width as f32)
                        .min(target_height as f32 / self.source_height as f32);
                    let width = ((self.source_width as f32 * scale).round() as u32).max(1);
                    let height = ((self.source_height as f32 * scale).round() as u32).max(1);
                    (width, height, scale, scale)
                } else {
                    (
                        target_width,
                        target_height,
                        target_width as f32 / self.source_width as f32,
                        target_height as f32 / self.source_height as f32,
                    )
                }
            }
            None => {
                let longest = self.source_width.max(self.source_height);
                let scale = if longest > MAX_IMAGE_LONG_EDGE {
                    MAX_IMAGE_LONG_EDGE as f32 / longest as f32
                } else {
                    1.0
                };
                let width = ((self.source_width as f32 * scale).round() as u32).max(1);
                let height = ((self.source_height as f32 * scale).round() as u32).max(1);
                (width, height, scale, scale)
            }
        };
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| ConvertError::message("SVG 尺寸过大，无法渲染"))?;
        resvg::render(
            &self.tree,
            tiny_skia::Transform::from_scale(scale_x, scale_y),
            &mut pixmap.as_mut(),
        );
        check_cancel(cancel)?;
        let pixels = pixmap.take_demultiplied();
        let image = image::RgbaImage::from_raw(width, height, pixels)
            .ok_or_else(|| ConvertError::message("SVG 渲染结果无效"))?;
        Ok(DynamicImage::ImageRgba8(image))
    }
}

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

    let vector = is_svg(input);
    let decode_options = DecodeOptions {
        svg_size: vector.then_some(options.vector_size),
    };
    let image = decode_image(input, &decode_options, cancel)?;

    let rgb = flatten_to_rgb(&image, options.background, cancel)?;
    let rgb = if vector {
        rgb
    } else {
        match options.raster_size {
            Some(size) => resize_to_spec(rgb, size, cancel)?,
            None => rgb,
        }
    };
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
    let Ok(image) = decode_image(path, &DecodeOptions::default(), &AtomicBool::new(false)) else {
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

/// 按宽×高自定义尺寸缩放普通位图；保持比例时把宽×高作为边界。
fn resize_to_spec(rgb: RgbImage, size: SizeSpec, cancel: &AtomicBool) -> Result<RgbImage, ConvertError> {
    let (width, height) = rgb.dimensions();
    let (target_width, target_height) = if size.keep_aspect {
        let scale = (size.width.clamp(1, MAX_IMAGE_LONG_EDGE) as f64 / width as f64)
            .min(size.height.clamp(1, MAX_IMAGE_LONG_EDGE) as f64 / height as f64);
        (
            ((width as f64 * scale).round() as u32).max(1),
            ((height as f64 * scale).round() as u32).max(1),
        )
    } else {
        (
            size.width.clamp(1, MAX_IMAGE_LONG_EDGE),
            size.height.clamp(1, MAX_IMAGE_LONG_EDGE),
        )
    };
    if (target_width, target_height) == (width, height) {
        return Ok(rgb);
    }
    check_cancel(cancel)?;
    let resized = image::imageops::resize(&rgb, target_width, target_height, FilterType::Lanczos3);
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
    fn custom_size_fits_inside_width_and_height_when_aspect_is_locked() {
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
                raster_size: Some(SizeSpec {
                    width: 20,
                    height: 100,
                    keep_aspect: true,
                }),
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
    fn custom_size_can_upscale_small_images() {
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
                raster_size: Some(SizeSpec {
                    width: 20,
                    height: 20,
                    keep_aspect: true,
                }),
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (20, 10));
    }

    #[test]
    fn custom_size_without_aspect_lock_outputs_exact_dimensions() {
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
                raster_size: Some(SizeSpec {
                    width: 30,
                    height: 30,
                    keep_aspect: false,
                }),
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (30, 30));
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
                background: [20, 60, 200],
                ..Default::default()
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
                background: [255, 0, 0],
                ..Default::default()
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
    fn decodes_svg_to_rgba_and_can_render_a_requested_size() {
        let dir = TempDir::new();
        let input = dir.join("shape.svg");
        fs::write(
            &input,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12" viewBox="0 0 24 12"><rect x="4" y="2" width="8" height="8" fill="#e02d2d"/></svg>"##,
        )
        .unwrap();

        let image = decode_image(&input, &DecodeOptions::default(), &not_cancelled()).unwrap();
        assert_eq!((image.width(), image.height()), (24, 12));
        let rgba = image.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0)[3], 0);
        let solid = rgba.get_pixel(8, 6);
        assert!(solid[0] > 200 && solid[1] < 80 && solid[2] < 80 && solid[3] == 255);
        assert!(has_transparency(&input));

        let scaled = decode_image(
            &input,
            &DecodeOptions {
                svg_size: Some(SizeSpec {
                    width: 64,
                    height: 64,
                    keep_aspect: true,
                }),
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((scaled.width(), scaled.height()), (64, 32));
    }

    #[test]
    fn svg_text_renders_with_system_fonts() {
        let dir = TempDir::new();
        let input = dir.join("text.svg");
        fs::write(
            &input,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><text x="2" y="24" font-family="Arial" font-size="24" fill="#000000">A</text></svg>"##,
        )
        .unwrap();
        let image = decode_image(&input, &DecodeOptions::default(), &not_cancelled()).unwrap();
        let rgba = image.to_rgba8();
        let visible = rgba.pixels().filter(|pixel| pixel[3] > 0).count();
        assert!(visible > 10, "SVG 文本未渲染");
    }

    #[test]
    fn svg_is_supported_by_the_jpeg_encoder() {
        let dir = TempDir::new();
        let input = dir.join("shape.svg");
        let output = dir.join("shape.jpg");
        fs::write(
            &input,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect x="4" y="2" width="8" height="8" fill="#e02d2d"/></svg>"##,
        )
        .unwrap();

        let info = encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                quality: 95,
                vector_size: SizeSpec {
                    width: 16,
                    height: 16,
                    keep_aspect: true,
                },
                background: [20, 60, 200],
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (16, 8));
        let decoded = image::open(&output).unwrap().to_rgb8();
        let corner = decoded.get_pixel(0, 0);
        assert!(corner[2] > 150 && corner[0] < 80, "{corner:?}");
        let center = decoded.get_pixel(5, 4);
        assert!(center[0] > 180 && center[2] < 110, "{center:?}");
    }

    #[test]
    fn svg_size_is_ignored_for_rasters() {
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
                vector_size: SizeSpec {
                    width: 16,
                    height: 16,
                    keep_aspect: true,
                },
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (40, 20));
    }

    #[test]
    fn vector_size_takes_precedence_over_raster_size_for_svg() {
        let dir = TempDir::new();
        let input = dir.join("shape.svg");
        let output = dir.join("shape.jpg");
        fs::write(
            &input,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect x="4" y="2" width="8" height="8" fill="#e02d2d"/></svg>"##,
        )
        .unwrap();
        let info = encode_jpeg(
            &input,
            &output,
            &JpegOptions {
                raster_size: Some(SizeSpec {
                    width: 16,
                    height: 16,
                    keep_aspect: true,
                }),
                vector_size: SizeSpec {
                    width: 32,
                    height: 32,
                    keep_aspect: true,
                },
                ..Default::default()
            },
            &not_cancelled(),
        )
        .unwrap();
        assert_eq!((info.width, info.height), (32, 16));
    }

    #[test]
    fn malformed_svg_returns_a_readable_error() {
        let dir = TempDir::new();
        let input = dir.join("broken.svg");
        let output = dir.join("broken.jpg");
        fs::write(&input, b"<svg").unwrap();
        let error = encode_jpeg(&input, &output, &JpegOptions::default(), &not_cancelled()).unwrap_err();
        match error {
            ConvertError::Message(message) => assert!(message.contains("SVG 解析失败"), "{message}"),
            ConvertError::Cancelled => panic!("不应该返回取消"),
        }
        assert!(!output.exists());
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
