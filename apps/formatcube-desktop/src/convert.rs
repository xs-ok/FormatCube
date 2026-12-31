//! 后台批量转换的编排：输出路径规划、临时文件、落盘改名与事件通知。

use std::collections::HashSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use formatcube_image::{ConvertError, JpegOptions, encode_jpeg};

use crate::batch::{WorkloadKind, recommended_workers};

/// 输出文件已存在时的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    AutoRename,
    Skip,
    Overwrite,
}

impl ConflictPolicy {
    /// 与“同名文件”下拉框的索引对应。
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Skip,
            2 => Self::Overwrite,
            _ => Self::AutoRename,
        }
    }
}

#[derive(Debug, Clone)]
pub struct JpegJob {
    /// 在界面文件列表中的下标。
    pub index: usize,
    pub input: PathBuf,
}

#[derive(Debug, Clone)]
pub enum ConvertOutcome {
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

#[derive(Debug, Clone)]
pub enum ConvertEvent {
    Started { index: usize },
    Finished { index: usize, outcome: ConvertOutcome },
    AllDone,
}

/// 在后台线程里并发处理一批 JPG 任务。
///
/// 并发数量根据 CPU 核心数和可用内存自动决定；事件接收端与取消令牌的用法保持不变。
pub fn spawn_jpeg_batch(
    ctx: egui::Context,
    jobs: Vec<JpegJob>,
    options: JpegOptions,
    conflict: ConflictPolicy,
    output_dir: Option<PathBuf>,
) -> (Receiver<ConvertEvent>, Arc<AtomicBool>) {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);

    thread::spawn(move || {
        // 先统一规划输出路径，避免多个 worker 同时抢同一个文件名。
        let mut reserved = HashSet::new();
        let mut ready = Vec::new();
        for job in &jobs {
            if worker_cancel.load(Ordering::Relaxed) {
                let _ = sender.send(ConvertEvent::Finished {
                    index: job.index,
                    outcome: ConvertOutcome::Cancelled,
                });
                continue;
            }
            match plan_output(
                &job.input,
                conflict,
                job.index,
                output_dir.as_deref(),
                &mut reserved,
            ) {
                Ok(PlannedOutput::Convert {
                    final_path,
                    temp_path,
                }) => ready.push((job.index, job.input.clone(), final_path, temp_path)),
                Ok(PlannedOutput::Skip { existing }) => {
                    let _ = sender.send(ConvertEvent::Started { index: job.index });
                    let _ = sender.send(ConvertEvent::Finished {
                        index: job.index,
                        outcome: ConvertOutcome::Skipped { output: existing },
                    });
                    ctx.request_repaint();
                }
                Err(message) => {
                    let _ = sender.send(ConvertEvent::Started { index: job.index });
                    let _ = sender.send(ConvertEvent::Finished {
                        index: job.index,
                        outcome: ConvertOutcome::Failed { message },
                    });
                    ctx.request_repaint();
                }
            }
        }

        let workers = recommended_workers(WorkloadKind::Image, ready.len());
        if workers > 0 {
            let next = AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    let next = &next;
                    let ready = &ready;
                    let sender = &sender;
                    let ctx = &ctx;
                    let worker_cancel = &worker_cancel;
                    let options = &options;
                    scope.spawn(move || {
                        loop {
                            let next_index = next.fetch_add(1, Ordering::Relaxed);
                            if next_index >= ready.len() {
                                break;
                            }
                            let (index, input, final_path, temp_path) = &ready[next_index];
                            if worker_cancel.load(Ordering::Relaxed) {
                                let _ = sender.send(ConvertEvent::Finished {
                                    index: *index,
                                    outcome: ConvertOutcome::Cancelled,
                                });
                                ctx.request_repaint();
                                continue;
                            }
                            let _ = sender.send(ConvertEvent::Started { index: *index });
                            ctx.request_repaint();
                            let job = JpegJob {
                                index: *index,
                                input: input.clone(),
                            };
                            let outcome = convert_prepared(
                                &job,
                                final_path,
                                temp_path,
                                options,
                                conflict,
                                worker_cancel,
                            );
                            let _ = sender.send(ConvertEvent::Finished {
                                index: *index,
                                outcome,
                            });
                            ctx.request_repaint();
                        }
                    });
                }
            });
        }
        let _ = sender.send(ConvertEvent::AllDone);
        ctx.request_repaint();
    });

    (receiver, cancel)
}

enum PlannedOutput {
    Convert { final_path: PathBuf, temp_path: PathBuf },
    Skip { existing: PathBuf },
}

fn plan_output(
    input: &Path,
    conflict: ConflictPolicy,
    job_index: usize,
    output_dir: Option<&Path>,
    reserved: &mut HashSet<String>,
) -> Result<PlannedOutput, String> {
    let directory = match output_dir {
        Some(dir) => {
            if !dir.is_dir() {
                return Err(format!("输出目录不存在：{}", dir.display()));
            }
            dir.to_path_buf()
        }
        None => input
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
    };
    let stem = input
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| "无法从文件名推导输出文件名".to_owned())?;

    let base = directory.join(format!("{stem}.jpg"));
    let unavailable = |path: &Path| path.exists() || reserved.contains(&reservation_key(path));
    let next_available = || -> Result<PathBuf, String> {
        let mut number = 1u32;
        loop {
            let candidate = directory.join(format!("{stem}_{number}.jpg"));
            if !candidate.exists() && !reserved.contains(&reservation_key(&candidate)) {
                return Ok(candidate);
            }
            number += 1;
            if number > 100_000 {
                return Err("同名文件过多，无法生成新的输出文件名".to_owned());
            }
        }
    };
    let final_path = match conflict {
        ConflictPolicy::AutoRename => {
            if unavailable(&base) {
                next_available()?
            } else {
                base
            }
        }
        ConflictPolicy::Skip => {
            if unavailable(&base) {
                return Ok(PlannedOutput::Skip { existing: base });
            }
            base
        }
        ConflictPolicy::Overwrite => {
            if reserved.contains(&reservation_key(&base)) {
                next_available()?
            } else {
                base
            }
        }
    };

    if final_path == input {
        return Err("输出路径与输入文件相同，已拒绝覆盖".to_owned());
    }
    reserved.insert(reservation_key(&final_path));

    let temp_path = directory.join(format!(".formatcube-{}-{job_index}.tmp", std::process::id()));
    Ok(PlannedOutput::Convert {
        final_path,
        temp_path,
    })
}

fn reservation_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn convert_prepared(
    job: &JpegJob,
    final_path: &Path,
    temp_path: &Path,
    options: &JpegOptions,
    conflict: ConflictPolicy,
    cancel: &AtomicBool,
) -> ConvertOutcome {
    if cancel.load(Ordering::Relaxed) {
        return ConvertOutcome::Cancelled;
    }

    let result = catch_unwind(AssertUnwindSafe(|| {
        encode_jpeg(&job.input, temp_path, options, cancel)
    }));

    let outcome = match result {
        Ok(Ok(info)) => {
            if cancel.load(Ordering::Relaxed) {
                ConvertOutcome::Cancelled
            } else {
                match commit_output(temp_path, final_path, conflict) {
                    Ok(()) => ConvertOutcome::Done {
                        output: final_path.to_path_buf(),
                        width: info.width,
                        height: info.height,
                        bytes: info.bytes,
                    },
                    Err(message) => ConvertOutcome::Failed { message },
                }
            }
        }
        Ok(Err(ConvertError::Cancelled)) => ConvertOutcome::Cancelled,
        Ok(Err(error)) => ConvertOutcome::Failed {
            message: error.to_string(),
        },
        Err(_) => ConvertOutcome::Failed {
            message: "转换时发生内部错误（已捕获异常）".to_owned(),
        },
    };

    if !matches!(outcome, ConvertOutcome::Done { .. }) {
        let _ = fs::remove_file(temp_path);
    }
    outcome
}

pub(crate) fn commit_output(temp: &Path, final_path: &Path, conflict: ConflictPolicy) -> Result<(), String> {
    if conflict == ConflictPolicy::Overwrite {
        match fs::rename(temp, final_path) {
            Ok(()) => return Ok(()),
            Err(first_error) => {
                // Windows 上通常第一次就能替换；若目标被占用或不允许替换，再显式移除后重试。
                if final_path.exists() {
                    fs::remove_file(final_path).map_err(|err| format!("无法替换已存在的文件：{err}"))?;
                    fs::rename(temp, final_path)
                        .map_err(|err| format!("无法写入输出文件：{err}（{first_error}）"))?;
                    return Ok(());
                }
                return Err(format!("无法写入输出文件：{first_error}"));
            }
        }
    }

    // 自动重命名与跳过策略下，计划路径理论上不存在；若被别的程序抢先占用，报错而不是覆盖。
    if final_path.exists() {
        return Err(format!("输出文件已存在，未覆盖：{}", final_path.display()));
    }
    fs::rename(temp, final_path).map_err(|err| format!("无法写入输出文件：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("formatcube-convert-test-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.path.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn png_bytes() -> Vec<u8> {
        let image = image::RgbaImage::from_fn(6, 4, |x, y| {
            image::Rgba([(x * 40) as u8, (y * 60) as u8, 120, 255])
        });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn run_batch(
        jobs: Vec<JpegJob>,
        conflict: ConflictPolicy,
        output_dir: Option<PathBuf>,
    ) -> Vec<(usize, ConvertOutcome)> {
        let (receiver, _cancel) = spawn_jpeg_batch(
            egui::Context::default(),
            jobs,
            JpegOptions {
                quality: 85,
                ..Default::default()
            },
            conflict,
            output_dir,
        );
        let mut outcomes = Vec::new();
        loop {
            match receiver.recv_timeout(Duration::from_secs(20)).unwrap() {
                ConvertEvent::Started { .. } => {}
                ConvertEvent::Finished { index, outcome } => outcomes.push((index, outcome)),
                ConvertEvent::AllDone => break,
            }
        }
        outcomes.sort_by_key(|(index, _)| *index);
        outcomes
    }

    #[test]
    fn auto_rename_keeps_existing_file_and_outputs_new_jpg() {
        let dir = TempDir::new();
        let input = dir.file("photo.png", &png_bytes());
        let existing = dir.file("photo.jpg", b"old file");
        let (receiver, _cancel) = spawn_jpeg_batch(
            egui::Context::default(),
            vec![JpegJob {
                index: 0,
                input: input.clone(),
            }],
            JpegOptions::default(),
            ConflictPolicy::AutoRename,
            None,
        );
        let outcome = loop {
            match receiver.recv_timeout(Duration::from_secs(20)).unwrap() {
                ConvertEvent::Finished { outcome, .. } => break outcome,
                ConvertEvent::Started { .. } => {}
                ConvertEvent::AllDone => panic!("没有收到完成事件"),
            }
        };
        match outcome {
            ConvertOutcome::Done {
                output,
                width,
                height,
                ..
            } => {
                assert_eq!(output.file_name().unwrap(), "photo_1.jpg");
                assert_eq!((width, height), (6, 4));
                let bytes = fs::read(&output).unwrap();
                assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
            }
            other => panic!("意外的结果：{other:?}"),
        }
        assert_eq!(fs::read(&existing).unwrap(), b"old file");
        assert!(input.exists());
    }

    #[test]
    fn skip_policy_leaves_existing_file_untouched() {
        let dir = TempDir::new();
        let input = dir.file("photo.png", &png_bytes());
        let existing = dir.file("photo.jpg", b"old file");
        let outcomes = run_batch(vec![JpegJob { index: 0, input }], ConflictPolicy::Skip, None);
        assert!(matches!(
            outcomes.as_slice(),
            [(0, ConvertOutcome::Skipped { output })] if output == &existing
        ));
        assert_eq!(fs::read(&existing).unwrap(), b"old file");
    }

    #[test]
    fn overwrite_policy_replaces_existing_jpg() {
        let dir = TempDir::new();
        let input = dir.file("photo.png", &png_bytes());
        let existing = dir.file("photo.jpg", b"old file");
        let outcomes = run_batch(vec![JpegJob { index: 0, input }], ConflictPolicy::Overwrite, None);
        assert!(matches!(
            outcomes.as_slice(),
            [(0, ConvertOutcome::Done { output, .. })] if output == &existing
        ));
        let bytes = fs::read(&existing).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        assert_ne!(bytes, b"old file");
    }

    #[test]
    fn broken_file_fails_without_stopping_the_batch_or_leaving_temp_files() {
        let dir = TempDir::new();
        let broken = dir.file("broken.png", b"not an image");
        let good = dir.file("good.png", &png_bytes());
        let outcomes = run_batch(
            vec![
                JpegJob {
                    index: 0,
                    input: broken,
                },
                JpegJob {
                    index: 1,
                    input: good,
                },
            ],
            ConflictPolicy::AutoRename,
            None,
        );
        assert_eq!(outcomes.len(), 2);
        assert!(matches!(
            &outcomes[0],
            (0, ConvertOutcome::Failed { message }) if message.contains("解码")
        ));
        assert!(matches!(&outcomes[1], (1, ConvertOutcome::Done { .. })));
        let leftovers: Vec<_> = fs::read_dir(&dir.path)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "残留临时文件：{leftovers:?}");
    }

    #[test]
    fn auto_rename_skips_taken_suffixes() {
        let dir = TempDir::new();
        let input = dir.file("photo.png", b"x");
        dir.file("photo.jpg", b"x");
        dir.file("photo_1.jpg", b"x");
        let mut reserved = HashSet::new();
        match plan_output(&input, ConflictPolicy::AutoRename, 0, None, &mut reserved).unwrap() {
            PlannedOutput::Convert { final_path, .. } => {
                assert_eq!(final_path.file_name().unwrap(), "photo_2.jpg");
            }
            PlannedOutput::Skip { .. } => panic!("不应跳过"),
        }
    }

    #[test]
    fn planning_reserves_names_for_same_stem_inputs_in_one_batch() {
        let dir = TempDir::new();
        let first = dir.file("photo.png", b"x");
        let second = dir.file("PHOTO.jpeg", b"x");
        let mut reserved = HashSet::new();
        let first_plan = plan_output(&first, ConflictPolicy::AutoRename, 0, None, &mut reserved).unwrap();
        let second_plan = plan_output(&second, ConflictPolicy::AutoRename, 1, None, &mut reserved).unwrap();
        let PlannedOutput::Convert {
            final_path: first_path,
            ..
        } = first_plan
        else {
            panic!("第一张图片不应跳过");
        };
        let PlannedOutput::Convert {
            final_path: second_path,
            ..
        } = second_plan
        else {
            panic!("第二张图片不应跳过");
        };
        assert_eq!(first_path.file_name().unwrap(), "photo.jpg");
        assert_eq!(second_path.file_name().unwrap(), "PHOTO_1.jpg");
    }

    #[test]
    fn custom_output_directory_is_used() {
        let dir = TempDir::new();
        let input = dir.file("photo.png", &png_bytes());
        let output_dir = dir.path.join("exports");
        fs::create_dir_all(&output_dir).unwrap();
        let outcomes = run_batch(
            vec![JpegJob { index: 0, input }],
            ConflictPolicy::AutoRename,
            Some(output_dir.clone()),
        );
        match outcomes.as_slice() {
            [(0, ConvertOutcome::Done { output, .. })] => {
                assert_eq!(output.parent().unwrap(), output_dir.as_path());
                assert_eq!(output.file_name().unwrap(), "photo.jpg");
                assert!(output.is_file());
                assert!(!dir.path.join("photo.jpg").exists());
            }
            other => panic!("意外的结果：{other:?}"),
        }
    }

    #[test]
    fn missing_custom_output_directory_fails_cleanly() {
        let dir = TempDir::new();
        let input = dir.file("photo.png", &png_bytes());
        let outcomes = run_batch(
            vec![JpegJob { index: 0, input }],
            ConflictPolicy::AutoRename,
            Some(dir.path.join("missing-folder")),
        );
        assert!(matches!(
            outcomes.as_slice(),
            [(0, ConvertOutcome::Failed { message })] if message.contains("输出目录不存在")
        ));
    }
}
