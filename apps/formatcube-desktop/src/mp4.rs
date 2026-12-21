//! “转为 MP4”页面的数据模型与后台 FFmpeg 任务。

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use eframe::egui;
use formatcube_media::{self as media, HardwareProbes, MediaInfo, Mp4Options};

use crate::app::FileItem;

/// “转为 MP4”页面里一个文件的状态。
#[derive(Debug, Clone, PartialEq)]
pub enum Mp4Status {
    Pending,
    Running { fraction: Option<f32> },
    Done { output: PathBuf, bytes: u64 },
    Failed { message: String },
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Mp4Entry {
    pub file: FileItem,
    pub info: MediaInfo,
    pub status: Mp4Status,
}

#[derive(Debug, Clone)]
pub struct Mp4Job {
    pub index: usize,
    pub input: PathBuf,
    pub info: MediaInfo,
}

#[derive(Debug, Clone)]
pub enum Mp4Outcome {
    Done { output: PathBuf, bytes: u64 },
    Failed { message: String },
    Cancelled,
}

#[derive(Debug, Clone)]
pub enum Mp4Event {
    Started { index: usize },
    Progress { index: usize, fraction: f32 },
    Finished { index: usize, outcome: Mp4Outcome },
    AllDone,
}

/// 在后台线程中依次转换一批视频。返回事件接收端与取消令牌。
pub fn spawn_mp4_batch(
    ctx: egui::Context,
    ffmpeg: PathBuf,
    jobs: Vec<Mp4Job>,
    options: Mp4Options,
    probes: HardwareProbes,
) -> (Receiver<Mp4Event>, Arc<AtomicBool>) {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);

    thread::spawn(move || {
        for job in jobs {
            if worker_cancel.load(Ordering::Relaxed) {
                let _ = sender.send(Mp4Event::Finished {
                    index: job.index,
                    outcome: Mp4Outcome::Cancelled,
                });
                ctx.request_repaint();
                continue;
            }
            let _ = sender.send(Mp4Event::Started { index: job.index });
            ctx.request_repaint();
            let outcome = run_job(&ffmpeg, &job, &options, &probes, &worker_cancel, &sender, &ctx);
            let _ = sender.send(Mp4Event::Finished {
                index: job.index,
                outcome,
            });
            ctx.request_repaint();
        }
        let _ = sender.send(Mp4Event::AllDone);
        ctx.request_repaint();
    });

    (receiver, cancel)
}

fn output_path(input: &Path) -> Result<(PathBuf, PathBuf), String> {
    let directory = input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| "无法从文件名推导输出文件名".to_owned())?;
    let base = directory.join(format!("{stem}.mp4"));
    let final_path = if !base.exists() {
        base
    } else {
        let mut number = 1u32;
        loop {
            let candidate = directory.join(format!("{stem}_{number}.mp4"));
            if !candidate.exists() {
                break candidate;
            }
            number += 1;
            if number > 100_000 {
                return Err("同名文件过多，无法生成新的输出文件名".to_owned());
            }
        }
    };
    if final_path == input {
        return Err("输出路径与输入文件相同，已拒绝覆盖".to_owned());
    }
    let temp_path = directory.join(format!(".formatcube-{}.mp4.part", std::process::id()));
    Ok((final_path, temp_path))
}

fn stderr_tail(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let start = lines.len().saturating_sub(3);
    lines[start..].join(" | ")
}

fn run_job(
    ffmpeg: &Path,
    job: &Mp4Job,
    options: &Mp4Options,
    probes: &HardwareProbes,
    cancel: &AtomicBool,
    sender: &mpsc::Sender<Mp4Event>,
    ctx: &egui::Context,
) -> Mp4Outcome {
    let (final_path, temp_path) = match output_path(&job.input) {
        Ok(paths) => paths,
        Err(message) => return Mp4Outcome::Failed { message },
    };

    let args = media::build_args(&job.input, &job.info, &temp_path, options, probes);
    let mut command = media::command(ffmpeg);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return Mp4Outcome::Failed {
                message: format!("无法启动 FFmpeg：{err}"),
            };
        }
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stderr_handle = thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_string(&mut text);
        }
        text
    });

    let progress_sender = sender.clone();
    let progress_ctx = ctx.clone();
    let progress_index = job.index;
    let duration = job.info.duration_secs;
    let stdout_handle = thread::spawn(move || {
        let Some(stdout) = stdout else {
            return;
        };
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(value) = line.strip_prefix("out_time_us=") {
                if let (Ok(micros), Some(duration)) = (value.trim().parse::<f64>(), duration) {
                    if duration > 0.0 {
                        let fraction = (micros / 1_000_000.0 / duration).clamp(0.0, 1.0) as f32;
                        let _ = progress_sender.send(Mp4Event::Progress {
                            index: progress_index,
                            fraction,
                        });
                        progress_ctx.request_repaint();
                    }
                }
            }
        }
    });

    let mut cancelled = false;
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let _ = stdout_handle.join();
    let stderr = stderr_handle.join().unwrap_or_default();

    if cancelled || cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&temp_path);
        return Mp4Outcome::Cancelled;
    }
    let success = status.as_ref().is_some_and(|status| status.success());
    if !success {
        let _ = fs::remove_file(&temp_path);
        let tail = stderr_tail(&stderr);
        let code = status.and_then(|status| status.code()).unwrap_or(-1);
        return Mp4Outcome::Failed {
            message: if tail.is_empty() {
                format!("FFmpeg 转换失败（退出码 {code}）")
            } else {
                format!("FFmpeg 转换失败：{tail}")
            },
        };
    }
    if final_path.exists() {
        let _ = fs::remove_file(&temp_path);
        return Mp4Outcome::Failed {
            message: format!("输出文件已存在，未覆盖：{}", final_path.display()),
        };
    }
    match fs::rename(&temp_path, &final_path) {
        Ok(()) => {
            let bytes = fs::metadata(&final_path).map(|meta| meta.len()).unwrap_or(0);
            Mp4Outcome::Done {
                output: final_path,
                bytes,
            }
        }
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            Mp4Outcome::Failed {
                message: format!("无法写入输出文件：{err}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("formatcube-mp4-test-{}-{id}", std::process::id(),));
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

    #[test]
    fn output_paths_auto_rename_existing_mp4() {
        let dir = TempDir::new();
        let input = dir.path.join("clip.mkv");
        fs::write(&input, b"x").unwrap();
        fs::write(dir.path.join("clip.mp4"), b"x").unwrap();
        let (final_path, temp_path) = output_path(&input).unwrap();
        assert_eq!(final_path.file_name().unwrap(), "clip_1.mp4");
        assert!(temp_path.to_string_lossy().ends_with(".mp4.part"));
    }

    #[test]
    fn real_ffmpeg_batch_converts_and_applies_supported_parameters() {
        let Some(ffmpeg) = formatcube_core::probe_ffmpeg().found else {
            return;
        };
        let Some(ffprobe) = media::ffprobe_path(&ffmpeg) else {
            return;
        };
        let dir = TempDir::new();
        let input = dir.path.join("sample.mkv");
        let status = media::command(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=30:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&input)
            .status()
            .expect("运行测试用 FFmpeg");
        assert!(status.success(), "生成测试视频失败");

        let info = media::probe_media(&ffprobe, &input).expect("读取测试视频信息");
        assert_eq!((info.width, info.height), (640, 360));
        assert!(info.has_audio);

        let options = Mp4Options {
            codec: media::VideoCodec::H264,
            quality: 28,
            target_short_side: Some(240),
            target_fps: Some(24.0),
            audio_bitrate_kbps: 128,
            hardware_enabled: false,
            preferred_vendor: None,
            ..Mp4Options::default()
        };
        let (receiver, _cancel) = spawn_mp4_batch(
            egui::Context::default(),
            ffmpeg.clone(),
            vec![Mp4Job {
                index: 0,
                input: input.clone(),
                info,
            }],
            options,
            HardwareProbes::default(),
        );
        let outcome = loop {
            match receiver.recv_timeout(Duration::from_secs(60)).unwrap() {
                Mp4Event::Finished { outcome, .. } => break outcome,
                Mp4Event::Started { .. } | Mp4Event::Progress { .. } => {}
                Mp4Event::AllDone => panic!("没有收到完成事件"),
            }
        };
        let output = match outcome {
            Mp4Outcome::Done { output, bytes } => {
                assert!(bytes > 0);
                output
            }
            other => panic!("转换失败：{other:?}"),
        };
        assert_eq!(output.file_name().unwrap(), "sample.mp4");
        let out_info = media::probe_media(&ffprobe, &output).expect("读取输出视频信息");
        assert_eq!(out_info.height, 240);
        assert_eq!(out_info.width, 426);
        assert!((out_info.fps.unwrap() - 24.0).abs() < 0.5);
        assert!(out_info.has_audio);
        assert!(dir.path.join("sample.mkv").exists());
    }
}
