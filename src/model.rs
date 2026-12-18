//! 数据模型。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util;

#[derive(Clone, Debug, Serialize)]
pub struct InstalledApp {
    /// 唯一标识: hive|root|key_name
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub display_icon: String,
    pub install_date: String,
    /// KB
    pub estimated_size_kb: u64,
    pub system_component: bool,
    pub is_update: bool,
    pub is_msi: bool,
    pub product_code: Option<String>,
    /// HKLM / HKCU
    pub reg_hive: String,
    /// 完整子键路径（含 WOW6432Node）
    pub reg_path: String,
    pub key_name: String,
}

impl InstalledApp {
    pub fn install_folder_name(&self) -> String {
        let trimmed = self.install_location.trim().trim_matches('"');
        if trimmed.is_empty() {
            return String::new();
        }
        Path::new(trimmed)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    pub fn size_text(&self) -> String {
        if self.estimated_size_kb == 0 {
            "-".to_string()
        } else {
            util::format_size(self.estimated_size_kb * 1024)
        }
    }

    pub fn uninstall_key_full(&self) -> String {
        format!("{}\\{}", self.reg_hive, self.reg_path)
    }

    /// 是否为 Microsoft Store / UWP 应用，返回包家族名（例如 `Microsoft.WindowsCalculator_8wekyb3d8bbwe`）。
    pub fn package_family(&self) -> Option<&str> {
        self.id.strip_prefix("UWP|Store|")
    }

    pub fn is_uwp(&self) -> bool {
        self.package_family().is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Risk::Low => "低风险",
            Risk::Medium => "中风险",
            Risk::High => "高风险",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LeftoverKind {
    Directory,
    File,
    Shortcut,
    RegistryKey,
    RegistryValue,
    Service,
    Task,
}

impl LeftoverKind {
    pub fn label(self) -> &'static str {
        match self {
            LeftoverKind::Directory => "文件夹",
            LeftoverKind::File => "文件",
            LeftoverKind::Shortcut => "快捷方式",
            LeftoverKind::RegistryKey => "注册表项",
            LeftoverKind::RegistryValue => "注册表值",
            LeftoverKind::Service => "服务",
            LeftoverKind::Task => "计划任务",
        }
    }

    pub fn group_order(self) -> u8 {
        match self {
            LeftoverKind::Directory => 0,
            LeftoverKind::File => 1,
            LeftoverKind::Shortcut => 2,
            LeftoverKind::RegistryKey => 3,
            LeftoverKind::RegistryValue => 4,
            LeftoverKind::Service => 5,
            LeftoverKind::Task => 6,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub enum CleanTarget {
    Path(PathBuf),
    RegistryKey { hive: String, path: String },
    RegistryValue { hive: String, path: String, name: String },
    Service { name: String, image_path: String },
    Task { name: String, task_file: Option<PathBuf> },
}

impl CleanTarget {
    pub fn dedupe_key(&self) -> String {
        match self {
            CleanTarget::Path(p) => format!("path|{}", util::norm_path(p)),
            CleanTarget::RegistryKey { hive, path } => {
                format!("regkey|{}|{}", hive.to_uppercase(), path.to_lowercase())
            }
            CleanTarget::RegistryValue { hive, path, name } => format!(
                "regval|{}|{}|{}",
                hive.to_uppercase(),
                path.to_lowercase(),
                name.to_lowercase()
            ),
            CleanTarget::Service { name, .. } => format!("svc|{}", name.to_lowercase()),
            CleanTarget::Task { name, .. } => format!("task|{}", name.to_lowercase()),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Leftover {
    pub kind: LeftoverKind,
    pub target: CleanTarget,
    /// 界面显示的路径/名称
    pub display: String,
    /// 匹配原因或说明
    pub note: String,
    pub size: u64,
    pub risk: Risk,
    pub checked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanMode {
    /// 移入隔离区，可恢复
    Quarantine,
    /// 直接永久删除
    Permanent,
}

#[derive(Clone, Debug, Default)]
pub struct CleanReport {
    pub mode: Option<CleanMode>,
    pub quarantine_dir: Option<PathBuf>,
    pub removed: usize,
    pub failed: Vec<(String, String)>,
    pub pending_reboot: Vec<String>,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct RestoreReport {
    pub restored: usize,
    pub failed: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct QuarantineEntry {
    pub dir: PathBuf,
    pub app_name: String,
    pub created_at: String,
    pub item_count: usize,
    pub bytes: u64,
    pub manifest_ok: bool,
}
