//! 残留清理：隔离（可恢复）或永久删除。

use std::path::{Path, PathBuf};

use crate::model::*;
use crate::quarantine::{self, Manifest, ManifestItem, RegValueBackup};
use crate::{log, reg, util, winutil};

struct Outcome {
    pending_reboot: bool,
    skipped: bool,
}

impl Outcome {
    fn ok() -> Self {
        Self {
            pending_reboot: false,
            skipped: false,
        }
    }
    fn skipped() -> Self {
        Self {
            pending_reboot: false,
            skipped: true,
        }
    }
}

fn next_index(counter: &mut usize) -> usize {
    *counter += 1;
    *counter
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".to_string())
}

pub fn clean(app: &InstalledApp, items: &[Leftover], mode: CleanMode) -> CleanReport {
    let mut report = CleanReport {
        mode: Some(mode),
        ..Default::default()
    };
    let qdir: Option<PathBuf> = match mode {
        CleanMode::Quarantine => Some(util::quarantine_root().join(format!(
            "{}_{}",
            util::timestamp_string(),
            util::sanitize_filename(&app.name)
        ))),
        CleanMode::Permanent => None,
    };

    let selected: Vec<&Leftover> = items.iter().filter(|i| i.checked).collect();
    log::write(&format!(
        "开始清理 [{}] 模式={:?} 共 {} 项",
        app.name,
        mode,
        selected.len()
    ));

    let mut manifest_items: Vec<ManifestItem> = Vec::new();
    let mut counter = 0usize;

    for item in selected {
        let result = match mode {
            CleanMode::Quarantine => clean_one_quarantine(
                item,
                qdir.as_ref().expect("quarantine dir"),
                &mut counter,
                &mut manifest_items,
            ),
            CleanMode::Permanent => clean_one_permanent(item),
        };
        match result {
            Ok(outcome) => {
                if !outcome.skipped {
                    report.removed += 1;
                    if matches!(
                        item.kind,
                        LeftoverKind::Directory | LeftoverKind::File | LeftoverKind::Shortcut
                    ) {
                        report.bytes += item.size;
                    }
                    if outcome.pending_reboot {
                        report.pending_reboot.push(item.display.clone());
                    }
                }
            }
            Err(e) => {
                log::write(&format!("清理失败: {} -> {e}", item.display));
                report.failed.push((item.display.clone(), e));
            }
        }
    }

    if let Some(dir) = &qdir {
        if !manifest_items.is_empty() {
            let manifest = Manifest {
                version: 1,
                created_at: util::now_string(),
                app_name: app.name.clone(),
                app_id: app.id.clone(),
                items: manifest_items,
            };
            match quarantine::save_manifest(dir, &manifest) {
                Ok(()) => report.quarantine_dir = Some(dir.clone()),
                Err(e) => {
                    log::write(&format!("写入隔离清单失败: {e}"));
                    report
                        .failed
                        .push((dir.display().to_string(), format!("写入隔离清单失败: {e}")));
                }
            }
        } else {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    log::write(&format!(
        "清理结束 [{}]: 成功 {} 项，跳过已在清理过程中消失的项，失败 {} 项，待重启 {} 项",
        app.name,
        report.removed,
        report.failed.len(),
        report.pending_reboot.len()
    ));
    report
}

// ---------------------------------------------------------------------------
// 隔离模式
// ---------------------------------------------------------------------------

fn clean_one_quarantine(
    item: &Leftover,
    qdir: &Path,
    counter: &mut usize,
    out_items: &mut Vec<ManifestItem>,
) -> Result<Outcome, String> {
    match &item.target {
        CleanTarget::Path(p) => {
            if util::is_protected_path(p) {
                return Err("受保护的系统路径，已拒绝删除".to_string());
            }
            if !p.exists() {
                return Ok(Outcome::skipped());
            }
            let idx = next_index(counter);
            let stored_rel = format!("files/{idx:04}_{}", util::sanitize_filename(&file_name_of(p)));
            let dst = qdir.join(&stored_rel);
            let pending = move_into_quarantine(p, &dst)?;
            out_items.push(ManifestItem {
                kind: "file".to_string(),
                original: p.display().to_string(),
                stored: Some(stored_rel),
                size: item.size,
                note: item.note.clone(),
                reg_value: None,
                task_file: None,
                service_image: None,
            });
            Ok(Outcome {
                pending_reboot: pending,
                skipped: false,
            })
        }

        CleanTarget::RegistryKey { hive, path } => {
            if util::is_protected_registry(hive, path) {
                return Err("受保护的注册表关键位置，已拒绝删除".to_string());
            }
            if !reg::key_exists(hive, path) {
                return Ok(Outcome::skipped());
            }
            let idx = next_index(counter);
            let stored_rel = format!("registry/{idx:04}.reg");
            let file = qdir.join(&stored_rel);
            reg::export_key(hive, path, &file)?;
            let meta = std::fs::metadata(&file).map_err(|e| format!("导出文件不可读: {e}"))?;
            if meta.len() < 16 {
                return Err("导出的注册表备份为空，已中止删除".to_string());
            }
            reg::delete_tree(hive, path)?;
            out_items.push(ManifestItem {
                kind: "registry_key".to_string(),
                original: reg::full_display(hive, path),
                stored: Some(stored_rel),
                size: 0,
                note: item.note.clone(),
                reg_value: None,
                task_file: None,
                service_image: None,
            });
            Ok(Outcome::ok())
        }

        CleanTarget::RegistryValue { hive, path, name } => {
            let Some(raw) = reg::read_raw(hive, path, name) else {
                return Ok(Outcome::skipped());
            };
            let backup = RegValueBackup {
                hive: hive.clone(),
                path: path.clone(),
                name: name.clone(),
                vtype: reg::vtype_to_u32(&raw.vtype),
                bytes: raw.bytes.to_vec(),
            };
            reg::delete_value(hive, path, name)?;
            out_items.push(ManifestItem {
                kind: "registry_value".to_string(),
                original: format!("{} -> {}", reg::full_display(hive, path), name),
                stored: None,
                size: 0,
                note: item.note.clone(),
                reg_value: Some(backup),
                task_file: None,
                service_image: None,
            });
            Ok(Outcome::ok())
        }

        CleanTarget::Service { name, image_path } => {
            if !service_exists(name) {
                return Ok(Outcome::skipped());
            }
            let idx = next_index(counter);
            let stored_rel = format!("registry/service_{idx:04}.reg");
            let file = qdir.join(&stored_rel);
            reg::export_key(
                "HKLM",
                &format!("SYSTEM\\CurrentControlSet\\Services\\{name}"),
                &file,
            )?;
            let _ = util::run_hidden("sc.exe", &["stop", name]);
            let out = util::run_hidden("sc.exe", &["delete", name])?;
            if !out.status.success() {
                // 退路：直接删除服务注册表键
                reg::delete_tree(
                    "HKLM",
                    &format!("SYSTEM\\CurrentControlSet\\Services\\{name}"),
                )?;
            }
            let pending = service_exists(name);
            out_items.push(ManifestItem {
                kind: "service".to_string(),
                original: name.clone(),
                stored: Some(stored_rel),
                size: 0,
                note: item.note.clone(),
                reg_value: None,
                task_file: None,
                service_image: Some(image_path.clone()),
            });
            Ok(Outcome {
                pending_reboot: pending,
                skipped: false,
            })
        }

        CleanTarget::Task { name, task_file } => {
            let idx = next_index(counter);
            let stored_rel = format!("tasks/{idx:04}.xml");
            let dst = qdir.join(&stored_rel);
            let Some(tf) = task_file else {
                return Err("缺少计划任务文件位置，无法备份".to_string());
            };
            if !tf.exists() {
                return Ok(Outcome::skipped());
            }
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建任务备份目录失败: {e}"))?;
            }
            std::fs::copy(tf, &dst).map_err(|e| format!("备份任务 XML 失败: {e}"))?;
            delete_task(name, Some(tf))?;
            out_items.push(ManifestItem {
                kind: "task".to_string(),
                original: name.clone(),
                stored: Some(stored_rel),
                size: 0,
                note: item.note.clone(),
                reg_value: None,
                task_file: Some(tf.display().to_string()),
                service_image: None,
            });
            Ok(Outcome::ok())
        }
    }
}

// ---------------------------------------------------------------------------
// 永久删除模式
// ---------------------------------------------------------------------------

fn clean_one_permanent(item: &Leftover) -> Result<Outcome, String> {
    match &item.target {
        CleanTarget::Path(p) => {
            if util::is_protected_path(p) {
                return Err("受保护的系统路径，已拒绝删除".to_string());
            }
            let Ok(meta) = std::fs::symlink_metadata(p) else {
                return Ok(Outcome::skipped());
            };
            let is_dir = meta.is_dir();
            let del = if is_dir {
                std::fs::remove_dir_all(p)
            } else {
                std::fs::remove_file(p)
            };
            match del {
                Ok(()) => Ok(Outcome::ok()),
                Err(e) => {
                    let scheduled = if is_dir {
                        schedule_delete_tree(p)
                    } else if winutil::move_on_reboot(p) {
                        1
                    } else {
                        0
                    };
                    if scheduled > 0 {
                        Ok(Outcome {
                            pending_reboot: true,
                            skipped: false,
                        })
                    } else {
                        Err(format!("删除失败: {e}"))
                    }
                }
            }
        }

        CleanTarget::RegistryKey { hive, path } => {
            if util::is_protected_registry(hive, path) {
                return Err("受保护的注册表关键位置，已拒绝删除".to_string());
            }
            if !reg::key_exists(hive, path) {
                return Ok(Outcome::skipped());
            }
            reg::delete_tree(hive, path)?;
            Ok(Outcome::ok())
        }

        CleanTarget::RegistryValue { hive, path, name } => {
            if reg::read_raw(hive, path, name).is_none() {
                return Ok(Outcome::skipped());
            }
            reg::delete_value(hive, path, name)?;
            Ok(Outcome::ok())
        }

        CleanTarget::Service { name, .. } => {
            if !service_exists(name) {
                return Ok(Outcome::skipped());
            }
            let _ = util::run_hidden("sc.exe", &["stop", name]);
            let out = util::run_hidden("sc.exe", &["delete", name])?;
            if !out.status.success() {
                reg::delete_tree(
                    "HKLM",
                    &format!("SYSTEM\\CurrentControlSet\\Services\\{name}"),
                )?;
            }
            let pending = service_exists(name);
            Ok(Outcome {
                pending_reboot: pending,
                skipped: false,
            })
        }

        CleanTarget::Task { name, task_file } => {
            if !task_file.as_ref().map(|p| p.exists()).unwrap_or(false) {
                // 文件不在也尝试让 schtasks 删除一次，确认是否真的不存在
                let out = util::run_hidden("schtasks.exe", &["/query", "/tn", name]);
                if out.map(|o| !o.status.success()).unwrap_or(true) {
                    return Ok(Outcome::skipped());
                }
            }
            delete_task(name, task_file.as_deref())?;
            Ok(Outcome::ok())
        }
    }
}

// ---------------------------------------------------------------------------
// 公共辅助
// ---------------------------------------------------------------------------

fn service_exists(name: &str) -> bool {
    reg::key_exists("HKLM", &format!("SYSTEM\\CurrentControlSet\\Services\\{name}"))
}

fn delete_task(name: &str, task_file: Option<&Path>) -> Result<(), String> {
    let out = util::run_hidden("schtasks.exe", &["/delete", "/tn", name, "/f"])?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if let Some(tf) = task_file {
        if tf.exists() {
            std::fs::remove_file(tf).map_err(|e| {
                format!("schtasks 删除任务失败（{stderr}），且删除任务文件失败: {e}")
            })?;
            return Ok(());
        }
    }
    Err(format!("schtasks 删除任务失败: {stderr}"))
}

/// 把文件/目录移入隔离区。返回 true 表示原位置有内容被安排到重启后删除。
fn move_into_quarantine(src: &Path, dst: &Path) -> Result<bool, String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建隔离目录失败: {e}"))?;
    }
    if std::fs::rename(src, dst).is_ok() {
        return Ok(false);
    }
    // 跨卷或文件被占用：先复制，再删除原位置
    let is_dir = src.is_dir();
    if is_dir {
        util::copy_dir_all(src, dst).map_err(|e| format!("复制目录到隔离区失败: {e}"))?;
        match std::fs::remove_dir_all(src) {
            Ok(()) => Ok(false),
            Err(e) => {
                let scheduled = schedule_delete_tree(src);
                if scheduled > 0 {
                    Ok(true)
                } else {
                    Err(format!("已备份到隔离区，但删除原目录失败: {e}"))
                }
            }
        }
    } else {
        std::fs::copy(src, dst).map_err(|e| format!("复制文件到隔离区失败: {e}"))?;
        match std::fs::remove_file(src) {
            Ok(()) => Ok(false),
            Err(_) => {
                if winutil::move_on_reboot(src) {
                    Ok(true)
                } else {
                    Err("已备份到隔离区，但删除原文件失败（可能被占用）".to_string())
                }
            }
        }
    }
}

/// 使用 MoveFileExW 把目录树中的文件和目录安排到重启后删除，返回成功安排的数量。
fn schedule_delete_tree(dir: &Path) -> usize {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .contents_first(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_dir() {
            dirs.push(entry.path().to_path_buf());
        } else {
            files.push(entry.path().to_path_buf());
        }
    }
    let mut count = 0usize;
    for f in &files {
        if winutil::move_on_reboot(f) {
            count += 1;
        }
    }
    // 目录只有在为空时才能被延迟删除；非空目录安排在文件之后（部分会在重启早期失败，属正常）
    for d in dirs.iter().rev() {
        if winutil::move_on_reboot(d) {
            count += 1;
        }
    }
    count
}
