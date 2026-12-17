//! 隔离区：清单读写、列表、恢复、彻底删除。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{QuarantineEntry, RestoreReport};
use crate::{reg, util};

pub const MANIFEST_NAME: &str = "manifest.json";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Manifest {
    pub version: u32,
    pub created_at: String,
    pub app_name: String,
    pub app_id: String,
    pub items: Vec<ManifestItem>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ManifestItem {
    /// "file" | "registry_key" | "registry_value" | "service" | "task"
    pub kind: String,
    /// 原始路径 / 注册表完整路径 / 服务名 / 任务名
    pub original: String,
    /// 相对隔离目录的备份路径
    pub stored: Option<String>,
    pub size: u64,
    pub note: String,
    #[serde(default)]
    pub reg_value: Option<RegValueBackup>,
    #[serde(default)]
    pub task_file: Option<String>,
    #[serde(default)]
    pub service_image: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RegValueBackup {
    pub hive: String,
    pub path: String,
    pub name: String,
    pub vtype: u32,
    pub bytes: Vec<u8>,
}

pub fn save_manifest(dir: &Path, manifest: &Manifest) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建隔离目录失败: {e}"))?;
    let path = dir.join(MANIFEST_NAME);
    let json = serde_json::to_string_pretty(manifest).map_err(|e| format!("序列化清单失败: {e}"))?;
    std::fs::write(&path, json).map_err(|e| format!("写入清单失败: {e}"))
}

pub fn load_manifest(dir: &Path) -> Option<Manifest> {
    let data = std::fs::read_to_string(dir.join(MANIFEST_NAME)).ok()?;
    serde_json::from_str::<Manifest>(&data).ok()
}

pub fn list_entries() -> Vec<QuarantineEntry> {
    let root = util::quarantine_root();
    let Ok(rd) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        match load_manifest(&dir) {
            Some(m) => {
                let bytes = m.items.iter().map(|i| i.size).sum();
                out.push(QuarantineEntry {
                    dir,
                    app_name: m.app_name,
                    created_at: m.created_at,
                    item_count: m.items.len(),
                    bytes,
                    manifest_ok: true,
                });
            }
            None => {
                let bytes = util::dir_size(&dir);
                out.push(QuarantineEntry {
                    dir,
                    app_name: "(清单缺失)".to_string(),
                    created_at: String::new(),
                    item_count: 0,
                    bytes,
                    manifest_ok: false,
                });
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.dir.cmp(&a.dir)));
    out
}

pub fn restore(dir: &Path) -> RestoreReport {
    let mut report = RestoreReport::default();
    let Some(manifest) = load_manifest(dir) else {
        report.failed.push((
            dir.display().to_string(),
            "隔离清单损坏或缺失，无法自动还原".to_string(),
        ));
        return report;
    };

    for item in &manifest.items {
        let res: Result<(), String> = match item.kind.as_str() {
            "file" => restore_path(dir, item),
            "registry_key" => {
                let file = dir.join(item.stored.clone().unwrap_or_default());
                reg::import_file(&file)
            }
            "registry_value" => restore_reg_value(item),
            "service" => {
                let file = dir.join(item.stored.clone().unwrap_or_default());
                reg::import_file(&file)
            }
            "task" => restore_task(dir, item),
            other => Err(format!("未知的备份类型: {other}")),
        };
        match res {
            Ok(()) => report.restored += 1,
            Err(e) => report.failed.push((item.original.clone(), e)),
        }
    }

    // 全部还原成功后移除隔离条目
    if report.failed.is_empty() {
        let _ = std::fs::remove_dir_all(dir);
    }
    report
}

fn restore_path(dir: &Path, item: &ManifestItem) -> Result<(), String> {
    let rel = item.stored.as_deref().ok_or_else(|| "清单缺少备份路径".to_string())?;
    let src = dir.join(rel);
    if !src.exists() {
        return Err("隔离区中找不到备份文件".to_string());
    }
    let dst = PathBuf::from(&item.original);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目标父目录失败: {e}"))?;
    }
    if src.is_dir() {
        if dst.exists() && dst.is_dir() {
            util::copy_dir_all(&src, &dst)?;
            std::fs::remove_dir_all(&src).map_err(|e| format!("清理隔离备份失败: {e}"))?;
        } else {
            if dst.exists() {
                if dst.is_dir() {
                    let _ = std::fs::remove_dir_all(&dst);
                } else {
                    let _ = std::fs::remove_file(&dst);
                }
            }
            match std::fs::rename(&src, &dst) {
                Ok(()) => {}
                Err(_) => {
                    util::copy_dir_all(&src, &dst)?;
                    std::fs::remove_dir_all(&src).map_err(|e| format!("清理隔离备份失败: {e}"))?;
                }
            }
        }
    } else {
        if dst.is_dir() {
            let _ = std::fs::remove_dir_all(&dst);
        }
        match std::fs::rename(&src, &dst) {
            Ok(()) => {}
            Err(_) => {
                std::fs::copy(&src, &dst).map_err(|e| format!("复制回原位置失败: {e}"))?;
                std::fs::remove_file(&src).map_err(|e| format!("清理隔离备份失败: {e}"))?;
            }
        }
    }
    Ok(())
}

fn restore_reg_value(item: &ManifestItem) -> Result<(), String> {
    let rv = item
        .reg_value
        .as_ref()
        .ok_or_else(|| "清单缺少注册表值备份".to_string())?;
    reg::write_raw(&rv.hive, &rv.path, &rv.name, rv.vtype, &rv.bytes)
}

fn restore_task(dir: &Path, item: &ManifestItem) -> Result<(), String> {
    let rel = item.stored.as_deref().ok_or_else(|| "清单缺少任务备份".to_string())?;
    let xml = dir.join(rel);
    if !xml.exists() {
        return Err("隔离区缺少任务备份 XML".to_string());
    }
    let xml_s = xml.to_string_lossy().to_string();
    let out = util::run_hidden(
        "schtasks.exe",
        &["/create", "/tn", &item.original, "/xml", &xml_s, "/f"],
    )?;
    if out.status.success() {
        return Ok(());
    }
    // 退路：把 XML 文件放回系统任务目录
    if let Some(tf) = &item.task_file {
        let tfp = Path::new(tf);
        if let Some(parent) = tfp.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::copy(&xml, tfp).map_err(|e| {
            format!(
                "schtasks 还原失败（{}），且复制任务文件失败: {e}",
                String::from_utf8_lossy(&out.stderr).trim()
            )
        })?;
        return Ok(());
    }
    Err(format!(
        "schtasks 还原失败: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

pub fn purge(dir: &Path) -> Result<(), String> {
    // 安全限制：只允许删除隔离区根目录下的子目录
    let root = util::norm_path(&util::quarantine_root());
    let d = util::norm_path(dir);
    if !d.starts_with(&(root.clone() + "\\")) {
        return Err("拒绝删除隔离区之外的目录".to_string());
    }
    std::fs::remove_dir_all(dir).map_err(|e| format!("删除隔离备份失败: {e}"))
}
