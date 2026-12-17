//! 文件系统残留扫描：目录、文件、快捷方式。

use std::path::{Path, PathBuf};

use crate::model::{CleanTarget, InstalledApp, Leftover, LeftoverKind, Risk};
use crate::util;

use super::Matcher;

fn is_shortcut_file(name: &str) -> bool {
    let l = name.to_lowercase();
    l.ends_with(".lnk") || l.ends_with(".url")
}

fn add_path_item(
    items: &mut Vec<Leftover>,
    path: &Path,
    checked: bool,
    risk: Risk,
    note: &str,
) -> bool {
    if util::is_protected_path(path) {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    let is_dir = meta.is_dir();
    let size = if is_dir {
        util::dir_size(path)
    } else {
        meta.len()
    };
    let kind = if is_dir {
        LeftoverKind::Directory
    } else if path
        .file_name()
        .map(|n| is_shortcut_file(&n.to_string_lossy()))
        .unwrap_or(false)
    {
        LeftoverKind::Shortcut
    } else {
        LeftoverKind::File
    };
    items.push(Leftover {
        kind,
        target: CleanTarget::Path(path.to_path_buf()),
        display: path.display().to_string(),
        note: note.to_string(),
        size,
        risk,
        checked,
    });
    true
}

pub fn scan(app: &InstalledApp, m: &Matcher, items: &mut Vec<Leftover>, notes: &mut Vec<String>) {
    // 1. 安装目录
    let loc = app.install_location.trim().trim_matches('"').trim();
    if !loc.is_empty() {
        let p = PathBuf::from(loc);
        if p.exists() {
            add_path_item(items, &p, true, Risk::Low, "安装目录（卸载程序未删除）");
        }
    }

    // 2. 常见程序/数据目录
    let mut bases: Vec<(PathBuf, bool, bool)> = Vec::new(); // (目录, 允许厂商子目录, 允许宽松匹配)
    for d in util::program_files_dirs() {
        bases.push((d, true, true));
    }
    bases.push((util::program_data_dir(), true, true));
    bases.push((util::local_app_data(), true, true));
    bases.push((util::roaming_app_data(), true, true));
    bases.push((util::local_app_data().join("Programs"), false, true));
    for d in util::document_dirs() {
        bases.push((d, false, false));
    }
    bases.push((util::public_dir(), false, false));
    bases.push((util::user_profile(), false, false));

    for (base, vendor, loose) in &bases {
        scan_base(base, *vendor, *loose, m, items);
    }

    // 3. 开始菜单
    for root in util::start_menu_dirs() {
        scan_start_menu(&root, m, items);
    }

    // 4. 桌面 / 公共桌面快捷方式
    scan_shortcut_dirs(&util::desktop_dirs(), "桌面快捷方式", m, items);

    // 5. 开机启动文件夹
    scan_shortcut_dirs(&util::startup_dirs(), "开机启动快捷方式", m, items);

    // 6. 临时目录
    for dir in util::temp_dirs() {
        scan_temp(&dir, m, items);
    }

    // 7. Prefetch
    scan_prefetch(m, items);

    // 8. 崩溃转储 / Windows 错误报告
    scan_crash_traces(m, items);

    let _ = notes;
}

fn scan_base(
    base: &Path,
    allow_vendor: bool,
    allow_loose: bool,
    m: &Matcher,
    items: &mut Vec<Leftover>,
) {
    let Ok(rd) = std::fs::read_dir(base) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        if m.strong_exact(&name) {
            add_path_item(
                items,
                &path,
                true,
                Risk::Low,
                &format!("位于 {} 的软件相关文件夹", base.display()),
            );
            continue;
        }
        if allow_vendor && (m.publisher_match(&name) || m.weak(&name)) {
            let Ok(sub) = std::fs::read_dir(&path) else {
                continue;
            };
            let mut found = 0usize;
            for child in sub.flatten() {
                let cname = child.file_name().to_string_lossy().to_string();
                let child_is_dir = child.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if !child_is_dir {
                    continue;
                }
                let exact = m.strong_exact(&cname);
                let loose_hit = m.strong(&cname);
                if exact || loose_hit {
                    let note = if exact {
                        format!("位于厂商目录 {} 下的软件文件夹", name)
                    } else {
                        format!(
                            "位于厂商目录 {} 下且名称相似的文件夹（默认不勾选，请确认）",
                            name
                        )
                    };
                    add_path_item(
                        items,
                        &child.path(),
                        exact,
                        if exact { Risk::Low } else { Risk::Medium },
                        &note,
                    );
                    found += 1;
                }
            }
            if found == 0 && m.publisher_match(&name) {
                add_path_item(
                    items,
                    &path,
                    false,
                    Risk::High,
                    &format!(
                        "厂商名称目录 {}（可能包含该厂商的其他软件，默认不勾选）",
                        name
                    ),
                );
            }
            continue;
        }
        if allow_loose && m.strong(&name) {
            add_path_item(
                items,
                &path,
                false,
                Risk::Medium,
                &format!("名称相似的文件夹（位于 {}，默认不勾选，请确认）", base.display()),
            );
        }
    }
}

fn scan_start_menu(root: &Path, m: &Matcher, items: &mut Vec<Leftover>) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            if m.strong_exact(&name) {
                add_path_item(items, &path, true, Risk::Low, "开始菜单文件夹");
            } else if m.publisher_match(&name) || m.weak(&name) {
                scan_menu_dir(&path, 2, m, items);
            }
        } else if is_shortcut_file(&name) {
            if m.strong(&name) {
                add_path_item(items, &path, true, Risk::Low, "开始菜单快捷方式（名称匹配）");
            } else if m.path_match(&util::read_shortcut_text(&path)) {
                add_path_item(items, &path, true, Risk::Low, "快捷方式指向软件安装目录");
            }
        }
    }

    // 兜底：递归查找内容指向安装目录/主程序的快捷方式
    if !m.install_norm.is_empty() || !m.exe_stems.is_empty() {
        for entry in walkdir::WalkDir::new(root)
            .max_depth(4)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_shortcut_file(&name) {
                continue;
            }
            if m.path_match(&util::read_shortcut_text(p)) {
                add_path_item(items, p, true, Risk::Low, "快捷方式内容指向软件安装目录");
            }
        }
    }
}

fn scan_menu_dir(dir: &Path, depth: u8, m: &Matcher, items: &mut Vec<Leftover>) {
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            if m.strong_exact(&name) || m.strong(&name) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    "开始菜单厂商目录下的软件文件夹",
                );
            } else if depth > 1 && (m.publisher_match(&name) || m.weak(&name)) {
                scan_menu_dir(&path, depth - 1, m, items);
            }
        } else if is_shortcut_file(&name) {
            if m.strong(&name) {
                add_path_item(items, &path, true, Risk::Low, "开始菜单快捷方式（名称匹配）");
            } else if m.path_match(&util::read_shortcut_text(&path)) {
                add_path_item(items, &path, true, Risk::Low, "快捷方式指向软件安装目录");
            }
        }
    }
}

fn scan_shortcut_dirs(dirs: &[PathBuf], label: &str, m: &Matcher, items: &mut Vec<Leftover>) {
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_shortcut_file(&name) {
                continue;
            }
            let path = entry.path();
            if m.strong(&name) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    &format!("{label}（名称匹配）"),
                );
            } else if m.path_match(&util::read_shortcut_text(&path)) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    &format!("{label}：内容指向安装目录"),
                );
            }
        }
    }
}

fn scan_temp(dir: &Path, m: &Matcher, items: &mut Vec<Leftover>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.chars().count() < 3 {
            continue;
        }
        if m.strong_exact(&name) {
            let path = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let note = if is_dir {
                "临时目录中的软件残留文件夹"
            } else {
                "临时目录中的软件残留文件"
            };
            add_path_item(items, &path, true, Risk::Low, note);
        }
    }
}

fn scan_prefetch(m: &Matcher, items: &mut Vec<Leftover>) {
    if m.exe_stems.is_empty() {
        return;
    }
    let dir = util::prefetch_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if !lower.ends_with(".pf") {
            continue;
        }
        let hit = m.exe_stems.iter().any(|stem| {
            lower.starts_with(&format!("{stem}-")) || lower.contains(&format!("{stem}-"))
        });
        if hit {
            add_path_item(
                items,
                &entry.path(),
                true,
                Risk::Low,
                "系统预读取缓存（Prefetch）",
            );
        }
    }
}

fn scan_crash_traces(m: &Matcher, items: &mut Vec<Leftover>) {
    // 崩溃转储
    let dumps = util::local_app_data().join("CrashDumps");
    if let Ok(rd) = std::fs::read_dir(&dumps) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if !lower.ends_with(".dmp") {
                continue;
            }
            if m.exe_stems.iter().any(|stem| lower.starts_with(stem)) {
                add_path_item(
                    items,
                    &entry.path(),
                    true,
                    Risk::Low,
                    "崩溃转储文件（CrashDumps）",
                );
            }
        }
    }

    // Windows 错误报告缓存
    let wer_dirs = [
        util::local_app_data().join("Microsoft\\Windows\\WER\\ReportArchive"),
        util::local_app_data().join("Microsoft\\Windows\\WER\\ReportQueue"),
        util::program_data_dir().join("Microsoft\\Windows\\WER\\ReportArchive"),
        util::program_data_dir().join("Microsoft\\Windows\\WER\\ReportQueue"),
    ];
    for dir in &wer_dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            let hit = m
                .exe_stems
                .iter()
                .any(|stem| super::contains_token(&lower, stem));
            if hit {
                add_path_item(
                    items,
                    &entry.path(),
                    true,
                    Risk::Low,
                    "Windows 错误报告缓存（WER）",
                );
            }
        }
    }
}
