//! 文件系统残留扫描：目录、文件、快捷方式。

use std::path::{Path, PathBuf};

use crate::model::{
    CleanTarget, InstalledApp, Leftover, LeftoverKind, MatchBasis, Risk, confidence_of,
};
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
    bases: &[MatchBasis],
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
        bases: bases.to_vec(),
        confidence: confidence_of(risk, bases),
        size,
        risk,
        checked,
    });
    true
}

pub fn scan(app: &InstalledApp, m: &Matcher, items: &mut Vec<Leftover>, notes: &mut Vec<String>) {
    // 1. 安装目录（Store/UWP 的安装位置在 WindowsApps 下，不能直接删，交给系统卸载）
    let loc = app.install_location.trim().trim_matches('"').trim();
    if !loc.is_empty() && !app.is_uwp() {
        let p = PathBuf::from(loc);
        if p.exists() {
            add_path_item(
                items,
                &p,
                true,
                Risk::Low,
                "安装目录（卸载程序未删除）",
                &[MatchBasis::InstallPath],
            );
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

    // 2b. 其他用户配置目录：仅当本进程有权限读取（通常是管理员）时才列得出内容。
    // 相关项一律默认不勾选并标为中风险，避免误删其他用户的数据。
    let other_profiles = other_user_profiles();
    if !other_profiles.is_empty() {
        let mark_from = items.len();
        for prof in &other_profiles {
            let appdata = prof.join("AppData");
            scan_base(&appdata.join("Local"), true, true, m, items);
            scan_base(&appdata.join("Roaming"), true, true, m, items);
            scan_base(&appdata.join("Local").join("Programs"), false, true, m, items);
        }
        for it in items.iter_mut().skip(mark_from) {
            it.checked = false;
            if it.risk < Risk::Medium {
                it.risk = Risk::Medium;
            }
            if !it.note.contains("其他用户") {
                it.note = format!("{}（位于其他用户目录，默认不勾选）", it.note);
            }
        }
        notes.push(format!(
            "已额外扫描 {} 个其他用户的 AppData 目录（相关项默认不勾选，清理前请确认归属用户）",
            other_profiles.len()
        ));
    }

    // 2c. Store / UWP 应用的包数据目录（卸载后常残留）
    if let Some(family) = app.package_family() {
        let dir = util::local_app_data().join("Packages").join(family);
        if dir.is_dir() {
            add_path_item(
                items,
                &dir,
                true,
                Risk::Low,
                "商店应用包数据目录（卸载后残留）",
                &[MatchBasis::PackageId],
            );
        }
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

/// 列举除当前用户之外、且存在 `AppData` 目录的用户配置文件目录。
fn other_user_profiles() -> Vec<PathBuf> {
    let current = util::norm_path(&util::user_profile());
    let Some(users_root) = util::user_profile().parent().map(|p| p.to_path_buf()) else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(&users_root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for entry in rd.flatten() {
        let prof = entry.path();
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        if util::norm_path(&prof) == current {
            continue;
        }
        if !prof.join("AppData").is_dir() {
            continue;
        }
        // 没权限读取目录时不计入（普通权限下其他用户目录通常不可读）。
        if std::fs::read_dir(prof.join("AppData")).is_err() {
            continue;
        }
        out.push(prof);
    }
    out.sort();
    out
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
                &[MatchBasis::ExactName],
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
                        if exact {
                            &[MatchBasis::ExactName, MatchBasis::Publisher]
                        } else {
                            &[MatchBasis::FuzzyName, MatchBasis::Publisher]
                        },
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
                    &[MatchBasis::Publisher],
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
                &[m.strong_basis(&name).unwrap_or(MatchBasis::FuzzyName)],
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
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    "开始菜单文件夹",
                    &[MatchBasis::ExactName],
                );
            } else if m.publisher_match(&name) || m.weak(&name) {
                scan_menu_dir(&path, 2, m, items);
            }
        } else if is_shortcut_file(&name) {
            if let Some(basis) = m.strong_basis(&name) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    "开始菜单快捷方式（名称匹配）",
                    &[basis],
                );
            } else if m.path_match(&util::read_shortcut_text(&path)) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    "快捷方式指向软件安装目录",
                    &[MatchBasis::InstallPath],
                );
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
                add_path_item(
                    items,
                    p,
                    true,
                    Risk::Low,
                    "快捷方式内容指向软件安装目录",
                    &[MatchBasis::InstallPath],
                );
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
                    &[m.strong_basis(&name).unwrap_or(MatchBasis::FuzzyName)],
                );
            } else if depth > 1 && (m.publisher_match(&name) || m.weak(&name)) {
                scan_menu_dir(&path, depth - 1, m, items);
            }
        } else if is_shortcut_file(&name) {
            if let Some(basis) = m.strong_basis(&name) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    "开始菜单快捷方式（名称匹配）",
                    &[basis],
                );
            } else if m.path_match(&util::read_shortcut_text(&path)) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    "快捷方式指向软件安装目录",
                    &[MatchBasis::InstallPath],
                );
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
                    &[m.strong_basis(&name).unwrap_or(MatchBasis::FuzzyName)],
                );
            } else if m.path_match(&util::read_shortcut_text(&path)) {
                add_path_item(
                    items,
                    &path,
                    true,
                    Risk::Low,
                    &format!("{label}：内容指向安装目录"),
                    &[MatchBasis::InstallPath],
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
            add_path_item(items, &path, true, Risk::Low, note, &[MatchBasis::ExactName]);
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
                &[MatchBasis::ExeName],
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
                    &[MatchBasis::ExeName],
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
                    &[MatchBasis::ExeName],
                );
            }
        }
    }
}
