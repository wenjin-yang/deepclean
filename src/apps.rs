//! 枚举系统“程序和功能”里的已安装软件（HKLM 64/32 位 + HKCU）。

use std::collections::HashSet;

use crate::model::InstalledApp;
use crate::reg;
use crate::storeapps;
use crate::uninstall;

const ROOTS: &[(&str, &str)] = &[
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];

pub fn list() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    for (hive, root) in ROOTS {
        let Some(key) = reg::open(hive, root) else {
            continue;
        };
        for sub in reg::enum_subkeys(&key) {
            if let Some(app) = read_entry(hive, root, &sub) {
                apps.push(app);
            }
        }
    }
    // 有些软件在 32/64 位视图重复注册，按 名称+版本+卸载命令 去重
    let mut seen = HashSet::new();
    apps.retain(|a| {
        seen.insert(format!(
            "{}|{}|{}",
            a.name.to_lowercase(),
            a.version.to_lowercase(),
            a.uninstall_string.to_lowercase()
        ))
    });
    // Microsoft Store / UWP 应用（Appx 包）
    apps.extend(storeapps::list());
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.version.cmp(&b.version))
    });
    apps
}

fn read_entry(hive: &str, root: &str, sub: &str) -> Option<InstalledApp> {
    let key = reg::open(hive, &format!("{root}\\{sub}"))?;

    let name = reg::read_string(&key, "DisplayName")?.trim().to_string();
    if name.is_empty() || name.starts_with('@') || name.contains("ms-resource:") {
        return None;
    }

    let opt = |n: &str| {
        reg::read_string(&key, n)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let version = opt("DisplayVersion").unwrap_or_default();
    let publisher = opt("Publisher").unwrap_or_default();
    let install_location = opt("InstallLocation")
        .unwrap_or_default()
        .trim_matches('"')
        .trim()
        .to_string();
    let uninstall_string = opt("UninstallString").unwrap_or_default();
    let quiet_uninstall_string = opt("QuietUninstallString").unwrap_or_default();
    let display_icon = opt("DisplayIcon").unwrap_or_default();
    let install_date = format_date(&opt("InstallDate").unwrap_or_default());
    let estimated_size_kb = read_size(&key);

    let system_component = reg::read_dword(&key, "SystemComponent").unwrap_or(0) == 1;
    let parent_key = opt("ParentKeyName").unwrap_or_default();
    let release_type = opt("ReleaseType").unwrap_or_default().to_lowercase();
    let is_update = !parent_key.is_empty()
        || release_type.contains("update")
        || release_type.contains("hotfix")
        || release_type.contains("security")
        || looks_like_kb(&name);

    let windows_installer = reg::read_dword(&key, "WindowsInstaller").unwrap_or(0) == 1;
    let product_code = if uninstall::is_guid(sub) {
        Some(sub.to_string())
    } else {
        uninstall::extract_msi_guid(&uninstall_string)
    };
    let is_msi = windows_installer
        || product_code.is_some()
        || uninstall_string.to_lowercase().contains("msiexec");

    Some(InstalledApp {
        id: format!("{hive}|{root}|{sub}"),
        name,
        version,
        publisher,
        install_location,
        uninstall_string,
        quiet_uninstall_string,
        display_icon,
        install_date,
        estimated_size_kb,
        system_component,
        is_update,
        is_msi,
        product_code,
        reg_hive: hive.to_string(),
        reg_path: format!("{root}\\{sub}"),
        key_name: sub.to_string(),
    })
}

fn read_size(key: &winreg::RegKey) -> u64 {
    if let Some(v) = reg::read_dword(key, "EstimatedSize") {
        return v as u64;
    }
    reg::read_string(key, "EstimatedSize")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn format_date(raw: &str) -> String {
    let d = raw.trim();
    if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        d.to_string()
    }
}

fn looks_like_kb(name: &str) -> bool {
    let t = name.trim();
    if t.len() < 8 {
        return false;
    }
    let upper = t.to_uppercase();
    if let Some(rest) = upper.strip_prefix("KB") {
        rest.len() >= 6 && rest.chars().all(|c| c.is_ascii_digit())
    } else {
        false
    }
}
