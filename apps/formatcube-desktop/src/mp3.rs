//! “转为 MP3”页面的数据模型与后台 FFmpeg 任务。

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use eframe::egui;
use formatcube_media::{self as media, AudioInfo, Mp3Options};

use crate::app::FileItem;
use crate::batch::{WorkloadKind, recommended_workers};

#[derive(Debug, Clone, PartialEq)]
pub enum Mp3Status {
    Pending,
    Running { fraction: Option<f32> },
    Done { output: PathBuf, bytes: u64 },
    Failed { message: String },
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Mp3Entry {
    pub file: FileItem,
    pub info: AudioInfo,
    pub status: Mp3Status,
}

#[derive(Debug, Clone)]
pub struct Mp3Job {
    pub index: usize,
    pub input: PathBuf,
    pub info: AudioInfo,
}

#[derive(Debug, Clone)]
pub enum Mp3Outcome {
    Done { output: PathBuf, bytes: u64 },
    Failed { message: String },
    Cancelled,
}

#[derive(Debug, Clone)]
pub enum Mp3Event {
    Started { index: usize },
    Progress { index: usize, fraction: f32 },
    Finished { index: usize, outcome: Mp3Outcome },
    AllDone,
}

/// 在后台线程中并发把一批文件的音轨转为 MP3。
///
/// 并发数量根据 CPU 核心数和可用内存自动决定；事件接收端与取消令牌的用法保持不变。
pub fn spawn_mp3_batch(
    ctx: egui::Context,
    ffmpeg: PathBuf,
    jobs: Vec<Mp3Job>,
    options: Mp3Options,
) -> (Receiver<Mp3Event>, Arc<AtomicBool>) {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);

    thread::spawn(move || {
        let mut reserved = HashSet::new();
        let mut ready = Vec::new();
        for job in jobs {
            if worker_cancel.load(Ordering::Relaxed) {
                let _ = sender.send(Mp3Event::Finished {
                    index: job.index,
                    outcome: Mp3Outcome::Cancelled,
                });
                ctx.request_repaint();
                continue;
            }
            match output_path(&job.input, job.index, &mut reserved) {
                Ok((final_path, temp_path)) => ready.push((job, final_path, temp_path)),
                Err(message) => {
                    let _ = sender.send(Mp3Event::Started { index: job.index });
                    let _ = sender.send(Mp3Event::Finished {
                        index: job.index,
                        outcome: Mp3Outcome::Failed { message },
                    });
                    ctx.request_repaint();
                }
            }
        }

        let workers = recommended_workers(WorkloadKind::Audio, ready.len());
        if workers > 0 {
            let next = AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    let next = &next;
                    let ready = &ready;
                    let sender = &sender;
                    let ctx = &ctx;
                    let worker_cancel = &worker_cancel;
                    let ffmpeg = &ffmpeg;
                    let options = &options;
                    scope.spawn(move || {
                        loop {
                            let next_index = next.fetch_add(1, Ordering::Relaxed);
                            if next_index >= ready.len() {
                                break;
                            }
                            let (job, final_path, temp_path) = &ready[next_index];
                            if worker_cancel.load(Ordering::Relaxed) {
                                let _ = sender.send(Mp3Event::Finished {
                                    index: job.index,
                                    outcome: Mp3Outcome::Cancelled,
                                });
                                ctx.request_repaint();
                                continue;
                            }
                            let _ = sender.send(Mp3Event::Started { index: job.index });
                            ctx.request_repaint();
                            let outcome = run_job(
                                ffmpeg,
                                job,
                                options,
                                worker_cancel,
                                sender,
                                ctx,
                                final_path.clone(),
                                temp_path.clone(),
                            );
                            let _ = sender.send(Mp3Event::Finished {
                                index: job.index,
                                outcome,
                            });
                            ctx.request_repaint();
                        }
                    });
                }
            });
        }
        let _ = sender.send(Mp3Event::AllDone);
        ctx.request_repaint();
    });

    (receiver, cancel)
}

fn output_path(
    input: &Path,
    job_index: usize,
    reserved: &mut HashSet<String>,
) -> Result<(PathBuf, PathBuf), String> {
    let directory = input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| "无法从文件名推导输出文件名".to_owned())?;
    let base = directory.join(format!("{stem}.mp3"));
    let final_path = if !base.exists() && !reserved.contains(&reservation_key(&base)) {
        base
    } else {
        let mut number = 1u32;
        loop {
            let candidate = directory.join(format!("{stem}_{number}.mp3"));
            if !candidate.exists() && !reserved.contains(&reservation_key(&candidate)) {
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
    reserved.insert(reservation_key(&final_path));
    let temp_path = directory.join(format!(".formatcube-{}-{job_index}.mp3.part", std::process::id()));
    Ok((final_path, temp_path))
}

fn reservation_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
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
    job: &Mp3Job,
    options: &Mp3Options,
    cancel: &AtomicBool,
    sender: &mpsc::Sender<Mp3Event>,
    ctx: &egui::Context,
    final_path: PathBuf,
    temp_path: PathBuf,
) -> Mp3Outcome {
    let args = media::build_mp3_args(&job.input, &job.info, &temp_path, options);
    let mut command = media::command(ffmpeg);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return Mp3Outcome::Failed {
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
                        let _ = progress_sender.send(Mp3Event::Progress {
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
        return Mp3Outcome::Cancelled;
    }
    let success = status.as_ref().is_some_and(|status| status.success());
    if !success {
        let _ = fs::remove_file(&temp_path);
        let tail = stderr_tail(&stderr);
        let code = status.and_then(|status| status.code()).unwrap_or(-1);
        return Mp3Outcome::Failed {
            message: if tail.is_empty() {
                format!("FFmpeg 转换失败（退出码 {code}）")
            } else {
                format!("FFmpeg 转换失败：{tail}")
            },
        };
    }
    if final_path.exists() {
        let _ = fs::remove_file(&temp_path);
        return Mp3Outcome::Failed {
            message: format!("输出文件已存在，未覆盖：{}", final_path.display()),
        };
    }
    match fs::rename(&temp_path, &final_path) {
        Ok(()) => {
            let bytes = fs::metadata(&final_path).map(|meta| meta.len()).unwrap_or(0);
            Mp3Outcome::Done {
                output: final_path,
                bytes,
            }
        }
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            Mp3Outcome::Failed {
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
            let path = std::env::temp_dir().join(format!("formatcube-mp3-test-{}-{id}", std::process::id()));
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
    fn output_paths_auto_rename_existing_mp3() {
        let dir = TempDir::new();
        let input = dir.path.join("song.flac");
        fs::write(&input, b"x").unwrap();
        fs::write(dir.path.join("song.mp3"), b"x").unwrap();
        let (final_path, temp_path) = output_path(&input, 0, &mut HashSet::new()).unwrap();
        assert_eq!(final_path.file_name().unwrap(), "song_1.mp3");
        assert!(temp_path.to_string_lossy().ends_with(".mp3.part"));
    }

    #[test]
    fn output_paths_are_reserved_for_same_stem_inputs_in_one_batch() {
        let dir = TempDir::new();
        let first = dir.path.join("song.flac");
        let second = dir.path.join("song.wav");
        fs::write(&first, b"x").unwrap();
        fs::write(&second, b"x").unwrap();
        let mut reserved = HashSet::new();
        let (first_path, first_temp) = output_path(&first, 0, &mut reserved).unwrap();
        let (second_path, second_temp) = output_path(&second, 1, &mut reserved).unwrap();
        assert_eq!(first_path.file_name().unwrap(), "song.mp3");
        assert_eq!(second_path.file_name().unwrap(), "song_1.mp3");
        assert_ne!(first_temp, second_temp);
    }

    #[test]
    fn real_ffmpeg_batch_extracts_mp3_from_audio() {
        let Some(ffmpeg) = formatcube_core::probe_ffmpeg().found else {
            return;
        };
        let Some(ffprobe) = media::ffprobe_path(&ffmpeg) else {
            return;
        };
        let dir = TempDir::new();
        let input = dir.path.join("sample.flac");
        let status = media::command(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "flac",
            ])
            .arg(&input)
            .status()
            .expect("运行测试用 FFmpeg");
        assert!(status.success(), "生成测试音频失败");

        let info = media::probe_audio(&ffprobe, &input).expect("读取测试音频信息");
        assert!(info.channels.is_some());
        let (receiver, _cancel) = spawn_mp3_batch(
            egui::Context::default(),
            ffmpeg.clone(),
            vec![Mp3Job {
                index: 0,
                input: input.clone(),
                info,
            }],
            Mp3Options { bitrate_kbps: 128 },
        );
        let outcome = loop {
            match receiver.recv_timeout(Duration::from_secs(60)).unwrap() {
                Mp3Event::Finished { outcome, .. } => break outcome,
                Mp3Event::Started { .. } | Mp3Event::Progress { .. } => {}
                Mp3Event::AllDone => panic!("没有收到完成事件"),
            }
        };
        let output = match outcome {
            Mp3Outcome::Done { output, bytes } => {
                assert!(bytes > 0);
                output
            }
            other => panic!("转换失败：{other:?}"),
        };
        assert_eq!(output.file_name().unwrap(), "sample.mp3");
        let out_info = media::probe_audio(&ffprobe, &output).expect("读取输出音频信息");
        assert_eq!(out_info.codec, "mp3");
        assert!((out_info.duration_secs.unwrap() - 1.0).abs() < 0.2);
        assert!(input.exists());
    }
}
