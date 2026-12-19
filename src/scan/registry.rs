//! 注册表残留扫描。

use crate::model::{CleanTarget, InstalledApp, Leftover, LeftoverKind, MatchBasis, Risk, confidence_of};
use crate::reg;
use crate::util;

use super::Matcher;

const UNINSTALL_ROOTS: &[(&str, &str)] = &[
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];

const SOFTWARE_ROOTS: &[(&str, &str)] = &[
    ("HKLM", r"SOFTWARE"),
    ("HKLM", r"SOFTWARE\WOW6432Node"),
    ("HKCU", r"SOFTWARE"),
    ("HKCU", r"SOFTWARE\WOW6432Node"),
];

const SKIP_SOFTWARE_TOP: &[&str] = &[
    "microsoft",
    "classes",
    "clients",
    "policies",
    "registeredapplications",
    "wow6432node",
    "windows",
    "windowsnt",
    "internetexplorer",
    "microsoftedge",
    "microsoftedgeupdate",
];

const RUN_KEYS: &[(&str, &str)] = &[
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce"),
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce"),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce"),
];

const APP_PATHS_ROOTS: &[(&str, &str)] = &[
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths"),
];

const CLASSES_ROOTS: &[(&str, &str)] = &[
    ("HKLM", r"SOFTWARE\Classes"),
    ("HKLM", r"SOFTWARE\Classes\WOW6432Node"),
    ("HKCU", r"SOFTWARE\Classes"),
];

const SKIP_CLASSES_TOP: &[&str] = &[
    "clsid",
    "interface",
    "typelib",
    "appid",
    "package",
    "activatableclasses",
    "localsettings",
    "mime",
    "protocols",
    "systemfileassociations",
    "wow6432node",
    "applications",
    "extensions",
    "printableclasses",
    "componentcategories",
    "mediatype",
    "networkprovider",
    "securityprovider",
    "software",
    "appcontainer",
    "activity",
    "wpn",
    "event",
];

const CONTEXT_MENU_HANDLERS: &[(&str, &str)] = &[
    ("HKCU", r"SOFTWARE\Classes\*\shellex\ContextMenuHandlers"),
    ("HKCU", r"SOFTWARE\Classes\Directory\shellex\ContextMenuHandlers"),
    ("HKCU", r"SOFTWARE\Classes\Directory\Background\shellex\ContextMenuHandlers"),
    ("HKCU", r"SOFTWARE\Classes\Folder\shellex\ContextMenuHandlers"),
    ("HKLM", r"SOFTWARE\Classes\*\shellex\ContextMenuHandlers"),
    ("HKLM", r"SOFTWARE\Classes\Directory\shellex\ContextMenuHandlers"),
    ("HKLM", r"SOFTWARE\Classes\Directory\Background\shellex\ContextMenuHandlers"),
    ("HKLM", r"SOFTWARE\Classes\Folder\shellex\ContextMenuHandlers"),
    ("HKLM", r"SOFTWARE\Classes\WOW6432Node\*\shellex\ContextMenuHandlers"),
];

fn add_key(
    items: &mut Vec<Leftover>,
    hive: &str,
    path: &str,
    checked: bool,
    risk: Risk,
    note: &str,
    bases: &[MatchBasis],
) {
    if util::is_protected_registry(hive, path) {
        return;
    }
    items.push(Leftover {
        kind: LeftoverKind::RegistryKey,
        target: CleanTarget::RegistryKey {
            hive: hive.to_string(),
            path: path.to_string(),
        },
        display: reg::full_display(hive, path),
        note: note.to_string(),
        bases: bases.to_vec(),
        confidence: confidence_of(risk, bases),
        size: 0,
        risk,
        checked,
    });
}

#[allow(clippy::too_many_arguments)]
fn add_value(
    items: &mut Vec<Leftover>,
    hive: &str,
    path: &str,
    name: &str,
    checked: bool,
    risk: Risk,
    note: &str,
    bases: &[MatchBasis],
) {
    items.push(Leftover {
        kind: LeftoverKind::RegistryValue,
        target: CleanTarget::RegistryValue {
            hive: hive.to_string(),
            path: path.to_string(),
            name: name.to_string(),
        },
        display: format!("{} -> {}", reg::full_display(hive, path), name),
        note: note.to_string(),
        bases: bases.to_vec(),
        confidence: confidence_of(risk, bases),
        size: 0,
        risk,
        checked,
    });
}

pub fn scan(
    app: &InstalledApp,
    m: &Matcher,
    items: &mut Vec<Leftover>,
    _notes: &mut Vec<String>,
) {
    own_uninstall(app, items);
    related_uninstall(app, m, items);
    software_keys(m, items);
    run_keys(m, items);
    app_paths(m, items);
    classes(m, items);
    context_menu_handlers(m, items);
}

/// 1. 软件自身的卸载注册表项是否还在。
fn own_uninstall(app: &InstalledApp, items: &mut Vec<Leftover>) {
    if reg::key_exists(&app.reg_hive, &app.reg_path) {
        add_key(
            items,
            &app.reg_hive,
            &app.reg_path,
            true,
            Risk::Low,
            "卸载注册表项仍然存在（卸载程序未删除它）",
            &[MatchBasis::OwnUninstall],
        );
    }
}

/// 2. 同名/相似名称的其他卸载项（例如同一软件残留的旧版本登记）。
fn related_uninstall(app: &InstalledApp, m: &Matcher, items: &mut Vec<Leftover>) {
    for (hive, root) in UNINSTALL_ROOTS {
        let Some(key) = reg::open(hive, root) else {
            continue;
        };
        for sub in reg::enum_subkeys(&key) {
            let full_path = format!("{root}\\{sub}");
            if *hive == app.reg_hive && full_path.eq_ignore_ascii_case(&app.reg_path) {
                continue;
            }
            let Some(sk) = reg::open(hive, &full_path) else {
                continue;
            };
            let Some(display) = reg::read_string(&sk, "DisplayName") else {
                continue;
            };
            if display.trim().is_empty() {
                continue;
            }
            if m.strong(&display) {
                let version = reg::read_string(&sk, "DisplayVersion").unwrap_or_default();
                let note = if version.is_empty() {
                    format!("疑似同一软件的另一个卸载项：{display}")
                } else {
                    format!("疑似同一软件的另一个卸载项：{display} {version}")
                };
                add_key(
                    items,
                    hive,
                    &full_path,
                    false,
                    Risk::Medium,
                    &note,
                    &[m.strong_basis(&display).unwrap_or(MatchBasis::FuzzyName)],
                );
            }
        }
    }
}

/// 顶层键匹配合并时，取更强的一条依据。
fn top_basis(top_loose: bool, top_pub: bool) -> MatchBasis {
    if top_loose {
        MatchBasis::FuzzyName
    } else if top_pub {
        MatchBasis::Publisher
    } else {
        MatchBasis::Keyword
    }
}

/// 3. HKLM/HKCU\Software 及其 WOW6432Node 下的软件键。
fn software_keys(m: &Matcher, items: &mut Vec<Leftover>) {
    for (hive, root) in SOFTWARE_ROOTS {
        let Some(root_key) = reg::open(hive, root) else {
            continue;
        };
        for top in reg::enum_subkeys(&root_key) {
            let top_norm = util::normalize(&top);
            if SKIP_SOFTWARE_TOP.contains(&top_norm.as_str()) {
                continue;
            }
            let top_path = format!("{root}\\{top}");
            if util::is_protected_registry(hive, &top_path) {
                continue;
            }
            let Some(top_key) = reg::open(hive, &top_path) else {
                continue;
            };
            let children = reg::enum_subkeys(&top_key);

            // 3.1 顶层键与软件名完全一致：视为软件专属键
            if m.strong_exact(&top) {
                add_key(
                    items,
                    hive,
                    &top_path,
                    true,
                    Risk::Low,
                    "名称与软件一致的注册表项（通常为软件设置数据）",
                    &[MatchBasis::ExactName, MatchBasis::RegistryKey],
                );
                continue;
            }

            let top_loose = m.strong(&top);
            let top_pub = m.publisher_match(&top);
            let top_weak = m.weak(&top);
            if !(top_loose || top_pub || top_weak) {
                continue;
            }

            // 3.2 检查一级子键
            for child in &children {
                let child_path = format!("{top_path}\\{child}");
                if util::is_protected_registry(hive, &child_path) {
                    continue;
                }
                if m.strong_exact(child) {
                    add_key(
                        items,
                        hive,
                        &child_path,
                        true,
                        Risk::Low,
                        &format!("位于 {top} 下的软件专属注册表项"),
                        &[MatchBasis::ExactName, MatchBasis::RegistryKey],
                    );
                } else if m.strong(child) {
                    add_key(
                        items,
                        hive,
                        &child_path,
                        false,
                        Risk::Medium,
                        &format!("位于 {top} 下且名称匹配的注册表项（默认不勾选，请确认）"),
                        &[
                            m.strong_basis(child).unwrap_or(MatchBasis::FuzzyName),
                            MatchBasis::RegistryKey,
                        ],
                    );
                }
            }

            // 3.3 顶层键本身
            if children.is_empty() {
                if top_loose || top_pub || top_weak {
                    add_key(
                        items,
                        hive,
                        &top_path,
                        false,
                        if top_loose { Risk::Medium } else { Risk::High },
                        if top_loose {
                            "名称匹配的软件注册表项（默认不勾选，请确认）"
                        } else {
                            "厂商/名称疑似匹配的注册表项（默认不勾选，请确认）"
                        },
                        &[
                            top_basis(top_loose, top_pub),
                            MatchBasis::RegistryKey,
                        ],
                    );
                }
            } else {
                add_key(
                    items,
                    hive,
                    &top_path,
                    false,
                    Risk::High,
                    &format!(
                        "厂商/名称匹配键，含 {} 个子项，可能包含其他软件（默认不勾选，请确认）",
                        children.len()
                    ),
                    &[
                        top_basis(top_loose, top_pub),
                        MatchBasis::RegistryKey,
                    ],
                );
            }
        }
    }
}

/// 4. 开机自启动项。
fn run_keys(m: &Matcher, items: &mut Vec<Leftover>) {
    for (hive, path) in RUN_KEYS {
        let Some(key) = reg::open(hive, path) else {
            continue;
        };
        for (name, data) in reg::enum_values_text(&key) {
            if name.is_empty() || data.is_empty() {
                continue;
            }
            if m.path_match(&data) {
                add_value(
                    items,
                    hive,
                    path,
                    &name,
                    true,
                    Risk::Low,
                    &format!("开机自启动项：{}", util::truncate(&data, 90)),
                    &[MatchBasis::InstallPath],
                );
            } else if m.strong(&name) && data.to_lowercase().contains(".exe") {
                add_value(
                    items,
                    hive,
                    path,
                    &name,
                    false,
                    Risk::Medium,
                    &format!("名称匹配的开机自启动项：{}", util::truncate(&data, 90)),
                    &[m.strong_basis(&name).unwrap_or(MatchBasis::FuzzyName)],
                );
            }
        }
    }
}

/// 5. App Paths 登记。
fn app_paths(m: &Matcher, items: &mut Vec<Leftover>) {
    for (hive, root) in APP_PATHS_ROOTS {
        let Some(key) = reg::open(hive, root) else {
            continue;
        };
        for sub in reg::enum_subkeys(&key) {
            let path = format!("{root}\\{sub}");
            let Some(sk) = reg::open(hive, &path) else {
                continue;
            };
            let default_val = reg::read_string(&sk, "").unwrap_or_default();
            if m.path_match(&default_val) {
                add_key(
                    items,
                    hive,
                    &path,
                    true,
                    Risk::Low,
                    "App Paths：注册的应用程序路径指向安装目录",
                    &[MatchBasis::InstallPath],
                );
            } else if m.strong_exact(&sub) {
                add_key(
                    items,
                    hive,
                    &path,
                    false,
                    Risk::Medium,
                    "App Paths：名称匹配的应用程序路径登记",
                    &[MatchBasis::ExactName],
                );
            }
        }
    }
}

/// 收集一个 Classes 键下与“启动命令/图标”相关的文本。
fn class_command_text(hive: &str, path: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(key) = reg::open(hive, path)
        && let Some(v) = reg::read_string(&key, "") {
            parts.push(v);
        }
    for suffix in [
        "DefaultIcon",
        r"shell\open\command",
        r"shell\edit\command",
        r"shell\print\command",
    ] {
        if let Some(k) = reg::open(hive, &format!("{path}\\{suffix}"))
            && let Some(v) = reg::read_string(&k, "") {
                parts.push(v);
            }
    }
    parts.join("\n")
}

/// 6. 文件关联 / ProgID。
fn classes(m: &Matcher, items: &mut Vec<Leftover>) {
    for (hive, root) in CLASSES_ROOTS {
        let Some(root_key) = reg::open(hive, root) else {
            continue;
        };
        for sub in reg::enum_subkeys(&root_key) {
            let path = format!("{root}\\{sub}");
            if util::is_protected_registry(hive, &path) {
                continue;
            }
            let sub_lower = sub.to_lowercase();

            // 6.1 扩展名关联：.ext -> ProgID
            if sub.starts_with('.') {
                let Some(ext_key) = reg::open(hive, &path) else {
                    continue;
                };
                let progid = reg::read_string(&ext_key, "").unwrap_or_default();
                let progid = progid.trim().to_string();
                if progid.is_empty() || progid.contains('\\') {
                    continue;
                }
                let progid_path = format!("{root}\\{progid}");
                let progid_text = class_command_text(hive, &progid_path);
                if m.path_match(&progid_text) {
                    add_key(
                        items,
                        hive,
                        &path,
                        true,
                        Risk::Low,
                        &format!("文件关联：{sub} → {progid}"),
                        &[MatchBasis::InstallPath],
                    );
                } else if m.strong(&progid) {
                    add_key(
                        items,
                        hive,
                        &path,
                        false,
                        Risk::Medium,
                        &format!("疑似文件关联：{sub} → {progid}"),
                        &[m.strong_basis(&progid).unwrap_or(MatchBasis::FuzzyName)],
                    );
                }
                continue;
            }

            // 6.2 跳过系统级大类
            let sub_norm = util::normalize(&sub);
            if SKIP_CLASSES_TOP.contains(&sub_norm.as_str()) {
                continue;
            }

            let text = class_command_text(hive, &path);
            let path_hit = !text.is_empty() && m.path_match(&text);
            if path_hit {
                add_key(
                    items,
                    hive,
                    &path,
                    true,
                    Risk::Low,
                    "文件/协议关联或右键命令指向安装目录",
                    &[MatchBasis::InstallPath],
                );
            } else if m.strong(&sub) {
                add_key(
                    items,
                    hive,
                    &path,
                    false,
                    Risk::Medium,
                    &format!("名称匹配的文件关联/ProgID（{sub_lower}）"),
                    &[m.strong_basis(&sub).unwrap_or(MatchBasis::FuzzyName)],
                );
            }
        }
    }
}

/// 7. 右键菜单扩展处理程序（按名称匹配）。
fn context_menu_handlers(m: &Matcher, items: &mut Vec<Leftover>) {
    for (hive, root) in CONTEXT_MENU_HANDLERS {
        let Some(key) = reg::open(hive, root) else {
            continue;
        };
        for sub in reg::enum_subkeys(&key) {
            if !m.strong(&sub) {
                continue;
            }
            let path = format!("{root}\\{sub}");
            add_key(
                items,
                hive,
                &path,
                false,
                Risk::Medium,
                "右键菜单扩展处理程序（按名称匹配，删除前请确认）",
                &[m.strong_basis(&sub).unwrap_or(MatchBasis::FuzzyName)],
            );
        }
    }
}
