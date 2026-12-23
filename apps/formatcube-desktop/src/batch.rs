//! 批量转换的自动并发数量。

use std::num::NonZeroUsize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkloadKind {
    Image,
    Audio,
}

/// 根据逻辑核心数和当前可用内存，为图片或音频批量任务选择并发数量。
pub(crate) fn recommended_workers(kind: WorkloadKind, job_count: usize) -> usize {
    if job_count == 0 {
        return 0;
    }
    let logical_cores = std::thread::available_parallelism()
        .map(NonZeroUsize::get)
        .unwrap_or(4);
    recommended_workers_for(kind, job_count, logical_cores, available_memory_mb())
}

pub(crate) fn recommended_workers_for(
    kind: WorkloadKind,
    job_count: usize,
    logical_cores: usize,
    available_memory_mb: Option<u64>,
) -> usize {
    if job_count == 0 {
        return 0;
    }
    let cores = logical_cores.max(1);
    let (cpu_cap, hard_cap) = match kind {
        WorkloadKind::Image => (cores.min(4), 4),
        WorkloadKind::Audio => (cores.min(6), 6),
    };
    let memory_cap = match available_memory_mb {
        None => hard_cap,
        Some(mb) if mb < 2_048 => 1,
        Some(mb) if mb < 4_096 => 2,
        Some(mb) if mb < 8_192 => 3,
        Some(mb) if mb < 12_288 => 4,
        Some(_) => hard_cap,
    };
    job_count.min(cpu_cap).min(memory_cap).max(1)
}

#[cfg(target_os = "windows")]
fn available_memory_mb() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then_some(status.ullAvailPhys / 1024 / 1024)
}

#[cfg(not(target_os = "windows"))]
fn available_memory_mb() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_count_uses_cores_memory_and_job_count() {
        assert_eq!(
            recommended_workers_for(WorkloadKind::Image, 10, 8, Some(16_384)),
            4
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Image, 2, 8, Some(16_384)),
            2
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Image, 10, 2, Some(16_384)),
            2
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Image, 10, 8, Some(2_048)),
            2
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Image, 10, 8, Some(1_024)),
            1
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Audio, 10, 8, Some(16_384)),
            6
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Audio, 10, 8, Some(6_000)),
            3
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Audio, 3, 8, Some(16_384)),
            3
        );
        assert_eq!(
            recommended_workers_for(WorkloadKind::Image, 0, 8, Some(16_384)),
            0
        );
    }
}
