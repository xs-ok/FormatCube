//! 外部程序手动路径的持久化。

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ToolOverrides {
    pub ffmpeg: Option<PathBuf>,
    pub soffice: Option<PathBuf>,
}

impl ToolOverrides {
    pub(crate) fn load() -> Self {
        Self::config_path()
            .and_then(|path| Self::load_from(&path).ok())
            .unwrap_or_default()
    }

    fn config_path() -> Option<PathBuf> {
        if cfg!(feature = "portable") {
            return std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("tools.ini")));
        }
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))?;
        Some(base.join("FormatCube").join("tools.ini"))
    }

    fn load_from(path: &Path) -> std::io::Result<Self> {
        let text = fs::read_to_string(path)?;
        Ok(Self::parse(&text))
    }

    fn parse(text: &str) -> Self {
        let mut overrides = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match key.trim().to_ascii_lowercase().as_str() {
                "ffmpeg" => overrides.ffmpeg = Some(PathBuf::from(value)),
                "soffice" => overrides.soffice = Some(PathBuf::from(value)),
                _ => {}
            }
        }
        overrides
    }

    fn serialize(&self) -> String {
        let mut lines = Vec::new();
        if let Some(path) = &self.ffmpeg {
            lines.push(format!("ffmpeg={}", path.display()));
        }
        if let Some(path) = &self.soffice {
            lines.push(format!("soffice={}", path.display()));
        }
        if lines.is_empty() {
            String::new()
        } else {
            format!("{}\n", lines.join("\n"))
        }
    }

    pub(crate) fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path().ok_or_else(|| std::io::Error::other("无法确定配置目录"))?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, self.serialize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn overrides_round_trip_through_text_and_file() {
        let overrides = ToolOverrides {
            ffmpeg: Some(PathBuf::from(r"D:\Tools\ffmpeg\bin\ffmpeg.exe")),
            soffice: Some(PathBuf::from(r"C:\Program Files\LibreOffice\program\soffice.exe")),
        };
        assert_eq!(ToolOverrides::parse(&overrides.serialize()), overrides);

        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "formatcube-tools-test-{}-{stamp}.ini",
            std::process::id()
        ));
        overrides.save_to(&path).unwrap();
        assert_eq!(ToolOverrides::load_from(&path).unwrap(), overrides);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn blank_unknown_and_malformed_lines_are_ignored() {
        let parsed =
            ToolOverrides::parse("# comment\n\nunknown=value\nffmpeg = C:\\tools\\ffmpeg.exe\nsoffice=\n");
        assert_eq!(parsed.ffmpeg, Some(PathBuf::from(r"C:\tools\ffmpeg.exe")));
        assert_eq!(parsed.soffice, None);
    }

    #[test]
    fn config_path_follows_the_build_flavor() {
        let Some(path) = ToolOverrides::config_path() else {
            return;
        };
        assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("tools.ini"));
        if cfg!(feature = "portable") {
            let exe = std::env::current_exe().unwrap();
            assert_eq!(path, exe.parent().unwrap().join("tools.ini"));
        } else {
            assert!(path.ends_with(Path::new("FormatCube").join("tools.ini")));
        }
    }
}
