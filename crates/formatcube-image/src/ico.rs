//! ICO 图标编码：支持多尺寸封装、32 位 DIB 小图标和 256 px PNG 条目。

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use super::{
    ConvertError, DecodeOptions, SizeSpec, SvgDocument, check_cancel, decode_image, is_svg, load_svg,
};

/// 支持的 ICO 尺寸，顺序与界面中的尺寸选择一致。
pub const ICO_SIZES: [u32; 13] = [256, 128, 96, 80, 72, 64, 60, 48, 40, 32, 24, 20, 16];

/// 一个 ICO 输出目标；`sizes` 是写入该文件的尺寸列表。
#[derive(Debug, Clone, Copy)]
pub struct IcoTarget<'a> {
    pub path: &'a Path,
    pub sizes: &'a [u32],
}

/// ICO 编码结果统计。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IcoInfo {
    pub files: usize,
    pub bytes: u64,
}

/// 把一张源图片写成单个 ICO，`sizes` 中的尺寸会封装在同一个文件里。
pub fn encode_ico(
    input: &Path,
    output: &Path,
    sizes: &[u32],
    cancel: &AtomicBool,
) -> Result<IcoInfo, ConvertError> {
    encode_ico_targets(input, &[IcoTarget { path: output, sizes }], cancel)
}

/// 解码一次源图片，按目标渲染所需尺寸，再写出一个或多个 ICO 文件。
///
/// 每个目标文件独立写入；调用方应传入临时路径，成功后再改名落盘。
pub fn encode_ico_targets(
    input: &Path,
    targets: &[IcoTarget<'_>],
    cancel: &AtomicBool,
) -> Result<IcoInfo, ConvertError> {
    if targets.is_empty() {
        return Err(ConvertError::message("没有 ICO 输出目标"));
    }
    let mut target_sizes = Vec::with_capacity(targets.len());
    let mut all_sizes = BTreeMap::new();
    for target in targets {
        let sizes = normalize_sizes(target.sizes)?;
        for size in &sizes {
            all_sizes.insert(*size, ());
        }
        target_sizes.push(sizes);
    }
    check_cancel(cancel)?;

    let source = if is_svg(input) {
        IcoSource::Svg(load_svg(input, cancel)?)
    } else {
        IcoSource::Raster(decode_image(input, &DecodeOptions::default(), cancel)?)
    };

    let mut images = BTreeMap::new();
    for size in all_sizes.keys().copied() {
        check_cancel(cancel)?;
        let square = match &source {
            IcoSource::Svg(document) => {
                let rendered = document.render(
                    Some(SizeSpec {
                        width: size,
                        height: size,
                        keep_aspect: true,
                    }),
                    cancel,
                )?;
                center_on_square(rendered.to_rgba8(), size, cancel)?
            }
            IcoSource::Raster(image) => center_on_square(image.to_rgba8(), size, cancel)?,
        };
        images.insert(size, square);
    }

    let mut bytes_written = 0u64;
    for (target, sizes) in targets.iter().zip(target_sizes.iter()) {
        check_cancel(cancel)?;
        let mut entries = Vec::with_capacity(sizes.len());
        for size in sizes {
            let image = images
                .get(size)
                .ok_or_else(|| ConvertError::message("ICO 尺寸渲染结果缺失"))?;
            entries.push((*size, encode_entry(*size, image)?));
        }
        let bytes = assemble_ico(&entries)?;
        fs::write(target.path, &bytes)
            .map_err(|err| ConvertError::message(format!("无法写入输出文件：{err}")))?;
        bytes_written += bytes.len() as u64;
    }
    Ok(IcoInfo {
        files: targets.len(),
        bytes: bytes_written,
    })
}

enum IcoSource {
    Raster(DynamicImage),
    Svg(SvgDocument),
}

fn normalize_sizes(sizes: &[u32]) -> Result<Vec<u32>, ConvertError> {
    if sizes.is_empty() {
        return Err(ConvertError::message("至少选择一个输出尺寸"));
    }
    let mut normalized = sizes.to_vec();
    for size in &normalized {
        if !ICO_SIZES.contains(size) {
            return Err(ConvertError::message(format!("不支持的 ICO 尺寸：{size}×{size}")));
        }
    }
    normalized.sort_unstable_by(|left, right| right.cmp(left));
    normalized.dedup();
    Ok(normalized)
}

fn center_on_square(image: RgbaImage, size: u32, cancel: &AtomicBool) -> Result<RgbaImage, ConvertError> {
    let (source_width, source_height) = image.dimensions();
    if source_width == 0 || source_height == 0 {
        return Err(ConvertError::message("图片尺寸无效"));
    }
    let scale = (size as f64 / source_width as f64).min(size as f64 / source_height as f64);
    let width = ((source_width as f64 * scale).round() as u32).max(1).min(size);
    let height = ((source_height as f64 * scale).round() as u32).max(1).min(size);
    let resized = if (width, height) == (source_width, source_height) {
        image
    } else {
        image::imageops::resize(&image, width, height, FilterType::Lanczos3)
    };
    check_cancel(cancel)?;

    let mut canvas = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    let left = (size - width) / 2;
    let top = (size - height) / 2;
    for y in 0..height {
        for x in 0..width {
            let pixel = *resized.get_pixel(x, y);
            canvas.put_pixel(left + x, top + y, pixel);
        }
    }
    check_cancel(cancel)?;
    Ok(canvas)
}

fn encode_entry(size: u32, image: &RgbaImage) -> Result<Vec<u8>, ConvertError> {
    if size == 256 {
        encode_png(image)
    } else {
        encode_dib(image)
    }
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, ConvertError> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .map_err(|err| ConvertError::message(format!("PNG 编码失败：{err}")))?;
    Ok(bytes)
}

/// 生成不带 BITMAPFILEHEADER 的 32 位 BGRA DIB，附带 1 位 AND 掩码。
fn encode_dib(image: &RgbaImage) -> Result<Vec<u8>, ConvertError> {
    let size = image.width();
    if size == 0 || size != image.height() {
        return Err(ConvertError::message("ICO 图像必须是正方形"));
    }
    let side = size as usize;
    let mask_row_bytes = side.div_ceil(32) * 4;
    let mut data = Vec::with_capacity(40 + side * side * 4 + side * mask_row_bytes);

    data.extend_from_slice(&40u32.to_le_bytes());
    data.extend_from_slice(&(side as i32).to_le_bytes());
    data.extend_from_slice(&((side * 2) as i32).to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&32u16.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..size).rev() {
        for x in 0..size {
            let pixel = image.get_pixel(x, y);
            data.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    for y in (0..size).rev() {
        let mut row = vec![0u8; mask_row_bytes];
        for x in 0..size {
            if image.get_pixel(x, y)[3] < 128 {
                row[(x as usize) / 8] |= 1 << (7 - (x % 8));
            }
        }
        data.extend_from_slice(&row);
    }
    Ok(data)
}

fn assemble_ico(entries: &[(u32, Vec<u8>)]) -> Result<Vec<u8>, ConvertError> {
    if entries.is_empty() {
        return Err(ConvertError::message("至少需要一个 ICO 尺寸"));
    }
    let count = u16::try_from(entries.len()).map_err(|_| ConvertError::message("ICO 尺寸数量过多"))?;
    let mut data = Vec::new();
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6u32 + 16u32 * count as u32;
    for (size, image) in entries {
        let dimension = if *size == 256 { 0 } else { *size as u8 };
        data.push(dimension);
        data.push(dimension);
        data.push(0);
        data.push(0);
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&32u16.to_le_bytes());
        let length = u32::try_from(image.len()).map_err(|_| ConvertError::message("ICO 条目过大"))?;
        data.extend_from_slice(&length.to_le_bytes());
        data.extend_from_slice(&offset.to_le_bytes());
        offset = offset
            .checked_add(length)
            .ok_or_else(|| ConvertError::message("ICO 文件过大"))?;
    }
    for (_, image) in entries {
        data.extend_from_slice(image);
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Cursor;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("formatcube-ico-test-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    use std::sync::atomic::Ordering;

    fn not_cancelled() -> AtomicBool {
        AtomicBool::new(false)
    }

    fn read_entries(path: &Path) -> ico::IconDir {
        let bytes = fs::read(path).unwrap();
        ico::IconDir::read(Cursor::new(bytes)).unwrap()
    }

    #[test]
    fn raster_ico_has_png_256_and_centered_32_bit_entries() {
        let dir = TempDir::new();
        let input = dir.path.join("wide.png");
        let output = dir.path.join("wide.ico");
        let source = RgbaImage::from_pixel(40, 20, Rgba([220, 30, 30, 255]));
        source.save(&input).unwrap();

        let info = encode_ico(&input, &output, &[32, 256], &not_cancelled()).unwrap();
        assert_eq!(info.files, 1);
        assert!(info.bytes > 0);
        let icon = read_entries(&output);
        assert_eq!(icon.entries().len(), 2);
        assert_eq!(icon.entries()[0].width(), 256);
        assert!(icon.entries()[0].is_png());
        assert_eq!(icon.entries()[1].width(), 32);
        assert!(!icon.entries()[1].is_png());

        let small = icon.entries()[1].decode().unwrap();
        assert_eq!((small.width(), small.height()), (32, 32));
        let rgba = small.rgba_data();
        assert_eq!(rgba[3], 0, "上方留白应透明");
        let center = 4 * (16 * 32 + 16);
        assert!(rgba[center] > 180 && rgba[center + 1] < 80 && rgba[center + 3] == 255);
    }

    #[test]
    fn svg_ico_renders_each_size_from_vector_and_keeps_center() {
        let dir = TempDir::new();
        let input = dir.path.join("shape.svg");
        let output = dir.path.join("shape.ico");
        fs::write(
            &input,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect width="24" height="12" fill="#e02d2d"/></svg>"##,
        )
        .unwrap();
        encode_ico(&input, &output, &[256, 16], &not_cancelled()).unwrap();
        let icon = read_entries(&output);
        assert_eq!(icon.entries().len(), 2);
        for entry in icon.entries() {
            let image = entry.decode().unwrap();
            let rgba = image.rgba_data();
            let size = image.width() as usize;
            assert_eq!(size, image.height() as usize);
            // 2:1 的 SVG 在方形画布中上下居中，上下边缘应保留透明。
            assert_eq!(rgba[3], 0);
            let center = 4 * ((size / 2) * size + size / 2);
            assert!(rgba[center] > 180 && rgba[center + 1] < 80);
        }
    }

    #[test]
    fn per_size_targets_write_independent_single_entry_files() {
        let dir = TempDir::new();
        let input = dir.path.join("icon.png");
        let first_path = dir.path.join("icon-256.ico");
        let second_path = dir.path.join("icon-32.ico");
        RgbaImage::from_pixel(64, 64, Rgba([20, 120, 220, 255]))
            .save(&input)
            .unwrap();
        let targets = [
            IcoTarget {
                path: &first_path,
                sizes: &[256],
            },
            IcoTarget {
                path: &second_path,
                sizes: &[32],
            },
        ];
        let info = encode_ico_targets(&input, &targets, &not_cancelled()).unwrap();
        assert_eq!(info.files, 2);
        assert_eq!(read_entries(&first_path).entries().len(), 1);
        assert_eq!(read_entries(&second_path).entries().len(), 1);
        assert_eq!(read_entries(&second_path).entries()[0].width(), 32);
    }

    #[test]
    fn ico_validation_rejects_empty_and_unsupported_sizes() {
        let dir = TempDir::new();
        let input = dir.path.join("icon.png");
        let output = dir.path.join("icon.ico");
        RgbaImage::from_pixel(32, 32, Rgba([20, 120, 220, 255]))
            .save(&input)
            .unwrap();
        let error = encode_ico(&input, &output, &[], &not_cancelled()).unwrap_err();
        assert!(error.to_string().contains("至少选择一个"));
        let error = encode_ico(&input, &output, &[30], &not_cancelled()).unwrap_err();
        assert!(error.to_string().contains("不支持的 ICO 尺寸"));
        assert!(!output.exists());
    }
}
