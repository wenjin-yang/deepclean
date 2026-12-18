//! 卸载后残留扫描：文件、快捷方式、注册表、服务、计划任务。

pub mod files;
pub mod registry;
pub mod services;
pub mod tasks;

use std::collections::HashMap;

use crate::model::{CleanTarget, InstalledApp, Leftover, Risk};
use crate::{uninstall, util};

pub struct ScanResult {
    pub items: Vec<Leftover>,
    pub notes: Vec<String>,
}

/// 基于软件名称/发布者/安装目录/主程序名的匹配器。
pub struct Matcher {
    /// 归一化后的强名称（显示名、安装目录名、主程序名）
    pub names: Vec<String>,
    /// 有意义的词元（用于弱匹配）
    pub tokens: Vec<String>,
    /// 归一化后的发布者关键词（用于厂商目录/厂商注册表键）
    pub publisher: Option<String>,
    /// 归一化后的安装目录
    pub install_norm: String,
    /// 小写 exe 文件名（含 .exe）
    pub exe_stems: Vec<String>,
}

/// 通用目录名不能作为匹配依据（例如 Chrome 的安装目录以 \Application 结尾）。
const GENERIC_FOLDER_NAMES: &[&str] = &[
    "application", "applications", "app", "apps", "bin", "program", "programs",
    "current", "version", "versions", "release", "releases", "dist", "build",
    "x64", "x86", "amd64", "win64", "win32", "client", "desktop", "core",
    "lib", "libs", "resources", "data", "system", "system32", "runtime",
    "launcher", "installer", "main", "default", "latest", "installed",
];

fn is_generic_folder(name: &str) -> bool {
    GENERIC_FOLDER_NAMES.contains(&util::normalize(name).as_str())
}

fn name_variants(s: &str) -> Vec<String> {
    let lower = s.trim().to_lowercase();
    let mut out = vec![util::normalize(&lower)];
    for ext in [".exe", ".lnk", ".url", ".msi", ".dmp", ".pf"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            out.push(util::normalize(stem));
        }
    }
    out.retain(|s| !s.is_empty());
    out.sort();
    out.dedup();
    out
}

/// 在文本中查找独立词元（前一个字符不是字母数字），避免 "code.exe" 命中 "vscode.exe"。
pub fn contains_token(text_lower: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = text_lower[start..].find(token) {
        let abs = start + pos;
        let before_ok = if abs == 0 {
            true
        } else {
            let prev = text_lower[..abs].chars().next_back().unwrap_or(' ');
            !prev.is_ascii_alphanumeric()
        };
        let after_idx = abs + token.len();
        let after_ok = if after_idx >= text_lower.len() {
            true
        } else {
            let next = text_lower[after_idx..].chars().next().unwrap_or(' ');
            !(next.is_ascii_alphanumeric() && !token.ends_with(".exe"))
        };
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
        if start >= text_lower.len() {
            break;
        }
    }
    false
}

impl Matcher {
    pub fn new(app: &InstalledApp) -> Self {
        let mut names: Vec<String> = Vec::new();
        let n = util::normalize(&app.name);
        if n.chars().count() >= 2 {
            names.push(n);
        }
        let folder = app.install_folder_name();
        let folder_generic = is_generic_folder(&folder);
        let nf = util::normalize(&folder);
        if !folder_generic && nf.chars().count() >= 2 {
            names.push(nf);
        }
        let exe_stems = uninstall::app_exe_stems(app);
        for stem in &exe_stems {
            if let Some(base) = stem.strip_suffix(".exe") {
                let nb = util::normalize(base);
                if nb.chars().count() >= 2 {
                    names.push(nb);
                }
            }
        }
        // 去掉包含在更长名称里的短名称，避免误匹配（保留精确比较用全部名称）
        names.sort();
        names.dedup();

        let mut tokens = util::tokens(&app.name);
        if !folder_generic {
            for t in util::tokens(&folder) {
                if !tokens.contains(&t) {
                    tokens.push(t);
                }
            }
        }
        tokens.retain(|t| t.chars().count() >= 4);

        let publisher = util::publisher_key(&app.publisher);
        let install_norm = util::norm_str_path(&app.install_location);

        Self {
            names,
            tokens,
            publisher,
            install_norm,
            exe_stems,
        }
    }

    /// 名称完全相等（含去扩展名后的比较）。
    pub fn strong_exact(&self, candidate: &str) -> bool {
        for v in name_variants(candidate) {
            if v.chars().count() < 3 {
                continue;
            }
            if self.names.contains(&v) {
                return true;
            }
        }
        false
    }

    /// 双向包含匹配。
    pub fn strong(&self, candidate: &str) -> bool {
        if self.strong_exact(candidate) {
            return true;
        }
        for v in name_variants(candidate) {
            if v.chars().count() < 4 {
                continue;
            }
            for n in &self.names {
                if n.chars().count() < 4 {
                    continue;
                }
                if v.contains(n.as_str()) || n.contains(v.as_str()) {
                    return true;
                }
            }
        }
        false
    }

    /// 是否包含软件名中的某个关键词。
    pub fn weak(&self, candidate: &str) -> bool {
        for v in name_variants(candidate) {
            for t in &self.tokens {
                if v.contains(t.as_str()) {
                    return true;
                }
            }
        }
        false
    }

    /// 是否为发布者/厂商名称。
    pub fn publisher_match(&self, candidate: &str) -> bool {
        let Some(p) = &self.publisher else {
            return false;
        };
        let c = util::normalize(candidate);
        if c.chars().count() < 4 {
            return false;
        }
        c == *p || c.contains(p.as_str())
    }

    /// 文本（命令行、快捷方式内容、注册表值）是否指向安装目录或主程序。
    pub fn path_match(&self, text: &str) -> bool {
        let t = text.to_lowercase().replace('/', "\\");
        if !self.install_norm.is_empty() && t.contains(&self.install_norm) {
            return true;
        }
        for stem in &self.exe_stems {
            if contains_token(&t, stem) {
                return true;
            }
        }
        false
    }
}

pub fn scan(app: &InstalledApp) -> ScanResult {
    let matcher = Matcher::new(app);
    let mut items: Vec<Leftover> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    if app.install_location.trim().is_empty() {
        notes.push("该软件未登记安装目录，文件残留主要按名称与快捷方式推断".to_string());
    }

    registry::scan(app, &matcher, &mut items, &mut notes);
    files::scan(app, &matcher, &mut items, &mut notes);
    services::scan(app, &matcher, &mut items, &mut notes);
    tasks::scan(app, &matcher, &mut items, &mut notes);

    // 安全过滤：绝不把受保护的系统位置列为可清理项
    let before = items.len();
    items.retain(|it| match &it.target {
        CleanTarget::Path(p) => !util::is_protected_path(p),
        CleanTarget::RegistryKey { hive, path } => !util::is_protected_registry(hive, path),
        CleanTarget::RegistryValue { hive, path, .. } => !hive.is_empty() && !path.is_empty(),
        CleanTarget::Service { name, .. } => !name.is_empty(),
        CleanTarget::Task { name, .. } => !name.is_empty(),
    });
    if before != items.len() {
        notes.push(format!(
            "已自动忽略 {} 个受保护的系统关键位置",
            before - items.len()
        ));
    }

    dedupe(&mut items);

    // 安全约定：只有低风险（精确匹配）项目默认勾选，中高风险必须由用户手动确认
    for it in &mut items {
        if it.risk != Risk::Low {
            it.checked = false;
        }
    }

    items.sort_by(|a, b| {
        a.kind
            .group_order()
            .cmp(&b.kind.group_order())
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.display.to_lowercase().cmp(&b.display.to_lowercase()))
    });

    ScanResult { items, notes }
}

fn dedupe(items: &mut Vec<Leftover>) {
    let mut map: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Leftover> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        let key = item.target.dedupe_key();
        if let Some(&i) = map.get(&key) {
            let existing = &mut out[i];
            existing.checked |= item.checked;
            if item.size > existing.size {
                existing.size = item.size;
            }
            if item.risk < existing.risk {
                existing.risk = item.risk;
            }
            if !existing.note.contains(&item.note) {
                if existing.note.is_empty() {
                    existing.note = item.note;
                } else if !item.note.is_empty() {
                    existing.note.push('；');
                    existing.note.push_str(&item.note);
                }
            }
        } else {
            map.insert(key, out.len());
            out.push(item);
        }
    }
    *items = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn sample_app() -> InstalledApp {
        InstalledApp {
            id: "HKLM|root|Google Chrome".into(),
            name: "Google Chrome".into(),
            version: "120.0".into(),
            publisher: "Google LLC".into(),
            install_location: r"C:\Program Files\Google\Chrome\Application".into(),
            uninstall_string: r#""C:\Program Files\Google\Chrome\Application\120.0\Installer\setup.exe" --uninstall"#.into(),
            quiet_uninstall_string: String::new(),
            display_icon: r"C:\Program Files\Google\Chrome\Application\chrome.exe,0".into(),
            install_date: String::new(),
            estimated_size_kb: 0,
            system_component: false,
            is_update: false,
            is_msi: false,
            product_code: None,
            reg_hive: "HKLM".into(),
            reg_path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Google Chrome".into(),
            key_name: "Google Chrome".into(),
        }
    }

    #[test]
    fn matcher_basics() {
        let app = sample_app();
        let m = Matcher::new(&app);
        assert!(m.strong_exact("Google Chrome"));
        assert!(m.strong_exact("chrome.exe"));
        assert!(m.strong("Chrome"));
        assert!(m.strong("Google Chrome Helper"));
        assert!(m.publisher_match("Google"));
        assert!(m.weak("GoogleUpdater"));
        assert!(!m.strong_exact("Chrome Beta"));
        assert!(m.path_match(r"C:\Program Files\Google\Chrome\Application\chrome.exe --flag"));
        assert!(!m.path_match(r"C:\Program Files\Other\code.exe"));
    }

    #[test]
    fn token_boundary() {
        assert!(contains_token("run chrome.exe now", "chrome.exe"));
        assert!(!contains_token("run mychrome.exe now", "chrome.exe"));
        assert!(!contains_token("run vscode.exe", "code.exe"));
    }
}

#[cfg(test)]
mod more_tests {
    use super::tests::sample_app;
    use super::*;
    use crate::model::LeftoverKind;

    #[test]
    fn generic_install_folder_not_used_as_name() {
        let mut app = sample_app();
        app.install_location = r"C:\Program Files\Vendor\Application".into();
        let m = Matcher::new(&app);
        assert!(!m.names.iter().any(|n| n == "application" || n == "app"));
        assert!(m.strong_exact("Google Chrome"));
    }

    #[test]
    fn empty_publisher_never_matches() {
        let mut app = sample_app();
        app.publisher = String::new();
        let m = Matcher::new(&app);
        assert!(!m.publisher_match("Google LLC"));
        assert!(!m.publisher_match("Google"));
    }

    #[test]
    fn dedupe_merges_same_target() {
        let mut items = vec![
            Leftover {
                kind: LeftoverKind::RegistryKey,
                target: CleanTarget::RegistryKey {
                    hive: "HKLM".into(),
                    path: "SOFTWARE\\X".into(),
                },
                display: "HKLM\\SOFTWARE\\X".into(),
                note: "a".into(),
                size: 0,
                risk: Risk::Medium,
                checked: false,
            },
            Leftover {
                kind: LeftoverKind::RegistryKey,
                target: CleanTarget::RegistryKey {
                    hive: "HKLM".into(),
                    path: "SOFTWARE\\X".into(),
                },
                display: "HKLM\\SOFTWARE\\X".into(),
                note: "b".into(),
                size: 0,
                risk: Risk::Low,
                checked: true,
            },
        ];
        dedupe(&mut items);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].risk, Risk::Low);
        assert!(items[0].checked);
        assert_eq!(items[0].note, "a；b");
    }
}