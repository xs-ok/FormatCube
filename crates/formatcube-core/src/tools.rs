//! 探测用户环境里已有的外部程序，不捆绑、不自动安装。

use std::path::PathBuf;

/// 一次外部程序探测的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolProbe {
    /// 找到时的可执行文件路径。
    pub found: Option<PathBuf>,
}

impl ToolProbe {
    pub fn is_found(&self) -> bool {
        self.found.is_some()
    }
}

fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file())
}

/// 在 `PATH` 中查找 FFmpeg。
pub fn probe_ffmpeg() -> ToolProbe {
    ToolProbe {
        found: find_in_path("ffmpeg.exe").or_else(|| find_in_path("ffmpeg")),
    }
}

/// 先在 `PATH` 中查找 LibreOffice，再检查 Windows 的默认安装位置。
pub fn probe_soffice() -> ToolProbe {
    if let Some(path) = find_in_path("soffice.exe").or_else(|| find_in_path("soffice")) {
        return ToolProbe { found: Some(path) };
    }

    let installed = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .map(|base| base.join("LibreOffice").join("program").join("soffice.exe"))
        .find(|candidate| candidate.is_file());

    ToolProbe { found: installed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_executable_is_not_found() {
        assert!(find_in_path("formatcube-definitely-not-a-real-tool.exe").is_none());
    }

    #[test]
    fn probe_reports_path_only_when_found() {
        let probe = probe_ffmpeg();
        if let Some(path) = &probe.found {
            assert!(path.is_file());
        }
    }
}
