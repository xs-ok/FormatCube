//! 格式魔方的核心模型。
//!
//! 这个 crate 不依赖 egui，也不做任何 I/O 密集的工作：
//! 它只描述“界面上有哪些分类与目标格式”以及“一个文件属于哪一类”。
//! 以后接入转换引擎时，同样在这里定义与界面无关的任务模型。

mod catalog;
mod files;
mod tools;

pub use catalog::{Category, Stage, TargetEntry, category_targets, find_target, targets};
pub use files::{FileKind, detect_kind, format_label, format_size};
pub use tools::{ToolProbe, probe_ffmpeg, probe_soffice};
