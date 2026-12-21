//! 音视频转换引擎的纯逻辑部分：FFmpeg 探测、媒体信息解析、硬件编码器选择与参数构建。
//!
//! 这里不依赖 egui；后台进程的进度读取与取消由桌面层负责。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

/// 输出视频编码。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    H264,
    H265,
}

impl VideoCodec {
    pub const ALL: [Self; 2] = [Self::H264, Self::H265];

    pub const fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265",
        }
    }

    pub const fn software_encoder(self) -> &'static str {
        match self {
            Self::H264 => "libx264",
            Self::H265 => "libx265",
        }
    }
}

/// 支持硬件编码的显卡厂商。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HardwareVendor {
    Nvidia,
    Intel,
    Amd,
}

impl HardwareVendor {
    pub const ALL: [Self; 3] = [Self::Nvidia, Self::Intel, Self::Amd];

    pub const fn index(self) -> usize {
        match self {
            Self::Nvidia => 0,
            Self::Intel => 1,
            Self::Amd => 2,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Intel => "Intel",
            Self::Amd => "AMD",
        }
    }

    pub const fn encoder(self, codec: VideoCodec) -> &'static str {
        match (self, codec) {
            (Self::Nvidia, VideoCodec::H264) => "h264_nvenc",
            (Self::Nvidia, VideoCodec::H265) => "hevc_nvenc",
            (Self::Intel, VideoCodec::H264) => "h264_qsv",
            (Self::Intel, VideoCodec::H265) => "hevc_qsv",
            (Self::Amd, VideoCodec::H264) => "h264_amf",
            (Self::Amd, VideoCodec::H265) => "hevc_amf",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VendorProbe {
    pub h264: bool,
    pub hevc: bool,
}

impl VendorProbe {
    pub fn supports(self, codec: VideoCodec) -> bool {
        match codec {
            VideoCodec::H264 => self.h264,
            VideoCodec::H265 => self.hevc,
        }
    }
}

/// 按 [`HardwareVendor::ALL`] 的顺序保存各厂商的 H.264 / H.265 硬件编码测试结果。
pub type HardwareProbes = [VendorProbe; 3];

/// 通过 ffprobe 读到的、与参数能力有关的媒体信息。
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    /// 已经按旋转元数据换算后的显示宽高。
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub duration_secs: Option<f64>,
    pub video_codec: String,
    pub audio_codec: Option<String>,
    pub has_audio: bool,
    pub color_transfer: Option<String>,
    pub color_primaries: Option<String>,
    pub color_space: Option<String>,
    pub color_range: Option<String>,
    pub pixel_format: Option<String>,
    /// 是否为 HLG / PQ（或 BT.2020 10-bit）HDR 源，需要做 HDR→SDR 色调映射。
    pub is_hdr: bool,
}

impl MediaInfo {
    pub fn short_side(&self) -> u32 {
        self.width.min(self.height)
    }
}

/// HDR→SDR 色调映射曲线。数值来自 FFmpeg 的 `tonemap` 滤镜。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneMapCurve {
    Hable,
    Mobius,
    Reinhard,
}

impl ToneMapCurve {
    pub const ALL: [Self; 3] = [Self::Hable, Self::Mobius, Self::Reinhard];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hable => "Hable",
            Self::Mobius => "Mobius",
            Self::Reinhard => "Reinhard",
        }
    }

    pub const fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Hable => "hable",
            Self::Mobius => "mobius",
            Self::Reinhard => "reinhard",
        }
    }
}

/// 一次 MP4 转换的全部参数。
#[derive(Debug, Clone, PartialEq)]
pub struct Mp4Options {
    pub codec: VideoCodec,
    /// CRF / CQ 质量值：越小画质越高、文件越大。
    pub quality: u8,
    /// 限制短边到该像素；`None` 保持原始。只对更大的视频生效。
    pub target_short_side: Option<u32>,
    /// 目标帧率；只对源帧率更高的视频生效。
    pub target_fps: Option<f64>,
    pub audio_bitrate_kbps: u32,
    pub hardware_enabled: bool,
    pub preferred_vendor: Option<HardwareVendor>,
    /// 仅对 HDR 源生效：色调映射曲线与 zscale 的标称峰值亮度 npl。
    pub tone_map: ToneMapCurve,
    pub npl: u32,
}

impl Default for Mp4Options {
    fn default() -> Self {
        Self {
            codec: VideoCodec::H264,
            quality: 23,
            target_short_side: None,
            target_fps: None,
            audio_bitrate_kbps: 192,
            hardware_enabled: true,
            preferred_vendor: None,
            tone_map: ToneMapCurve::Hable,
            npl: 200,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderChoice {
    Software(VideoCodec),
    Hardware {
        vendor: HardwareVendor,
        codec: VideoCodec,
    },
}

impl EncoderChoice {
    pub fn encoder_name(self) -> &'static str {
        match self {
            Self::Software(codec) => codec.software_encoder(),
            Self::Hardware { vendor, codec } => vendor.encoder(codec),
        }
    }

    pub fn is_hardware(self) -> bool {
        matches!(self, Self::Hardware { .. })
    }
}

/// 根据开关、偏好与真实探测结果选择编码器；不可用时自动回退 CPU。
pub fn choose_encoder(
    codec: VideoCodec,
    hardware_enabled: bool,
    preferred_vendor: Option<HardwareVendor>,
    probes: &HardwareProbes,
) -> EncoderChoice {
    if hardware_enabled {
        if let Some(vendor) = preferred_vendor {
            if probes[vendor.index()].supports(codec) {
                return EncoderChoice::Hardware { vendor, codec };
            }
        }
        for vendor in HardwareVendor::ALL {
            if probes[vendor.index()].supports(codec) {
                return EncoderChoice::Hardware { vendor, codec };
            }
        }
    }
    EncoderChoice::Software(codec)
}

/// 创建不弹出控制台窗口的进程命令。
pub fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// FFmpeg 同目录下的 ffprobe。
pub fn ffprobe_path(ffmpeg: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let candidate = ffmpeg.with_file_name(name);
    candidate.is_file().then_some(candidate)
}

/// 调用 ffprobe 读取媒体信息；文件没有视频流或读取失败时返回中文错误。
pub fn probe_media(ffprobe: &Path, input: &Path) -> Result<MediaInfo, String> {
    let output = command(ffprobe)
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_streams",
            "-show_format",
        ])
        .arg(input)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("无法运行 ffprobe：{err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim().lines().last().unwrap_or("无法读取媒体信息");
        return Err(format!("无法读取视频信息：{message}"));
    }
    parse_media_json(&output.stdout)
}

/// 解析 ffprobe 的 JSON 输出（拆出来便于单元测试）。
pub fn parse_media_json(bytes: &[u8]) -> Result<MediaInfo, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|err| format!("无法解析视频信息：{err}"))?;
    let streams = root["streams"]
        .as_array()
        .ok_or_else(|| "视频信息中没有流列表".to_owned())?;

    let video = streams
        .iter()
        .find(|stream| {
            stream["codec_type"].as_str() == Some("video")
                && stream["disposition"]["attached_pic"].as_i64().unwrap_or(0) != 1
        })
        .ok_or_else(|| "文件中没有可转换的视频流".to_owned())?;

    let raw_width = video["width"].as_u64().unwrap_or(0) as u32;
    let raw_height = video["height"].as_u64().unwrap_or(0) as u32;
    let (width, height) = if raw_width == 0 || raw_height == 0 {
        return Err("无法读取视频分辨率".to_owned());
    } else {
        let rotation = video["side_data_list"]
            .as_array()
            .and_then(|list| list.iter().find_map(|item| item["rotation"].as_f64()))
            .or_else(|| {
                video["tags"]["rotate"]
                    .as_str()
                    .and_then(|text| text.parse::<f64>().ok())
            })
            .unwrap_or(0.0)
            .round() as i32;
        if rotation.rem_euclid(180) != 0 {
            (raw_height, raw_width)
        } else {
            (raw_width, raw_height)
        }
    };
    let fps =
        parse_rate(video["avg_frame_rate"].as_str()).or_else(|| parse_rate(video["r_frame_rate"].as_str()));
    let duration_secs = root["format"]["duration"]
        .as_str()
        .and_then(|text| text.parse::<f64>().ok())
        .or_else(|| {
            video["duration"]
                .as_str()
                .and_then(|text| text.parse::<f64>().ok())
        })
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    let audio = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("audio"));
    let meta = |key: &str| -> Option<String> {
        video[key]
            .as_str()
            .map(str::trim)
            .filter(|value| {
                !value.is_empty()
                    && !matches!(
                        value.to_ascii_lowercase().as_str(),
                        "unknown" | "reserved" | "unspecified"
                    )
            })
            .map(str::to_owned)
    };
    let color_transfer = meta("color_transfer");
    let color_primaries = meta("color_primaries");
    let color_space = meta("color_space");
    let color_range = meta("color_range");
    let pixel_format = meta("pix_fmt");
    let high_bit_depth = pixel_format
        .as_deref()
        .is_some_and(|format| format.contains("10") || format.contains("12") || format.contains("16"));
    let has_dovi = video["side_data_list"].as_array().is_some_and(|list| {
        list.iter().any(|item| {
            item["side_data_type"]
                .as_str()
                .is_some_and(|kind| kind.to_ascii_uppercase().contains("DOVI"))
        })
    });
    let is_hdr =
        matches!(
            color_transfer.as_deref(),
            Some("arib-std-b67") | Some("smpte2084")
        ) || (color_transfer.is_none() && color_primaries.as_deref() == Some("bt2020") && high_bit_depth)
            || (has_dovi && color_transfer.as_deref() != Some("bt709"));

    Ok(MediaInfo {
        width,
        height,
        fps,
        duration_secs,
        video_codec: video["codec_name"].as_str().unwrap_or("未知").to_owned(),
        audio_codec: audio
            .and_then(|stream| stream["codec_name"].as_str())
            .map(str::to_owned),
        has_audio: audio.is_some(),
        color_transfer,
        color_primaries,
        color_space,
        color_range,
        pixel_format,
        is_hdr,
    })
}

fn parse_rate(text: Option<&str>) -> Option<f64> {
    let text = text?;
    let (num, den) = text.split_once('/')?;
    let num: f64 = num.parse().ok()?;
    let den: f64 = den.parse().ok()?;
    if den == 0.0 || num <= 0.0 {
        None
    } else {
        Some(num / den)
    }
}

/// 用极小的合成视频实际测试各厂商编码器能否在当前显卡/驱动上工作。
pub fn probe_hardware(ffmpeg: &Path) -> HardwareProbes {
    let mut probes = HardwareProbes::default();
    for vendor in HardwareVendor::ALL {
        for codec in VideoCodec::ALL {
            let ok = command(ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=256x256:r=30:d=0.2",
                    "-frames:v",
                    "3",
                    "-an",
                    "-c:v",
                    vendor.encoder(codec),
                    "-f",
                    "null",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            match codec {
                VideoCodec::H264 => probes[vendor.index()].h264 = ok,
                VideoCodec::H265 => probes[vendor.index()].hevc = ok,
            }
        }
    }
    probes
}

/// 构建一次 MP4 转换的 FFmpeg 参数（不含可执行文件路径）。
pub fn build_args(
    input: &Path,
    info: &MediaInfo,
    output: &Path,
    options: &Mp4Options,
    probes: &HardwareProbes,
) -> Vec<String> {
    let choice = choose_encoder(
        options.codec,
        options.hardware_enabled,
        options.preferred_vendor,
        probes,
    );
    let mut args: Vec<String> = vec![
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-nostats",
        "-progress",
        "pipe:1",
        "-i",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.push(input.display().to_string());
    args.extend(["-map", "0:v:0", "-map", "0:a:0?"].map(str::to_owned));

    let mut filters = Vec::new();
    if info.is_hdr {
        // HDR→SDR：先转到线性光，再用 tonemap 压缩动态范围，最后回到 BT.709 有限范围。
        // npl 是 zscale 的标称峰值亮度，数值越低画面越亮；默认 200 + hable 来自实际 HLG 素材调试。
        let npl = options.npl.clamp(50, 2000);
        filters.push(format!(
            "zscale=t=linear:npl={npl},format=gbrpf32le,zscale=p=bt709,tonemap=tonemap={}:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p",
            options.tone_map.ffmpeg_name()
        ));
    }
    if let Some(target) = options.target_short_side {
        if info.short_side() > target {
            if info.width >= info.height {
                filters.push(format!("scale=-2:{target}:flags=lanczos"));
            } else {
                filters.push(format!("scale={target}:-2:flags=lanczos"));
            }
        }
    }
    if filters.is_empty() && (info.width % 2 != 0 || info.height % 2 != 0) {
        filters.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".to_owned());
    }
    if !filters.is_empty() {
        args.push("-vf".to_owned());
        args.push(filters.join(","));
    }
    if let Some(target_fps) = options.target_fps {
        if info.fps.is_some_and(|source| source > target_fps + 0.01) {
            args.push("-r".to_owned());
            args.push(format!("{target_fps}"));
        }
    }

    // 明确写出输出色彩标记：HDR 源映射后固定 BT.709；SDR 源沿用探测到的原始标记。
    if info.is_hdr {
        args.extend(
            [
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-colorspace",
                "bt709",
                "-color_range",
                "tv",
            ]
            .map(str::to_owned),
        );
    } else {
        if let Some(value) = &info.color_primaries {
            args.push("-color_primaries".to_owned());
            args.push(value.clone());
        }
        if let Some(value) = &info.color_transfer {
            args.push("-color_trc".to_owned());
            args.push(value.clone());
        }
        if let Some(value) = &info.color_space {
            args.push("-colorspace".to_owned());
            args.push(value.clone());
        }
        if let Some(value) = &info.color_range {
            args.push("-color_range".to_owned());
            args.push(value.clone());
        }
    }

    let quality = options.quality.clamp(16, 35).to_string();
    match choice {
        EncoderChoice::Software(codec) => {
            args.extend(
                [
                    "-c:v",
                    codec.software_encoder(),
                    "-preset",
                    "medium",
                    "-crf",
                    &quality,
                    "-pix_fmt",
                    "yuv420p",
                ]
                .map(str::to_owned),
            );
        }
        EncoderChoice::Hardware { vendor, codec } => {
            args.extend(["-c:v", vendor.encoder(codec)].map(str::to_owned));
            match vendor {
                HardwareVendor::Nvidia => {
                    args.extend(["-rc", "vbr", "-cq", &quality, "-b:v", "0"].map(str::to_owned));
                }
                HardwareVendor::Intel => {
                    args.extend(["-global_quality", &quality].map(str::to_owned));
                }
                HardwareVendor::Amd => {
                    args.extend(["-rc", "cqp", "-qp_i", &quality, "-qp_p", &quality].map(str::to_owned));
                }
            }
            args.extend(["-pix_fmt", "yuv420p"].map(str::to_owned));
        }
    }
    args.extend(
        [
            "-c:a",
            "aac",
            "-b:a",
            &format!("{}k", options.audio_bitrate_kbps),
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ]
        .map(str::to_owned),
    );
    args.push(output.display().to_string());
    args
}

/// 通过 ffprobe 读到的音频信息。
#[derive(Debug, Clone, PartialEq)]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub duration_secs: Option<f64>,
    pub bit_rate: Option<u64>,
}

/// MP3 输出参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mp3Options {
    pub bitrate_kbps: u32,
}

impl Default for Mp3Options {
    fn default() -> Self {
        Self { bitrate_kbps: 192 }
    }
}

/// 调用 ffprobe 读取第一条音频流的信息；没有音频流时返回中文错误。
pub fn probe_audio(ffprobe: &Path, input: &Path) -> Result<AudioInfo, String> {
    let output = command(ffprobe)
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_streams",
            "-show_format",
        ])
        .arg(input)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("无法运行 ffprobe：{err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim().lines().last().unwrap_or("无法读取音频信息");
        return Err(format!("无法读取音频信息：{message}"));
    }
    parse_audio_json(&output.stdout)
}

/// 解析 ffprobe 的 JSON 输出，提取第一条音频流（拆出来便于单元测试）。
pub fn parse_audio_json(bytes: &[u8]) -> Result<AudioInfo, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|err| format!("无法解析音频信息：{err}"))?;
    let streams = root["streams"]
        .as_array()
        .ok_or_else(|| "音频信息中没有流列表".to_owned())?;
    let audio = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("audio"))
        .ok_or_else(|| "文件中没有可转换的音频流".to_owned())?;
    let duration_secs = root["format"]["duration"]
        .as_str()
        .and_then(|text| text.parse::<f64>().ok())
        .or_else(|| {
            audio["duration"]
                .as_str()
                .and_then(|text| text.parse::<f64>().ok())
        })
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    let sample_rate = audio["sample_rate"]
        .as_str()
        .and_then(|text| text.parse::<u32>().ok())
        .or_else(|| audio["sample_rate"].as_u64().map(|value| value as u32));
    let channels = audio["channels"].as_u64().map(|value| value as u32);
    let bit_rate = root["format"]["bit_rate"]
        .as_str()
        .and_then(|text| text.parse::<u64>().ok())
        .or_else(|| {
            audio["bit_rate"]
                .as_str()
                .and_then(|text| text.parse::<u64>().ok())
        });
    Ok(AudioInfo {
        codec: audio["codec_name"].as_str().unwrap_or("未知").to_owned(),
        sample_rate,
        channels,
        duration_secs,
        bit_rate,
    })
}

/// 构建一次 MP3 转换的 FFmpeg 参数（不含可执行文件路径）。
pub fn build_mp3_args(input: &Path, info: &AudioInfo, output: &Path, options: &Mp3Options) -> Vec<String> {
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-nostats",
        "-progress",
        "pipe:1",
        "-i",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.push(input.display().to_string());
    args.extend(["-vn", "-map", "0:a:0", "-c:a", "libmp3lame", "-b:a"].map(str::to_owned));
    args.push(format!("{}k", options.bitrate_kbps.clamp(64, 320)));
    if info.channels.is_some_and(|channels| channels > 2) {
        args.extend(["-ac", "2"].map(str::to_owned));
    }
    args.extend(["-id3v2_version", "3", "-f", "mp3"].map(str::to_owned));
    args.push(output.display().to_string());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(width: u32, height: u32, fps: Option<f64>) -> MediaInfo {
        MediaInfo {
            width,
            height,
            fps,
            duration_secs: Some(10.0),
            video_codec: "h264".to_owned(),
            audio_codec: Some("aac".to_owned()),
            has_audio: true,
            color_transfer: Some("bt709".to_owned()),
            color_primaries: Some("bt709".to_owned()),
            color_space: Some("bt709".to_owned()),
            color_range: Some("tv".to_owned()),
            pixel_format: Some("yuv420p".to_owned()),
            is_hdr: false,
        }
    }

    fn hdr_info() -> MediaInfo {
        MediaInfo {
            width: 1920,
            height: 1080,
            fps: Some(30.0),
            duration_secs: Some(8.0),
            video_codec: "hevc".to_owned(),
            audio_codec: Some("aac".to_owned()),
            has_audio: true,
            color_transfer: Some("arib-std-b67".to_owned()),
            color_primaries: Some("bt2020".to_owned()),
            color_space: Some("bt2020nc".to_owned()),
            color_range: Some("tv".to_owned()),
            pixel_format: Some("yuv420p10le".to_owned()),
            is_hdr: true,
        }
    }

    fn contains_pair(args: &[String], first: &str, second: &str) -> bool {
        args.windows(2).any(|pair| pair[0] == first && pair[1] == second)
    }

    #[test]
    fn parses_media_json_with_audio_and_fps() {
        let json = br#"{
            "streams": [
                {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"avg_frame_rate":"30000/1001","duration":"12.5","disposition":{"attached_pic":0}},
                {"codec_type":"audio","codec_name":"aac"}
            ],
            "format": {"duration":"12.5"}
        }"#;
        let parsed = parse_media_json(json).unwrap();
        assert_eq!(parsed.width, 1920);
        assert_eq!(parsed.height, 1080);
        assert!((parsed.fps.unwrap() - 29.97).abs() < 0.01);
        assert_eq!(parsed.duration_secs, Some(12.5));
        assert!(parsed.has_audio);
        assert_eq!(parsed.audio_codec.as_deref(), Some("aac"));
    }

    #[test]
    fn media_json_without_audio_is_supported_and_attached_pic_is_ignored() {
        let json = br#"{
            "streams": [
                {"codec_type":"video","codec_name":"mjpeg","width":600,"height":600,"disposition":{"attached_pic":1}},
                {"codec_type":"video","codec_name":"hevc","width":1280,"height":720,"avg_frame_rate":"60/1","disposition":{"attached_pic":0}}
            ],
            "format": {"duration":"5.0"}
        }"#;
        let parsed = parse_media_json(json).unwrap();
        assert_eq!(parsed.width, 1280);
        assert_eq!(parsed.fps, Some(60.0));
        assert!(!parsed.has_audio);
        assert!(parse_media_json(br#"{"streams":[]}"#).is_err());
    }

    #[test]
    fn encoder_choice_falls_back_to_cpu_and_respects_preferences() {
        let mut probes = HardwareProbes::default();
        probes[HardwareVendor::Nvidia.index()].h264 = true;
        probes[HardwareVendor::Intel.index()].h264 = true;
        assert_eq!(
            choose_encoder(VideoCodec::H264, false, None, &probes),
            EncoderChoice::Software(VideoCodec::H264)
        );
        assert_eq!(
            choose_encoder(VideoCodec::H264, true, None, &probes),
            EncoderChoice::Hardware {
                vendor: HardwareVendor::Nvidia,
                codec: VideoCodec::H264
            }
        );
        assert_eq!(
            choose_encoder(VideoCodec::H264, true, Some(HardwareVendor::Intel), &probes),
            EncoderChoice::Hardware {
                vendor: HardwareVendor::Intel,
                codec: VideoCodec::H264
            }
        );
        // H.265 没有任何硬件支持时回退 CPU。
        assert_eq!(
            choose_encoder(VideoCodec::H265, true, None, &probes),
            EncoderChoice::Software(VideoCodec::H265)
        );
    }

    #[test]
    fn build_args_use_software_encoder_and_optional_audio() {
        let args = build_args(
            Path::new("in.mkv"),
            &info(1920, 1080, Some(30.0)),
            Path::new("out.mp4"),
            &Mp4Options::default(),
            &HardwareProbes::default(),
        );
        assert!(contains_pair(&args, "-c:v", "libx264"));
        assert!(contains_pair(&args, "-crf", "23"));
        assert!(contains_pair(&args, "-map", "0:a:0?"));
        assert!(contains_pair(&args, "-b:a", "192k"));
        assert!(contains_pair(&args, "-f", "mp4"));
        assert_eq!(args.last().unwrap(), "out.mp4");
        assert!(!args.iter().any(|arg| arg == "-vf"));
        assert!(!args.iter().any(|arg| arg == "-r"));
    }

    #[test]
    fn build_args_scale_and_fps_only_apply_when_source_is_larger_or_faster() {
        let mut options = Mp4Options {
            target_short_side: Some(720),
            target_fps: Some(30.0),
            ..Default::default()
        };
        let landscape = build_args(
            Path::new("in.mkv"),
            &info(1920, 1080, Some(60.0)),
            Path::new("out.mp4"),
            &options,
            &HardwareProbes::default(),
        );
        assert!(contains_pair(&landscape, "-vf", "scale=-2:720:flags=lanczos"));
        assert!(contains_pair(&landscape, "-r", "30"));

        let portrait = build_args(
            Path::new("in.mkv"),
            &info(1080, 1920, Some(24.0)),
            Path::new("out.mp4"),
            &options,
            &HardwareProbes::default(),
        );
        assert!(contains_pair(&portrait, "-vf", "scale=720:-2:flags=lanczos"));
        assert!(!portrait.iter().any(|arg| arg == "-r"));

        // 源视频已经更小/更慢时，不放大也不提帧。
        options.target_short_side = Some(1080);
        let small = build_args(
            Path::new("in.mkv"),
            &info(1280, 720, Some(30.0)),
            Path::new("out.mp4"),
            &options,
            &HardwareProbes::default(),
        );
        assert!(!small.iter().any(|arg| arg == "-vf"));
        assert!(!small.iter().any(|arg| arg == "-r"));
    }

    #[test]
    fn build_args_use_nvenc_quality_when_hardware_is_available() {
        let mut probes = HardwareProbes::default();
        probes[HardwareVendor::Nvidia.index()].h264 = true;
        let args = build_args(
            Path::new("in.mkv"),
            &info(1280, 720, Some(30.0)),
            Path::new("out.mp4"),
            &Mp4Options::default(),
            &probes,
        );
        assert!(contains_pair(&args, "-c:v", "h264_nvenc"));
        assert!(contains_pair(&args, "-rc", "vbr"));
        assert!(contains_pair(&args, "-cq", "23"));
        assert!(contains_pair(&args, "-b:v", "0"));
        assert!(contains_pair(&args, "-c:a", "aac"));
        assert!(contains_pair(&args, "-progress", "pipe:1"));
    }

    #[test]
    fn hdr_source_gets_tone_mapping_and_bt709_tags() {
        let options = Mp4Options::default();
        assert_eq!(options.npl, 200);
        assert_eq!(options.tone_map, ToneMapCurve::Hable);
        let args = build_args(
            Path::new("in.mov"),
            &hdr_info(),
            Path::new("out.mp4"),
            &options,
            &HardwareProbes::default(),
        );
        let filter = args
            .windows(2)
            .find(|pair| pair[0] == "-vf")
            .map(|pair| pair[1].as_str())
            .expect("HDR 源必须带滤镜链");
        assert!(filter.contains("zscale=t=linear:npl=200"));
        assert!(filter.contains("format=gbrpf32le"));
        assert!(filter.contains("tonemap=tonemap=hable:desat=0"));
        assert!(filter.contains("zscale=t=bt709:m=bt709:r=tv"));
        assert!(filter.ends_with("format=yuv420p"));
        assert!(contains_pair(&args, "-color_primaries", "bt709"));
        assert!(contains_pair(&args, "-color_trc", "bt709"));
        assert!(contains_pair(&args, "-colorspace", "bt709"));
        assert!(contains_pair(&args, "-color_range", "tv"));
        // 缩放滤镜追加在色调映射链之后。
        let scaled = build_args(
            Path::new("in.mov"),
            &hdr_info(),
            Path::new("out.mp4"),
            &Mp4Options {
                target_short_side: Some(720),
                npl: 300,
                tone_map: ToneMapCurve::Mobius,
                ..Default::default()
            },
            &HardwareProbes::default(),
        );
        let filter = scaled
            .windows(2)
            .find(|pair| pair[0] == "-vf")
            .map(|pair| pair[1].as_str())
            .unwrap();
        assert!(filter.contains("npl=300"));
        assert!(filter.contains("tonemap=mobius"));
        assert!(filter.contains("format=yuv420p,scale=-2:720:flags=lanczos"));
    }

    #[test]
    fn sdr_source_keeps_its_color_tags_and_has_no_tone_mapping() {
        let args = build_args(
            Path::new("in.mkv"),
            &info(1280, 720, Some(30.0)),
            Path::new("out.mp4"),
            &Mp4Options::default(),
            &HardwareProbes::default(),
        );
        assert!(!args.iter().any(|arg| arg.contains("zscale")));
        assert!(contains_pair(&args, "-color_primaries", "bt709"));
        assert!(contains_pair(&args, "-color_trc", "bt709"));
        assert!(contains_pair(&args, "-colorspace", "bt709"));
        assert!(contains_pair(&args, "-color_range", "tv"));
    }

    #[test]
    fn media_json_detects_hdr_and_rotation() {
        let json = br#"{
            "streams": [{
                "codec_type": "video",
                "codec_name": "hevc",
                "width": 1920,
                "height": 1080,
                "avg_frame_rate": "30/1",
                "pix_fmt": "yuv420p10le",
                "color_transfer": "arib-std-b67",
                "color_primaries": "bt2020",
                "color_space": "bt2020nc",
                "color_range": "tv",
                "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}],
                "disposition": {"attached_pic": 0}
            }],
            "format": {"duration": "4.0"}
        }"#;
        let parsed = parse_media_json(json).unwrap();
        assert!(parsed.is_hdr);
        assert_eq!(parsed.color_transfer.as_deref(), Some("arib-std-b67"));
        assert_eq!(parsed.pixel_format.as_deref(), Some("yuv420p10le"));
        // 竖拍旋转元数据：宽高按显示方向交换。
        assert_eq!((parsed.width, parsed.height), (1080, 1920));
    }

    #[test]
    fn parses_audio_json_and_requires_an_audio_stream() {
        let json = br#"{
            "streams": [
                {"codec_type": "video", "codec_name": "h264", "width": 1280, "height": 720},
                {"codec_type": "audio", "codec_name": "flac", "sample_rate": "44100", "channels": 2, "duration": "9.5"}
            ],
            "format": {"duration": "9.5", "bit_rate": "900000"}
        }"#;
        let parsed = parse_audio_json(json).unwrap();
        assert_eq!(parsed.codec, "flac");
        assert_eq!(parsed.sample_rate, Some(44100));
        assert_eq!(parsed.channels, Some(2));
        assert_eq!(parsed.duration_secs, Some(9.5));
        assert!(parse_audio_json(br#"{"streams":[{"codec_type":"video"}]}"#).is_err());
    }

    #[test]
    fn mp3_args_use_lame_and_downmix_multichannel_sources() {
        let stereo = AudioInfo {
            codec: "flac".to_owned(),
            sample_rate: Some(44100),
            channels: Some(2),
            duration_secs: Some(3.0),
            bit_rate: None,
        };
        let args = build_mp3_args(
            Path::new("in.flac"),
            &stereo,
            Path::new("out.mp3"),
            &Mp3Options::default(),
        );
        assert!(contains_pair(&args, "-c:a", "libmp3lame"));
        assert!(contains_pair(&args, "-b:a", "192k"));
        assert!(contains_pair(&args, "-map", "0:a:0"));
        assert!(contains_pair(&args, "-f", "mp3"));
        assert!(!args.iter().any(|arg| arg == "-ac"));
        assert_eq!(args.last().unwrap(), "out.mp3");

        let surround = AudioInfo {
            channels: Some(6),
            ..stereo
        };
        let args = build_mp3_args(
            Path::new("in.mkv"),
            &surround,
            Path::new("out.mp3"),
            &Mp3Options { bitrate_kbps: 320 },
        );
        assert!(contains_pair(&args, "-ac", "2"));
        assert!(contains_pair(&args, "-b:a", "320k"));
    }
}
