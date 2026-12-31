//! “转为 ICO”页面的数据模型与后台任务。

use std::collections::HashSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use formatcube_image::{ConvertError, ICO_SIZES, IcoTarget, encode_ico_targets};

use crate::app::FileItem;
use crate::batch::{WorkloadKind, recommended_workers};
use crate::convert::{ConflictPolicy, commit_output};

/// “转为 ICO”的输出设置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcoOptions {
    /// 0 = 单个 ICO 文件（包含所有尺寸），1 = 每个尺寸单独输出 ICO 文件。
    pub file_mode: usize,
    pub sizes: [bool; ICO_SIZES.len()],
    pub conflict: usize,
    /// 0 = 与源文件同目录，1 = 自定义目录。
    pub output_mode: usize,
}

impl Default for IcoOptions {
    fn default() -> Self {
        Self {
            file_mode: 0,
            sizes: [true; ICO_SIZES.len()],
            conflict: 0,
            output_mode: 0,
        }
    }
}

impl IcoOptions {
    pub fn selected_sizes(&self) -> Vec<u32> {
        ICO_SIZES
            .iter()
            .zip(self.sizes.iter())
            .filter_map(|(size, selected)| selected.then_some(*size))
            .collect()
    }

    pub fn selected_count(&self) -> usize {
        self.sizes.iter().filter(|selected| **selected).count()
    }

    pub fn conflict_policy(&self) -> ConflictPolicy {
        ConflictPolicy::from_index(self.conflict)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum IcoStatus {
    Pending,
    Running,
    Done {
        outputs: Vec<PathBuf>,
        bytes: u64,
        skipped: usize,
    },
    Skipped {
        outputs: Vec<PathBuf>,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct IcoEntry {
    pub file: FileItem,
    pub status: IcoStatus,
}

impl IcoEntry {
    pub fn pending(file: FileItem) -> Self {
        Self {
            file,
            status: IcoStatus::Pending,
        }
    }
}

#[derive(Debug, Clone)]
pub struct IcoJob {
    pub index: usize,
    pub input: PathBuf,
}

#[derive(Debug, Clone)]
pub enum IcoOutcome {
    Done {
        outputs: Vec<PathBuf>,
        bytes: u64,
        skipped: usize,
    },
    Skipped {
        outputs: Vec<PathBuf>,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

#[derive(Debug, Clone)]
pub enum IcoEvent {
    Started { index: usize },
    Finished { index: usize, outcome: IcoOutcome },
    AllDone,
}

#[derive(Debug, Clone)]
struct PlannedIcoOutput {
    final_path: PathBuf,
    temp_path: PathBuf,
    sizes: Vec<u32>,
}

#[derive(Debug, Clone)]
struct PreparedIcoJob {
    index: usize,
    input: PathBuf,
    targets: Vec<PlannedIcoOutput>,
    skipped: Vec<PathBuf>,
}

enum PathChoice {
    Chosen(PathBuf),
    Skipped(PathBuf),
}

/// 并发处理一批 ICO 任务；输出文件在并发开始前统一规划，避免同名冲突。
pub fn spawn_ico_batch(
    ctx: egui::Context,
    jobs: Vec<IcoJob>,
    options: IcoOptions,
    output_dir: Option<PathBuf>,
) -> (Receiver<IcoEvent>, Arc<AtomicBool>) {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);

    thread::spawn(move || {
        let conflict = options.conflict_policy();
        let single_file = options.file_mode == 0;
        let sizes = options.selected_sizes();
        let mut reserved = HashSet::new();
        let mut ready = Vec::new();

        for job in &jobs {
            if worker_cancel.load(Ordering::Relaxed) {
                let _ = sender.send(IcoEvent::Finished {
                    index: job.index,
                    outcome: IcoOutcome::Cancelled,
                });
                continue;
            }
            match plan_ico_job(
                &job.input,
                job.index,
                single_file,
                &sizes,
                conflict,
                output_dir.as_deref(),
                &mut reserved,
            ) {
                Ok(plan) if plan.targets.is_empty() => {
                    let _ = sender.send(IcoEvent::Started { index: job.index });
                    let _ = sender.send(IcoEvent::Finished {
                        index: job.index,
                        outcome: IcoOutcome::Skipped {
                            outputs: plan.skipped,
                        },
                    });
                    ctx.request_repaint();
                }
                Ok(plan) => ready.push(plan),
                Err(message) => {
                    let _ = sender.send(IcoEvent::Started { index: job.index });
                    let _ = sender.send(IcoEvent::Finished {
                        index: job.index,
                        outcome: IcoOutcome::Failed { message },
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
                    scope.spawn(move || {
                        loop {
                            let next_index = next.fetch_add(1, Ordering::Relaxed);
                            if next_index >= ready.len() {
                                break;
                            }
                            let plan = &ready[next_index];
                            if worker_cancel.load(Ordering::Relaxed) {
                                let _ = sender.send(IcoEvent::Finished {
                                    index: plan.index,
                                    outcome: IcoOutcome::Cancelled,
                                });
                                ctx.request_repaint();
                                continue;
                            }
                            let _ = sender.send(IcoEvent::Started { index: plan.index });
                            ctx.request_repaint();
                            let outcome = run_planned_job(plan, conflict, worker_cancel);
                            let _ = sender.send(IcoEvent::Finished {
                                index: plan.index,
                                outcome,
                            });
                            ctx.request_repaint();
                        }
                    });
                }
            });
        }

        let _ = sender.send(IcoEvent::AllDone);
        ctx.request_repaint();
    });

    (receiver, cancel)
}

fn plan_ico_job(
    input: &Path,
    job_index: usize,
    single_file: bool,
    sizes: &[u32],
    conflict: ConflictPolicy,
    output_dir: Option<&Path>,
    reserved: &mut HashSet<String>,
) -> Result<PreparedIcoJob, String> {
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
        .ok_or_else(|| "无法从文件名推导输出文件名".to_owned())?
        .to_owned();

    let mut selected = sizes.to_vec();
    selected.sort_unstable_by(|left, right| right.cmp(left));
    selected.dedup();
    if selected.is_empty() {
        return Err("至少选择一个输出尺寸".to_owned());
    }
    // 在 ICO 引擎处也会再次校验，这里提前给出面向界面的错误。
    for size in &selected {
        if !ICO_SIZES.contains(size) {
            return Err(format!("不支持的 ICO 尺寸：{size}×{size}"));
        }
    }

    let mut targets = Vec::new();
    let mut skipped = Vec::new();
    if single_file {
        match plan_one_path(&directory, &stem, None, conflict, reserved)? {
            PathChoice::Chosen(final_path) => targets.push(PlannedIcoOutput {
                final_path,
                temp_path: temp_path(&directory, job_index, 0),
                sizes: selected,
            }),
            PathChoice::Skipped(existing) => skipped.push(existing),
        }
    } else {
        for size in selected {
            match plan_one_path(&directory, &stem, Some(size), conflict, reserved)? {
                PathChoice::Chosen(final_path) => {
                    let target_index = targets.len();
                    targets.push(PlannedIcoOutput {
                        final_path,
                        temp_path: temp_path(&directory, job_index, target_index),
                        sizes: vec![size],
                    });
                }
                PathChoice::Skipped(existing) => skipped.push(existing),
            }
        }
    }
    Ok(PreparedIcoJob {
        index: job_index,
        input: input.to_path_buf(),
        targets,
        skipped,
    })
}

fn plan_one_path(
    directory: &Path,
    stem: &str,
    size: Option<u32>,
    conflict: ConflictPolicy,
    reserved: &mut HashSet<String>,
) -> Result<PathChoice, String> {
    let base = base_path(directory, stem, size);
    let unavailable = base.exists() || reserved.contains(&reservation_key(&base));
    let chosen = match conflict {
        ConflictPolicy::AutoRename => {
            if unavailable {
                next_available_path(directory, stem, size, reserved)?
            } else {
                base
            }
        }
        ConflictPolicy::Skip => {
            if unavailable {
                return Ok(PathChoice::Skipped(base));
            }
            base
        }
        ConflictPolicy::Overwrite => {
            if reserved.contains(&reservation_key(&base)) {
                next_available_path(directory, stem, size, reserved)?
            } else {
                base
            }
        }
    };
    reserved.insert(reservation_key(&chosen));
    Ok(PathChoice::Chosen(chosen))
}

fn base_path(directory: &Path, stem: &str, size: Option<u32>) -> PathBuf {
    match size {
        Some(size) => directory.join(format!("{stem}-{size}x{size}.ico")),
        None => directory.join(format!("{stem}.ico")),
    }
}

fn next_available_path(
    directory: &Path,
    stem: &str,
    size: Option<u32>,
    reserved: &HashSet<String>,
) -> Result<PathBuf, String> {
    let stem = match size {
        Some(size) => format!("{stem}-{size}x{size}"),
        None => stem.to_owned(),
    };
    let mut number = 1u32;
    loop {
        let candidate = directory.join(format!("{stem}_{number}.ico"));
        if !candidate.exists() && !reserved.contains(&reservation_key(&candidate)) {
            return Ok(candidate);
        }
        number += 1;
        if number > 100_000 {
            return Err("同名文件过多，无法生成新的输出文件名".to_owned());
        }
    }
}

fn reservation_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn temp_path(directory: &Path, job_index: usize, target_index: usize) -> PathBuf {
    directory.join(format!(
        ".formatcube-{}-{}-{}.ico.part",
        std::process::id(),
        job_index,
        target_index
    ))
}

fn run_planned_job(plan: &PreparedIcoJob, conflict: ConflictPolicy, cancel: &AtomicBool) -> IcoOutcome {
    if cancel.load(Ordering::Relaxed) {
        return IcoOutcome::Cancelled;
    }
    let targets: Vec<IcoTarget<'_>> = plan
        .targets
        .iter()
        .map(|target| IcoTarget {
            path: &target.temp_path,
            sizes: &target.sizes,
        })
        .collect();
    let result = catch_unwind(AssertUnwindSafe(|| {
        encode_ico_targets(&plan.input, &targets, cancel)
    }));

    match result {
        Ok(Ok(info)) => {
            if cancel.load(Ordering::Relaxed) {
                remove_temp_files(plan);
                return IcoOutcome::Cancelled;
            }
            for target in &plan.targets {
                if let Err(message) = commit_output(&target.temp_path, &target.final_path, conflict) {
                    remove_temp_files(plan);
                    return IcoOutcome::Failed { message };
                }
            }
            IcoOutcome::Done {
                outputs: plan
                    .targets
                    .iter()
                    .map(|target| target.final_path.clone())
                    .collect(),
                bytes: info.bytes,
                skipped: plan.skipped.len(),
            }
        }
        Ok(Err(ConvertError::Cancelled)) => {
            remove_temp_files(plan);
            IcoOutcome::Cancelled
        }
        Ok(Err(error)) => {
            remove_temp_files(plan);
            IcoOutcome::Failed {
                message: error.to_string(),
            }
        }
        Err(_) => {
            remove_temp_files(plan);
            IcoOutcome::Failed {
                message: "转换时发生内部错误（已捕获异常）".to_owned(),
            }
        }
    }
}

fn remove_temp_files(plan: &PreparedIcoJob) {
    for target in &plan.targets {
        let _ = fs::remove_file(&target.temp_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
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
                std::env::temp_dir().join(format!("formatcube-ico-worker-test-{}-{id}", std::process::id()));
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
    fn planning_reserves_single_and_per_size_paths() {
        let dir = TempDir::new();
        let first = dir.path.join("icon.png");
        let second = dir.path.join("ICON.jpeg");
        fs::write(&first, b"x").unwrap();
        fs::write(&second, b"x").unwrap();
        let sizes = [32, 16];
        let mut reserved = HashSet::new();
        let first_plan = plan_ico_job(
            &first,
            0,
            true,
            &sizes,
            ConflictPolicy::AutoRename,
            None,
            &mut reserved,
        )
        .unwrap();
        assert_eq!(first_plan.targets[0].final_path.file_name().unwrap(), "icon.ico");
        let second_plan = plan_ico_job(
            &second,
            1,
            true,
            &sizes,
            ConflictPolicy::AutoRename,
            None,
            &mut reserved,
        )
        .unwrap();
        assert_eq!(
            second_plan.targets[0].final_path.file_name().unwrap(),
            "ICON_1.ico"
        );

        let mut per_size_reserved = HashSet::new();
        let per_size = plan_ico_job(
            &first,
            2,
            false,
            &sizes,
            ConflictPolicy::AutoRename,
            None,
            &mut per_size_reserved,
        )
        .unwrap();
        let names: Vec<_> = per_size
            .targets
            .iter()
            .map(|target| target.final_path.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["icon-32x32.ico", "icon-16x16.ico"]);
        assert_ne!(per_size.targets[0].temp_path, per_size.targets[1].temp_path);
    }

    #[test]
    fn default_sizes_select_all_sizes() {
        assert_eq!(IcoOptions::default().selected_sizes(), ICO_SIZES.to_vec());
    }

    #[test]
    fn real_batch_outputs_single_and_per_size_ico_files() {
        let dir = TempDir::new();
        let input = dir.path.join("shape.png");
        RgbaImage::from_pixel(40, 20, Rgba([20, 120, 220, 255]))
            .save(&input)
            .unwrap();

        let mut options = IcoOptions::default();
        options.sizes = [false; ICO_SIZES.len()];
        options.sizes[10] = true; // 32
        options.sizes[12] = true; // 16
        let (receiver, _cancel) = spawn_ico_batch(
            egui::Context::default(),
            vec![IcoJob {
                index: 0,
                input: input.clone(),
            }],
            options.clone(),
            None,
        );
        let outcome = loop {
            match receiver.recv_timeout(Duration::from_secs(20)).unwrap() {
                IcoEvent::Finished { outcome, .. } => break outcome,
                IcoEvent::Started { .. } => {}
                IcoEvent::AllDone => panic!("没有收到完成事件"),
            }
        };
        let IcoOutcome::Done { outputs, .. } = outcome else {
            panic!("转换失败：{outcome:?}");
        };
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].file_name().unwrap(), "shape.ico");

        let mut split_options = options;
        split_options.file_mode = 1;
        let second_input = dir.path.join("second.png");
        fs::copy(&input, &second_input).unwrap();
        let (receiver, _cancel) = spawn_ico_batch(
            egui::Context::default(),
            vec![IcoJob {
                index: 0,
                input: second_input,
            }],
            split_options,
            None,
        );
        let outcome = loop {
            match receiver.recv_timeout(Duration::from_secs(20)).unwrap() {
                IcoEvent::Finished { outcome, .. } => break outcome,
                IcoEvent::Started { .. } => {}
                IcoEvent::AllDone => panic!("没有收到完成事件"),
            }
        };
        let IcoOutcome::Done { outputs, .. } = outcome else {
            panic!("转换失败：{outcome:?}");
        };
        assert_eq!(outputs.len(), 2);
        assert!(outputs[0].is_file());
        assert!(outputs[1].is_file());
        assert!(outputs.iter().all(|path| path.extension().unwrap() == "ico"));
    }
}
